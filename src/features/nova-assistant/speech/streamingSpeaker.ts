/**
 * Speaks a reply piece by piece while it is still being written. Pieces are
 * synthesized one after another (never more than a few seconds of audio
 * ahead) and scheduled back to back on one WebAudio timeline, so there are
 * no gaps between sentences.
 */

import { respellForVoice } from "./pronunciation";

export interface SpeakerHooks {
  /** Audio started playing (true) or ran out (false). */
  onAudio?: (playing: boolean) => void;
  /** The first piece started playing. */
  onFirstAudio?: () => void;
  /** A piece was put on the timeline; it starts `delayMs` from now and lasts `durationMs` (when the voice knows). */
  onPiece?: (tag: string, text: string, delayMs: number, durationMs?: number) => void;
  /** Loudness of what plays now, 0–1, about 14 times a second. */
  onLevel?: (level: number) => void;
  /** The voice failed; these pieces were not said. */
  onFailed?: (unsaid: string[]) => void;
  /** Time the listener waited for audio between two pieces (ms). */
  onGap?: (ms: number) => void;
}

/** What every reply speaker can do (NOVA's voice or a Windows voice). */
export interface ReplySpeaker {
  /** `first`: before everything not yet playing; `tag` names the piece for `onPiece`. */
  enqueue(text: string, options?: { first?: boolean; tag?: string }): void;
  /** Nothing more will come; resolves when everything has been said (or cancelled). */
  finish(): Promise<void>;
  /** Stops at once. */
  cancel(): void;
  /** Pieces waiting or playing. */
  readonly busy: boolean;
}

export interface SynthBackend {
  /** WAV audio for one piece. */
  synth(text: string): Promise<ArrayBuffer>;
  /**
   * Audio for one piece as it is made (ElevenLabs): `onAudio` gets each part, and the
   * promise ends when all of it is there. Null: this piece is made with `synth`.
   */
  stream?(text: string, onAudio: (samples: Float32Array, sampleRate: number) => void): Promise<void> | null;
  /** Audio made ahead of time (greetings, "one moment"), if there is any. */
  cached?(text: string): ArrayBuffer | null;
  context(): AudioContext;
}

interface Item {
  text: string;
  tag: string;
  state: "waiting" | "making" | "ready" | "streaming" | "scheduled" | "failed";
  buffer: AudioBuffer | null;
  /** Streamed: parts that came and aren't on the timeline yet. */
  parts: AudioBuffer[];
  /** Streamed: some of it is on the timeline already. */
  playing: boolean;
  /** Streamed: all of it has come. */
  complete: boolean;
}

/** A streamed piece starts once this much of it is there, so its first parts can't run dry (seconds). */
const STREAM_CUSHION = 0.15;

/** Audio made ahead of what plays is limited to this much (seconds). */
const LOOKAHEAD_SECONDS = 8;
/** The longest piece made by joining waiting ones. */
const LONGEST_JOINED = 800;
/** A voice that hasn't delivered anything for a piece by now won't: another one takes over. */
const MAKING_LIMIT_MS = 25_000;
/** Sound that is this much overdue isn't coming: the headphones went away, or Windows lost count. */
const OVERDUE_MS = 4_000;

/** `work`, or a failure once `ms` are over. */
function within<T>(work: Promise<T>, ms: number): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("Die Stimme hat nicht geantwortet")), ms);
    work.then(resolve, reject).finally(() => clearTimeout(timer));
  });
}

export class StreamingSpeaker implements ReplySpeaker {
  private items: Item[] = [];
  private next = 0;
  private nextStart = 0;
  private started = false;
  private finished = false;
  private cancelled = false;
  private making = false;
  private playingSources = new Set<AudioBufferSourceNode>();
  private idle = true;
  private done: Promise<void>;
  private resolveDone!: () => void;
  private gain: GainNode;
  private analyser: AnalyserNode;
  private meter: ReturnType<typeof setInterval> | null = null;
  private budgetTimer: ReturnType<typeof setTimeout> | null = null;
  private watchdog: ReturnType<typeof setTimeout> | null = null;
  /** The voice failed: this waits until what was already scheduled has played. */
  private unsaid: string[] | null = null;

  constructor(
    private readonly backend: SynthBackend,
    volume: number,
    private readonly hooks: SpeakerHooks = {},
    /** Online voices count requests: everything waiting goes into one. */
    private readonly joinWaiting = false,
  ) {
    this.done = new Promise((resolve) => (this.resolveDone = resolve));
    const context = backend.context();
    this.gain = context.createGain();
    this.gain.gain.value = volume;
    this.analyser = context.createAnalyser();
    this.analyser.fftSize = 512;
    this.gain.connect(this.analyser);
    this.analyser.connect(context.destination);
  }

  get busy(): boolean {
    return !this.cancelled && (this.next < this.items.length || this.playingSources.size > 0);
  }

  enqueue(text: string, options: { first?: boolean; tag?: string } = {}): void {
    if (this.cancelled || this.finished || !text.trim()) return;
    if (this.unsaid) {
      if (options.first) this.unsaid.unshift(text);
      else this.unsaid.push(text);
      return;
    }
    const item: Item = { text, tag: options.tag ?? "reply", state: "waiting", buffer: null, parts: [], playing: false, complete: false };
    // "first": before everything that hasn't started playing yet (the ack line).
    if (options.first) this.items.splice(this.next, 0, item);
    else this.items.push(item);
    const ready = this.backend.cached?.(text);
    if (ready) {
      // Made ahead: no need to wait behind a piece being synthesized.
      item.state = "making";
      this.backend
        .context()
        .decodeAudioData(ready)
        .then((buffer) => {
          if (this.cancelled) return;
          item.buffer = buffer;
          item.state = "ready";
          this.schedule();
        })
        .catch(() => {
          item.state = "waiting";
          void this.make();
        });
      return;
    }
    void this.make();
  }

  finish(): Promise<void> {
    this.finished = true;
    this.settle();
    return this.done;
  }

  cancel(): void {
    if (this.cancelled) return;
    this.cancelled = true;
    for (const source of this.playingSources) {
      source.onended = null;
      try {
        source.stop();
      } catch {
        // Already stopped.
      }
    }
    this.playingSources.clear();
    this.close();
  }

  /** Synthesizes waiting pieces in play order, one at a time, within the look-ahead budget. */
  private async make(): Promise<void> {
    if (this.making || this.cancelled) return;
    this.making = true;
    try {
      for (;;) {
        if (this.cancelled) return;
        const item = this.items.find((i) => i.state === "waiting");
        if (!item) return;
        const context = this.backend.context();
        if (this.started && this.nextStart - context.currentTime > LOOKAHEAD_SECONDS) {
          // Enough audio is queued; look again shortly.
          if (!this.budgetTimer) {
            this.budgetTimer = setTimeout(() => {
              this.budgetTimer = null;
              void this.make();
            }, 400);
          }
          return;
        }
        item.state = "making";
        if (this.joinWaiting) {
          const after = this.items.indexOf(item) + 1;
          while (this.items[after]?.state === "waiting" && this.items[after]!.tag === item.tag && item.text.length + this.items[after]!.text.length < LONGEST_JOINED) {
            item.text += ` ${this.items.splice(after, 1)[0]!.text}`;
          }
        }
        const streamed = this.backend.stream?.(item.text, (samples, rate) => {
          if (this.cancelled || samples.length === 0) return;
          const part = context.createBuffer(1, samples.length, rate);
          part.copyToChannel(samples as Float32Array<ArrayBuffer>, 0);
          item.parts.push(part);
          this.schedule();
        });
        if (streamed) {
          item.state = "streaming";
          try {
            await within(streamed, MAKING_LIMIT_MS);
          } catch {
            if (this.cancelled) return;
            // Nothing of it was heard: another voice says it. Part of it was: the rest is lost,
            // rather than said twice.
            if (!item.playing && item.parts.length === 0) {
              this.fail(item);
              return;
            }
          }
          if (this.cancelled) return;
          item.complete = true;
          this.schedule();
          continue;
        }
        try {
          const wav = await within(this.backend.synth(item.text), MAKING_LIMIT_MS);
          if (this.cancelled) return;
          item.buffer = await context.decodeAudioData(wav);
          item.state = "ready";
        } catch {
          if (this.cancelled) return;
          this.fail(item);
          return;
        }
        this.schedule();
      }
    } finally {
      this.making = false;
    }
  }

  /** The voice failed: report everything not yet said, stop making more. */
  private fail(from: Item) {
    const index = this.items.indexOf(from);
    const unsaid = this.items.slice(index).filter((i) => i.state !== "scheduled").map((i) => i.text);
    for (const item of this.items.slice(index)) if (item.state !== "scheduled") item.state = "failed";
    this.items = this.items.filter((i) => i.state !== "failed");
    this.next = Math.min(this.next, this.items.length);
    this.unsaid = unsaid;
    this.settle();
  }

  /** Puts every ready piece (in order) on the timeline, and of a streamed one what has come. */
  private schedule() {
    while (this.next < this.items.length) {
      const item = this.items[this.next]!;
      if (item.state === "ready") {
        this.play(item, item.buffer!, true);
        item.state = "scheduled";
        item.buffer = null;
        this.next++;
        continue;
      }
      if (item.state !== "streaming") return;
      const waiting = item.parts.reduce((seconds, part) => seconds + part.duration, 0);
      if (item.parts.length > 0 && (item.playing || item.complete || waiting >= STREAM_CUSHION)) {
        // Everything that came goes on as one buffer: no seams between the parts.
        this.play(item, joined(this.backend.context(), item.parts), !item.playing);
        item.parts = [];
        item.playing = true;
      }
      if (!item.complete || item.parts.length > 0) return;
      item.state = "scheduled";
      this.next++;
    }
  }

  /** `buffer` right after what is on the timeline; `first`: the piece begins with it. */
  private play(item: Item, buffer: AudioBuffer, first: boolean) {
    const context = this.backend.context();
    const now = context.currentTime;
    if (this.started && this.nextStart < now) this.hooks.onGap?.((now - this.nextStart) * 1000);
    const at = Math.max(now + 0.02, this.nextStart);
    const source = context.createBufferSource();
    source.buffer = buffer;
    source.connect(this.gain);
    source.onended = () => {
      this.playingSources.delete(source);
      this.settle();
    };
    source.start(at);
    this.playingSources.add(source);
    this.nextStart = at + buffer.duration;
    this.watch((this.nextStart - now) * 1000);
    // A streamed piece's length isn't known when it starts.
    if (first) this.hooks.onPiece?.(item.tag, item.text, (at - now) * 1000, item.state === "streaming" ? undefined : buffer.duration * 1000);
    if (!this.started) {
      this.started = true;
      this.hooks.onFirstAudio?.();
    }
    if (this.idle) {
      this.idle = false;
      this.hooks.onAudio?.(true);
      this.startMeter();
    }
  }

  /** What is on the timeline ends in `ms`. If nothing ends by then, it counts as said: NOVA must not hang on it. */
  private watch(ms: number) {
    if (this.watchdog) clearTimeout(this.watchdog);
    this.watchdog = setTimeout(() => {
      this.watchdog = null;
      if (this.cancelled || this.playingSources.size === 0) return;
      for (const source of this.playingSources) source.onended = null;
      this.playingSources.clear();
      this.settle();
    }, ms + OVERDUE_MS);
  }

  /** Called whenever something ends: goes idle, and resolves once all is said. */
  private settle() {
    if (this.cancelled) return;
    if (this.playingSources.size === 0 && !this.idle) {
      this.idle = true;
      this.stopMeter();
      this.hooks.onAudio?.(false);
    }
    // After the pieces already playing: another voice mustn't talk over them.
    if (this.unsaid && this.playingSources.size === 0) {
      const unsaid = this.unsaid;
      this.unsaid = null;
      this.hooks.onFailed?.(unsaid);
    }
    if (this.finished && this.playingSources.size === 0 && this.next >= this.items.length) this.close();
  }

  private startMeter() {
    if (this.meter || !this.hooks.onLevel) return;
    const samples = new Uint8Array(this.analyser.fftSize);
    this.meter = setInterval(() => {
      this.analyser.getByteTimeDomainData(samples);
      let sum = 0;
      for (const s of samples) sum += ((s - 128) / 128) ** 2;
      this.hooks.onLevel?.(Math.min(1, Math.sqrt(sum / samples.length) * 4));
    }, 70);
  }

  private stopMeter() {
    if (this.meter) clearInterval(this.meter);
    this.meter = null;
  }

  private close() {
    this.stopMeter();
    if (this.budgetTimer) clearTimeout(this.budgetTimer);
    this.budgetTimer = null;
    if (this.watchdog) clearTimeout(this.watchdog);
    this.watchdog = null;
    try {
      this.gain.disconnect();
      this.analyser.disconnect();
    } catch {
      // Already disconnected.
    }
    if (!this.idle) {
      this.idle = true;
      this.hooks.onAudio?.(false);
    }
    this.resolveDone();
  }
}

/** Streamed parts as one buffer, at the first one's rate. */
function joined(context: AudioContext, parts: readonly AudioBuffer[]): AudioBuffer {
  if (parts.length === 1) return parts[0]!;
  const length = parts.reduce((sum, part) => sum + part.length, 0);
  const buffer = context.createBuffer(1, length, parts[0]!.sampleRate);
  let offset = 0;
  for (const part of parts) {
    buffer.copyToChannel(part.getChannelData(0), 0, offset);
    offset += part.length;
  }
  return buffer;
}

/** 16-bit little-endian PCM (what ElevenLabs streams) as samples from -1 to 1. */
export function pcm16(bytes: ArrayBuffer): Float32Array {
  const view = new DataView(bytes);
  const samples = new Float32Array(Math.floor(bytes.byteLength / 2));
  for (let i = 0; i < samples.length; i++) samples[i] = view.getInt16(i * 2, true) / 32768;
  return samples;
}

/** The slowest a Windows voice reads (at half speed), generously. */
const SLOWEST_MS_PER_CHAR = 180;

/** The same, with a Windows voice: the browser queues utterances itself. */
export class WindowsSpeaker implements ReplySpeaker {
  private pending = 0;
  private started = false;
  private finished = false;
  private cancelled = false;
  private playing = false;
  /** Sentences handed over and not yet reported as done, in order. */
  private open: { text: string; end: () => void }[] = [];
  private watchdog: ReturnType<typeof setTimeout> | null = null;
  private done: Promise<void>;
  private resolveDone!: () => void;

  constructor(
    private readonly configure: (utterance: SpeechSynthesisUtterance) => void,
    private readonly hooks: SpeakerHooks = {},
  ) {
    this.done = new Promise((resolve) => (this.resolveDone = resolve));
  }

  get busy(): boolean {
    return !this.cancelled && this.pending > 0;
  }

  enqueue(text: string, options: { first?: boolean; tag?: string } = {}): void {
    if (this.cancelled || this.finished || !text.trim() || typeof speechSynthesis === "undefined") return;
    // A Windows voice only takes text: the user's respellings go in; the shown text keeps its spelling.
    const utterance = new SpeechSynthesisUtterance(respellForVoice(text));
    this.configure(utterance);
    this.pending++;
    utterance.onstart = () => {
      if (this.cancelled) return;
      this.hooks.onPiece?.(options.tag ?? "reply", text, 0);
      if (!this.started) {
        this.started = true;
        this.hooks.onFirstAudio?.();
      }
      if (!this.playing) {
        this.playing = true;
        this.hooks.onAudio?.(true);
      }
    };
    // Each word makes the visualizer jump.
    utterance.onboundary = () => this.hooks.onLevel?.(0.6 + Math.random() * 0.4);
    let over = false;
    const end = () => {
      if (over) return;
      over = true;
      this.open = this.open.filter((sentence) => sentence.end !== end);
      this.watch();
      this.pending = Math.max(0, this.pending - 1);
      if (this.pending === 0 && this.playing) {
        this.playing = false;
        if (!this.cancelled) this.hooks.onAudio?.(false);
      }
      this.settle();
    };
    utterance.onend = end;
    utterance.onerror = end;
    this.open.push({ text, end });
    if (this.open.length === 1) this.watch();
    speechSynthesis.speak(utterance);
  }

  /**
   * Windows sometimes never reports the end of a sentence (its voice was removed, the
   * headphones went away). Far past the time the sentence needs, it counts as said.
   */
  private watch() {
    if (this.watchdog) clearTimeout(this.watchdog);
    this.watchdog = null;
    const now = this.open[0];
    if (!now || this.cancelled) return;
    this.watchdog = setTimeout(now.end, OVERDUE_MS + now.text.length * SLOWEST_MS_PER_CHAR);
  }

  finish(): Promise<void> {
    this.finished = true;
    this.settle();
    return this.done;
  }

  cancel(): void {
    if (this.cancelled) return;
    this.cancelled = true;
    if (this.watchdog) clearTimeout(this.watchdog);
    this.open = [];
    if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
    if (this.playing) {
      this.playing = false;
      this.hooks.onAudio?.(false);
    }
    this.resolveDone();
  }

  private settle() {
    if ((this.finished && this.pending === 0) || this.cancelled) this.resolveDone();
  }
}
