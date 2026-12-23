import { Channel } from "@tauri-apps/api/core";
import { listen as listenTo } from "@tauri-apps/api/event";
import { create } from "zustand";
import { useLive } from "@/features/nova-live/live";
import { callNative } from "@/lib/native";
import { normalizeGerman } from "./speech/normalize.de";
import { loadPronunciations } from "./speech/pronunciation";
import { pcm16, type ReplySpeaker, type SpeakerHooks, StreamingSpeaker, WindowsSpeaker } from "./speech/streamingSpeaker";
import { addTime, count, mark, note } from "./speech/timings";
import type { AgentPrefs } from "./types";
import { setSpeaking } from "./wake";

/** Mirrors `VoiceEvent` in src-tauri/src/voice.rs. */
export type VoiceEvent =
  | { type: "listening"; language: string }
  | { type: "level"; value: number }
  /** Somebody began to speak; the words follow. */
  | { type: "speech" }
  | { type: "hypothesis"; text: string }
  | { type: "processing" }
  | { type: "result"; text: string }
  | { type: "noSpeech"; heard: boolean; switching: boolean; microphone: string | null }
  /** `kind`: `Trouble` in voice.rs. `offlineBytes`: NOVA's offline hearing gets around it and still has to be loaded. */
  | { type: "error"; kind?: string; message: string; settings: VoiceSettingsPage | null; offlineBytes?: number | null };

/** The Windows settings pages that fix a voice problem (voice.rs opens no others). */
export type VoiceSettingsPage = "privacy-speech" | "privacy-microphone" | "speech" | "sound";

/** Mirrors `VoiceInstall` in src-tauri/src/tts.rs: NOVA's own voice on this PC. */
export type NovaVoiceStatus = { state: "missing" } | { state: "downloading"; percent: number } | { state: "ready" } | { state: "failed"; message: string };

interface VoiceState {
  mode: "idle" | "listening" | "processing" | "speaking";
  /** The microphone is open (listening starts a moment after `mode` says so). */
  ready: boolean;
  /** NOVA was called: chime and greeting, the microphone opens right after (see talk.ts). */
  waking: boolean;
  /** The microphone opened by itself after a reply, in case there is more to say. */
  followUp: boolean;
  /** Somebody has begun to speak in this turn. */
  spoke: boolean;
  /** The microphone stayed open after a reply and nobody had more to say: the conversation is over. */
  over: boolean;
  /** Nothing was understood, but somebody else listens from now on: the same turn is worth another try. */
  again: boolean;
  /** Microphone level (listening) or speech activity (speaking), 0–1. */
  level: number;
  transcript: string;
  error: string | null;
  /** The Windows settings page that fixes `error`, if any. */
  errorSettings: VoiceSettingsPage | null;
  /** NOVA's own offline hearing would fix `error`; this much is to be downloaded for it. */
  offlineBytes: number | null;
  /** NOVA's own voice: null until known. */
  novaVoice: NovaVoiceStatus | null;
  /** What NOVA just said around a spoken turn (a greeting, "one moment"), shown in the panel. */
  line: string | null;
  /** Grows when a reply to a spoken request has been said: time to listen again. */
  followUps: number;
  /** Why the online voice isn't speaking right now. */
  onlineVoiceProblem: string | null;
  setLevel: (level: number) => void;
}

export const useVoice = create<VoiceState>()((set) => ({
  mode: "idle",
  ready: false,
  waking: false,
  followUp: false,
  spoke: false,
  over: false,
  again: false,
  level: 0,
  transcript: "",
  error: null,
  errorSettings: null,
  offlineBytes: null,
  novaVoice: null,
  line: null,
  followUps: 0,
  onlineVoiceProblem: null,
  setLevel: (level) => set({ level }),
}));

const NO_WORDS = {
  de: {
    heard: "Ich habe dich gehört, aber kein Wort verstanden. Sag es noch mal, näher am Mikrofon.",
    silent: (microphone: string | null) => (microphone ? `Ich habe nichts gehört. Ist „${shortDevice(microphone)}“ das richtige Mikrofon?` : "Ich habe nichts gehört. Ist das richtige Mikrofon eingestellt?"),
    again: "Das habe ich nicht verstanden. Sag es bitte noch mal.",
    stuck: "Mein Gehör kommt gerade nicht in Gang. Versuch es gleich noch mal.",
  },
  en: {
    heard: "I heard you but didn't catch a word. Say it again, closer to the microphone.",
    silent: (microphone: string | null) => (microphone ? `I didn't hear anything. Is “${shortDevice(microphone)}” the right microphone?` : "I didn't hear anything. Is the right microphone selected?"),
    again: "I didn't catch that. Please say it again.",
    stuck: "I can't get my hearing started right now. Try again in a moment.",
  },
} as const;

/** "Mikrofon (fifine Microphone)" → "fifine Microphone": the part that tells one device from another. */
function shortDevice(name: string): string {
  const inner = /\(([^()]{3,})\)\s*$/.exec(name)?.[1] ?? name;
  return inner.length > 34 ? `${inner.slice(0, 33).trimEnd()}…` : inner;
}

/** The turn the microphone is open for; what an older one still reports is nobody's business any more. */
let hearing: { turn: number; letGo: () => void } | null = null;
/** Like `turn` below: grows across reloads, so Rust can tell a late "stop" from the next turn. */
let hearingTurn = Date.now();
/** The microphone should be open by now, even if a model had to be loaded first. */
const OPENS_WITHIN_MS = 25_000;

/**
 * One spoken turn: opens the microphone until the user stops speaking (or
 * calls `stopListening`). Resolves with the recognized text, or null.
 * `quiet`: the microphone opened by itself, so silence is no problem to report.
 * One at a time: a turn still running is dropped first.
 */
export async function listen(german = false, onTranscript?: (text: string) => void, quiet = false): Promise<string | null> {
  if (hearing) stopListening(true);
  stopSpeaking();
  mark("listenCall");
  const mine = ++hearingTurn;
  const words = NO_WORDS[german ? "de" : "en"];
  const dropped = new Promise<void>((resolve) => (hearing = { turn: mine, letGo: resolve }));
  const current = () => hearing?.turn === mine;
  useVoice.setState({ mode: "listening", ready: false, waking: false, followUp: quiet, spoke: false, over: false, again: false, level: 0, transcript: "", error: null, errorSettings: null, offlineBytes: null });
  let result: string | null = null;
  const stuck = setTimeout(() => {
    if (!current()) return;
    stopListening(true);
    useVoice.setState({ error: words.stuck });
  }, OPENS_WITHIN_MS);
  const channel = new Channel<VoiceEvent>();
  channel.onmessage = (event) => {
    if (!current()) return;
    switch (event.type) {
      case "level":
        useVoice.setState({ level: event.value });
        break;
      case "speech":
        useVoice.setState({ spoke: true });
        break;
      case "hypothesis":
        useVoice.setState({ transcript: event.text, spoke: true });
        onTranscript?.(event.text);
        break;
      case "processing":
        mark("speechEnd");
        useVoice.setState({ mode: "processing", level: 0 });
        break;
      case "result":
        mark("sttResult");
        result = event.text;
        useVoice.setState({ transcript: event.text });
        break;
      case "noSpeech":
        // Nobody asked NOVA to listen: a cough or the TV is no reason to speak up.
        if (quiet) break;
        if (event.switching) useVoice.setState({ again: true, line: words.again });
        else if (event.heard) useVoice.setState({ error: words.heard });
        else useVoice.setState({ error: words.silent(event.microphone), errorSettings: "sound" });
        break;
      case "error":
        clearTimeout(stuck);
        useVoice.setState({ error: event.message, errorSettings: event.settings, offlineBytes: event.offlineBytes ?? null });
        break;
      case "listening":
        clearTimeout(stuck);
        mark("micReady");
        // Also back from "processing": Windows may have given up and the offline recognizer took over.
        useVoice.setState({ mode: "listening", ready: true });
        break;
    }
  };
  const running = callNative("voice_listen", { onEvent: channel, quiet, turn: mine }).catch((error: unknown) => {
    console.warn("NOVA voice_listen:", error);
    if (current()) useVoice.setState({ error: words.stuck });
  });
  await Promise.race([running, dropped]);
  clearTimeout(stuck);
  if (!current()) return null;
  hearing = null;
  useVoice.setState({ mode: "idle", ready: false, followUp: false, level: 0 });
  return result;
}

export function openVoiceSettings(page: VoiceSettingsPage): void {
  void callNative("voice_open_settings", { page }).catch(() => {});
}

/**
 * Closes the microphone. What was said so far is still understood; with `discard`
 * (cancelled or closed) the turn is over at once and says nothing any more.
 */
export function stopListening(discard = false): void {
  const turn = hearing?.turn;
  void callNative("voice_stop", { discard, turn }).catch(() => {});
  if (!discard || !hearing) return;
  const { letGo } = hearing;
  hearing = null;
  useVoice.setState({ mode: "idle", ready: false, followUp: false, again: false, level: 0, transcript: "" });
  letGo();
}

/** Forgets what went wrong: something new begins. */
export function clearVoiceError(): void {
  useVoice.setState({ error: null, errorSettings: null, offlineBytes: null });
}

// ---------------------------------------------------------------------------
// Spoken replies: NOVA's own voice (Thorsten, offline), or a Windows voice
// ---------------------------------------------------------------------------

/** The `voice` preference for NOVA's own voice. "" (automatic) also uses it for German. */
export const NOVA_VOICE = "nova:thorsten";

/** Markdown and symbols removed so replies read naturally. */
export function speakableText(markdown: string): string {
  return markdown
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/^\s*[-*•]\s+/gm, "")
    // "1. Foo" in a list is read "1: Foo", not as a sentence end.
    .replace(/^\s*(\d{1,3})[.)]\s+/gm, "$1: ")
    .replace(/(\*\*|__|\*|_)(.+?)\1/g, "$2")
    .replace(/[A-Za-z]:\\[^\s,;]+/g, "")
    .replace(/[\p{Extended_Pictographic}\u{FE0F}\u{200D}]/gu, "")
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * Pieces NOVA's voice says one after another: whole sentences, very short
 * ones joined, very long ones cut at a comma (or a space), so the first one is
 * ready quickly.
 */
export function speechChunks(text: string, longest = 220): string[] {
  const chunks: string[] = [];
  for (const sentence of text.split(/(?<=[.!?…:;])\s+/)) {
    let rest = sentence.trim();
    while (rest.length > longest) {
      const cut = Math.max(rest.lastIndexOf(", ", longest), rest.lastIndexOf(" ", longest));
      const at = cut > longest / 3 ? cut + 1 : longest;
      chunks.push(rest.slice(0, at).trim());
      rest = rest.slice(at).trim();
    }
    if (!rest) continue;
    const last = chunks.length - 1;
    // Only very short sentences ride along with the one before; the first
    // piece stays on its own, so NOVA starts talking sooner. Each piece is
    // made while the one before plays.
    if (last > 0 && rest.length < 24 && chunks[last]!.length + rest.length < longest) chunks[last] += ` ${rest}`;
    else chunks.push(rest);
  }
  return chunks;
}

export function voices(): SpeechSynthesisVoice[] {
  return typeof speechSynthesis === "undefined" ? [] : speechSynthesis.getVoices();
}

const GERMAN = /\b(und|ich|nicht|der|die|das|ist|du|sie|mit|für|auf|eine?n?|dir|mir|dich|mich|bin|bist|kann|womit|hallo|moment|klar|geht|mach|bitte|danke|nein|gerne?|heute|wird|sind|hast|haben)\b|[äöüß]/i;
const ENGLISH = /\b(the|and|you|is|are|what|this|that|with|for|of|it|can|sure|got)\b/i;

/**
 * Whether NOVA's own (German) voice says `text`: chosen, or automatic and
 * the text is German — or, when NOVA talks German (`german`), the text is
 * at least not recognizably English ("Geht klar." has no telltale word).
 */
export function usesNovaVoice(text: string, preferred: string, german = false): boolean {
  if (preferred.startsWith("nova:")) return true;
  if (preferred !== "") return false;
  return GERMAN.test(text) || (german && !ENGLISH.test(text));
}

function pickVoice(text: string, preferred: string): SpeechSynthesisVoice | undefined {
  const all = voices();
  const chosen = preferred ? all.find((v) => v.name === preferred) : undefined;
  if (chosen) return chosen;
  const lang = GERMAN.test(text) ? "de" : "en";
  return all.find((v) => v.lang.toLowerCase().startsWith(lang) && v.localService) ?? all.find((v) => v.lang.toLowerCase().startsWith(lang)) ?? all.find((v) => v.default);
}

/**
 * What speaks now; anything still queued sees a newer turn and ends. Turn
 * numbers start at the clock so they keep growing across panel reloads (the
 * backend remembers which turns were stopped).
 */
let turn = Date.now();
let active: ReplySpeaker | null = null;
let audio: AudioContext | null = null;
/** A reply being spoken while it streams in (see speech/director.ts). */
let activeReply: { cancel: () => void } | null = null;

type SpeechPrefs = Pick<AgentPrefs, "voice" | "speechRate" | "speechVolume">;

/** Faster than this, a line came from the disk and not from the online service. */
const ONLINE_CACHE_MS = 300;
const ONLINE_LINE_PAUSE_MS = 20_000;
/** An online voice that refused isn't asked again for this long: NOVA's own voice speaks at once. */
const ONLINE_REST_MS = 60_000;
let onlineRestsUntil = 0;
let preparing = 0;

/** NOVA's fixed lines (greetings, "one moment") made ahead, so they play at once. */
const madeAhead = new Map<string, ArrayBuffer>();
const aheadKey = (voice: string, text: string, rate: number) => `${voice}|${rate}|${text}`;

/** The NOVA voice id used for `preferred` ("" = automatic → Thorsten). */
function novaVoiceId(preferred: string): string {
  return preferred.startsWith("nova:") ? preferred : NOVA_VOICE;
}

/** "online:gemini:Kore", "online:elevenlabs:…": a voice that lives at an online service. */
export function isOnlineVoice(voice: string): boolean {
  return voice.startsWith("online:");
}

function synthesizeChunk(text: string, rate: number, voice: string): Promise<ArrayBuffer> {
  const ready = madeAhead.get(aheadKey(voice, text, rate));
  // Playing detaches the buffer: hand out a copy.
  return ready ? Promise.resolve(ready.slice(0)) : callNative<ArrayBuffer>("tts_speak", { text, rate, voice, turn });
}

/** ElevenLabs streams its audio; Gemini answers in one piece. */
export function streamsVoice(voice: string): boolean {
  return voice.startsWith("online:elevenlabs:");
}

/** ElevenLabs' streamed audio: 16-bit mono PCM at this rate (STREAM_RATE in online_voice.rs). */
const STREAM_RATE = 24_000;

/** One piece from ElevenLabs, part by part as it is made; a problem is shown and passed on. */
async function streamOnline(text: string, rate: number, voice: string, german: boolean, onAudio: (samples: Float32Array, sampleRate: number) => void): Promise<void> {
  const started = performance.now();
  let first = true;
  const channel = new Channel<ArrayBuffer>();
  channel.onmessage = (bytes) => {
    if (first) {
      first = false;
      addTime("synthMs", performance.now() - started);
    }
    onAudio(pcm16(bytes), STREAM_RATE);
  };
  try {
    const language = usesNovaVoice(text, "", german) ? "de" : "en";
    await callNative<number>("tts_stream", { text, rate, voice, turn, language, onAudio: channel });
    useVoice.setState({ onlineVoiceProblem: null });
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    if (reason !== "Cancelled") useVoice.setState({ onlineVoiceProblem: reason });
    throw error;
  }
}

/** One piece from an online voice; a problem is shown and passed on, so another voice takes over. */
async function synthesizeOnline(text: string, rate: number, voice: string, german: boolean): Promise<ArrayBuffer> {
  try {
    const language = usesNovaVoice(text, "", german) ? "de" : "en";
    const audio = await callNative<ArrayBuffer>("tts_speak", { text, rate, voice, turn, language, keep: FIXED_LINES.has(text) });
    useVoice.setState({ onlineVoiceProblem: null });
    return audio;
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    if (reason !== "Cancelled") useVoice.setState({ onlineVoiceProblem: reason });
    throw error;
  }
}

/**
 * Makes NOVA's fixed lines (greetings, "one moment", …) ahead of time, and
 * keeps its voice warm. `busy`: a reply is on its way; it goes first.
 */
export async function prepareNovaLines(language: string, rate: number, preferred = "", busy: () => boolean = () => false): Promise<void> {
  // Only the latest settings count: dragging the speed slider mustn't spend a request per step.
  const mine = ++preparing;
  await new Promise((resolve) => setTimeout(resolve, 1500));
  if (mine !== preparing) return;
  const online = isOnlineVoice(preferred);
  const voice = online ? preferred : novaVoiceId(preferred);
  const german = speaksGerman(language);
  const lines = LINES[german ? "de" : "en"];
  for (const line of [...lines.greet, ...lines.ack, ...lines.confirm, ...lines.failed, ...lines.code]) {
    const spoken = speakableText(line);
    for (const chunk of online ? [spoken] : speechChunks(normalizeGerman(spoken))) {
      const key = aheadKey(voice, chunk, rate);
      if (madeAhead.has(key)) continue;
      while (speechActive() || busy()) await new Promise((resolve) => setTimeout(resolve, 500));
      if (mine !== preparing) return;
      try {
        const started = Date.now();
        // Kept on disk for online voices, so each line costs one request ever.
        madeAhead.set(key, await callNative<ArrayBuffer>("tts_speak", online ? { text: chunk, rate, voice, language: german ? "de" : "en", keep: true } : { text: chunk, rate, voice }));
        // Free online voices allow only a few requests a minute; the replies need them more.
        if (online && Date.now() - started > ONLINE_CACHE_MS) await new Promise((resolve) => setTimeout(resolve, ONLINE_LINE_PAUSE_MS));
      } catch {
        return;
      }
    }
  }
}

/**
 * Keeps "Hey NOVA" and the clap detector paused while NOVA speaks: renewed
 * while a long reply plays, let go a few seconds after the audio runs out (a
 * reply waiting for a tool or a confirmation) or right at the end.
 */
class SpeakingLease {
  private held = false;
  private heartbeat: ReturnType<typeof setInterval> | null = null;
  private letGo: ReturnType<typeof setTimeout> | null = null;

  hold() {
    if (this.letGo) clearTimeout(this.letGo);
    this.letGo = null;
    if (this.held) return;
    this.held = true;
    setSpeaking(true);
    this.heartbeat = setInterval(() => setSpeaking(true), 30_000);
  }

  /** Lets go after `afterMs` unless audio comes back first. */
  release(afterMs = 0) {
    if (!this.held) return;
    if (this.letGo) clearTimeout(this.letGo);
    const go = () => {
      this.letGo = null;
      if (this.heartbeat) clearInterval(this.heartbeat);
      this.heartbeat = null;
      this.held = false;
      setSpeaking(false);
    };
    if (afterMs > 0) this.letGo = setTimeout(go, afterMs);
    else go();
  }
}

const lease = new SpeakingLease();

export interface ReplySpeakerOptions {
  /** Names the pieces in the turn timings ("reply", "greet", …). */
  label?: string;
  /** NOVA talks German now (its language setting). */
  german?: boolean;
  /** Pieces that go through `onPiece` (for shown lines and timings); `durationMs` when the voice knows it. */
  onPiece?: (tag: string, text: string, delayMs: number, durationMs?: number) => void;
}

/**
 * A speaker for one reply, chosen for its first piece: NOVA's own voice when
 * it is picked (or automatic and the text is German) and downloaded, else a
 * Windows voice. If NOVA's voice fails part-way, a Windows voice says the rest.
 */
export function createReplySpeaker(sample: string, prefs: SpeechPrefs, options: ReplySpeakerOptions = {}): { speaker: ReplySpeaker; nova: boolean } {
  // The user's pronunciations, for the Windows voices (NOVA's own and online voices get them in the backend).
  void loadPronunciations();
  const label = options.label ?? "reply";
  // Trying a voice in Settings asks it every time.
  if (isOnlineVoice(prefs.voice) && label !== "test" && Date.now() < onlineRestsUntil) return createReplySpeaker(sample, { ...prefs, voice: "" }, options);
  let fallback: ReplySpeaker | null = null;
  const hooks: SpeakerHooks = {
    onAudio: (playing) => {
      if (playing) {
        lease.hold();
        useVoice.setState({ mode: "speaking", level: 0.5, error: null });
      } else {
        // Waiting for more of the reply (a tool, a confirmation) lets the wake listener back in after a while.
        // Not in NOVA Live: it takes nothing in while NOVA counts as speaking, and nobody would hear "Stopp".
        lease.release(useLive.getState().view.on ? 0 : 8_000);
        if (useVoice.getState().mode === "speaking") useVoice.setState({ mode: "idle", level: 0 });
      }
    },
    onFirstAudio: () => mark(`${label}FirstAudio`),
    onLevel: (level) => useVoice.setState({ level }),
    onGap: (ms) => addTime("audioGapMs", ms),
    onPiece: (tag, text, delayMs, durationMs) => {
      count("pieces");
      options.onPiece?.(tag, text, delayMs, durationMs);
    },
  };
  const windows = (text: string, more: SpeakerHooks = hooks) =>
    new WindowsSpeaker((utterance) => {
      const voice = pickVoice(text, prefs.voice.startsWith("nova:") ? "" : prefs.voice);
      if (voice) {
        utterance.voice = voice;
        utterance.lang = voice.lang;
      }
      utterance.rate = prefs.speechRate;
      utterance.volume = prefs.speechVolume;
    }, more);

  const online = isOnlineVoice(prefs.voice);
  const status = useVoice.getState().novaVoice;
  const wantsNova = usesNovaVoice(sample, prefs.voice, options.german);
  if (!online && wantsNova && status?.state === "missing") void installNovaVoice();
  if (!online && (!wantsNova || status?.state !== "ready")) {
    note("voice", "windows");
    return { speaker: windows(sample), nova: false };
  }
  const voice = online ? prefs.voice : novaVoiceId(prefs.voice);
  note("voice", voice);
  audio ??= new AudioContext();
  const context = audio;
  void context.resume().catch(() => {});
  // An online voice gives way to NOVA's own voice (which gives way to a Windows
  // voice); its text isn't prepared for NOVA's voices, so that happens here.
  let prepare = (text: string) => text;
  const nova = new StreamingSpeaker(
    {
      synth: (text) => {
        const started = performance.now();
        const made = online ? synthesizeOnline(text, prefs.speechRate, voice, options.german ?? false) : synthesizeChunk(text, prefs.speechRate, voice);
        return made.then((wav) => {
          addTime("synthMs", performance.now() - started);
          return wav;
        });
      },
      // ElevenLabs streams: NOVA starts talking ~150 ms after asking, not after the whole sentence.
      // Fixed lines are made whole once and kept, so they still go through `synth`.
      stream: (text, onAudio) => (streamsVoice(voice) && !FIXED_LINES.has(text) ? streamOnline(text, prefs.speechRate, voice, options.german ?? false, onAudio) : null),
      cached: (text) => madeAhead.get(aheadKey(voice, text, prefs.speechRate))?.slice(0) ?? null,
      context: () => context,
    },
    prefs.speechVolume,
    {
      ...hooks,
      onFailed: (unsaid) => {
        count("voiceFailures");
        if (online) onlineRestsUntil = Date.now() + ONLINE_REST_MS;
        if (!fallback && online) {
          const local = createReplySpeaker(unsaid.join(" "), { ...prefs, voice: "" }, options);
          fallback = local.speaker;
          if (local.nova) prepare = normalizeGerman;
        }
        fallback ??= windows(unsaid.join(" "));
        for (const text of unsaid) fallback.enqueue(prepare(text));
      },
    },
    online,
  );
  // One object for the caller: the fallback takes over once NOVA's voice failed.
  const speaker: ReplySpeaker = {
    enqueue: (text, opts) => (fallback ? fallback.enqueue(prepare(text), opts) : nova.enqueue(text, opts)),
    finish: async () => {
      await nova.finish();
      if (fallback) await fallback.finish();
    },
    cancel: () => {
      nova.cancel();
      fallback?.cancel();
    },
    get busy() {
      return nova.busy || (fallback?.busy ?? false);
    },
  };
  return { speaker, nova: !online };
}

/**
 * Reads `text` aloud. Resolves when finished or interrupted. `label` names
 * it in the turn timings; `german`: NOVA talks German now.
 */
export async function speak(text: string, prefs: SpeechPrefs, label = "reply", german = false): Promise<void> {
  const spoken = speakableText(text);
  if (!spoken) return;
  stopSpeaking();
  const mine = ++turn;
  mark(`${label}SpeakCall`);
  const { speaker, nova } = createReplySpeaker(spoken, prefs, { label, german });
  active = speaker;
  // An online voice gets a fixed line whole: that's what is kept on disk, and one request.
  const pieces = isOnlineVoice(prefs.voice) && FIXED_LINES.has(spoken) ? [spoken] : speechChunks(nova ? normalizeGerman(spoken) : spoken);
  for (const chunk of pieces) speaker.enqueue(chunk);
  await speaker.finish();
  if (mine !== turn) return;
  active = null;
  lease.release();
  mark(`${label}End`);
  if (useVoice.getState().mode === "speaking") useVoice.setState({ mode: "idle", level: 0 });
}

/** The reply director registers what it is speaking, so `stopSpeaking` reaches it. */
export function setActiveReply(reply: { cancel: () => void } | null): void {
  activeReply = reply;
}

/** Called by the director when a reply has been said completely. */
export function replySpoken(): void {
  lease.release();
}

/** A reply to a spoken request has been said: the panel opens the microphone again. */
export function requestFollowUp(): void {
  useVoice.setState((s) => ({ followUps: s.followUps + 1 }));
}

/**
 * Whether `text` can be said right away: a Windows voice can, NOVA's voice
 * only once the line was made ahead (otherwise it would hold up the reply).
 */
export function lineReady(text: string, prefs: SpeechPrefs): boolean {
  const spoken = speakableText(text);
  if (isOnlineVoice(prefs.voice)) return madeAhead.has(aheadKey(prefs.voice, spoken, prefs.speechRate));
  if (!usesNovaVoice(spoken, prefs.voice) || useVoice.getState().novaVoice?.state !== "ready") return true;
  const voice = novaVoiceId(prefs.voice);
  return speechChunks(normalizeGerman(spoken)).every((chunk) => madeAhead.has(aheadKey(voice, chunk, prefs.speechRate)));
}

/** Something is being said, or a reply is still being spoken as it arrives. */
export function speechActive(): boolean {
  return activeReply !== null || (active?.busy ?? false) || useVoice.getState().mode === "speaking";
}

/** Whether NOVA can be heard right now (a reply that is only on its way can't). */
export function speechAudible(): boolean {
  return (active?.busy ?? false) || useVoice.getState().mode === "speaking";
}

/** A new turn number; work for older turns is dropped. */
export function nextSpeechTurn(): number {
  return ++turn;
}

export function speechTurn(): number {
  return turn;
}

/** Stops whatever NOVA says now, including a reply still streaming in. */
export function stopSpeaking(): void {
  const stopped = turn;
  turn++;
  void callNative("tts_cancel", { turn: stopped }).catch(() => {});
  if (typeof speechSynthesis !== "undefined" && (speechSynthesis.speaking || speechSynthesis.pending)) speechSynthesis.cancel();
  active?.cancel();
  active = null;
  const reply = activeReply;
  activeReply = null;
  reply?.cancel();
  lease.release();
  if (useVoice.getState().mode === "speaking") useVoice.setState({ mode: "idle", level: 0 });
}

// ---------------------------------------------------------------------------
// NOVA's own voice: downloaded once
// ---------------------------------------------------------------------------

export async function refreshNovaVoice(): Promise<NovaVoiceStatus | null> {
  try {
    const status = await callNative<NovaVoiceStatus>("tts_status");
    useVoice.setState({ novaVoice: status });
    return status;
  } catch {
    return null;
  }
}

/** Starts downloading NOVA's voice (if it isn't there or coming already). */
export async function installNovaVoice(): Promise<void> {
  try {
    useVoice.setState({ novaVoice: await callNative<NovaVoiceStatus>("tts_install") });
  } catch (error) {
    useVoice.setState({ novaVoice: { state: "failed", message: error instanceof Error ? error.message : String(error) } });
  }
}

/** Keeps `useVoice().novaVoice` current; returns the unsubscribe function. */
export function watchNovaVoice(): () => void {
  void refreshNovaVoice();
  const stop = listenTo<NovaVoiceStatus>("tts://status", (event) => useVoice.setState({ novaVoice: event.payload }));
  return () => void stop.then((unlisten) => unlisten()).catch(() => {});
}

// ---------------------------------------------------------------------------
// What NOVA says around a spoken turn
// ---------------------------------------------------------------------------

const LINES = {
  de: {
    greet: ["Hey! Was kann ich für dich tun?", "Ich bin da. Was liegt an?", "Was kann ich heute für dich tun?", "Hi! Womit kann ich dir helfen?", "Schön, dich zu hören. Was brauchst du?"],
    // Short: they only play when the answer takes a moment, and the answer waits until they are said.
    ack: ["Einen Moment.", "Alles klar, Moment.", "Mach ich.", "Okay, Moment.", "Geht klar."],
    confirm: ["Dafür brauche ich kurz dein OK."],
    failed: ["Da ist leider etwas schiefgegangen."],
    code: ["Den Code findest du im Chat."],
    scanClean: ["Der Virenscan ist fertig. Alles sauber."],
    scanThreats: ["Der Virenscan hat etwas gefunden. Schau bitte kurz in die Windows-Sicherheit."],
    scanFailed: ["Der Virenscan konnte nicht laufen. Schau bitte kurz in die Windows-Sicherheit."],
    bye: ["Alles klar, wir fangen neu an."],
  },
  en: {
    greet: ["Hey! What can I do for you?", "I'm here. What's up?", "What can I do for you today?", "Hi! How can I help?", "Good to hear you. What do you need?"],
    ack: ["One moment.", "On it.", "Sure, one sec.", "Okay, one moment.", "Got it."],
    confirm: ["I need your okay for that."],
    failed: ["Sorry, something went wrong."],
    code: ["You'll find the code in the chat."],
    scanClean: ["The virus scan is finished. All clean."],
    scanThreats: ["The virus scan found something. Please take a look at Windows Security."],
    scanFailed: ["The virus scan couldn't run. Please take a look at Windows Security."],
    bye: ["Okay, starting fresh."],
  },
} as const;

const STOP_PHRASES = new Set([
  "stopp", "stop", "halt", "ende", "beenden", "schluss", "tschüss", "tschüs", "ciao", "bye", "das wars", "das war s", "das war es",
  "danke das wars", "danke das war s", "neuer chat", "neues gespräch", "fang neu an", "new chat", "that s all", "goodbye",
]);

/** What was said, without punctuation, case and NOVA's name around it ("Hey NOVA, Stopp!" → "stopp"). */
function bareCommand(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim()
    .replace(/^(?:(?:hey|hallo|hi|okay|ok) )?nova /, "")
    .replace(/ nova$/, "");
}

/** "Nova, Stopp", "Tschüss" or "Neuer Chat": the whole utterance, nothing else, ends the conversation. */
export function isStopCommand(text: string): boolean {
  return STOP_PHRASES.has(bareCommand(text));
}

// How the recognizer writes "live" (measured with NOVA's own voice: "Laif" → "Live", "Leif" →
// "Life", "Hey Nova, live" → "Heinova, live"), and the words that may stand around it in a
// request to start NOVA Live. Kept the same as `is_live_start` in nova_live/command.rs.
const LIVE_WORDS = new Set(["live", "life", "leif", "laif", "lajf", "lyfe", "livemodus", "lifemodus"]);
const LIVE_FILLERS = new Set([
  "hey", "hallo", "hi", "ok", "okay", "nova", "heinova", "hainova", "heynova", "bitte", "mal", "jetzt", "doch", "du", "ich", "will", "möchte", "würde", "gern", "gerne", "kannst", "könntest", "den", "die", "das", "dem", "der", "einen", "in", "im", "zum", "zur", "modus", "mode", "an", "ein", "starte", "start", "starten", "aktiviere", "aktivieren", "mach", "mache", "machen", "schalt", "schalte", "schalten", "einschalten", "geh", "gehe", "gehen", "go", "wechsel", "wechsle", "wechseln", "geht", "los", "lass", "uns", "nach", "auf", "äh", "ähm", "also", "und",
  "öffne", "öffnen", "oeffne", "anmachen", "anschalten", "beginne", "beginnen", "mir", "dich",
]);

/**
 * "Live", "Hey NOVA, live", "Starte bitte den Live-Modus", "Kannst du in den Live-Modus gehen":
 * a short request with "live" in it and nothing else that means something starts NOVA Live.
 * "Live-Musik" or "Spiel Live-Videos von …" are requests for NOVA AI like any other.
 */
export function isLiveCommand(text: string): boolean {
  // "Novalive", "NovaLive": the recognizer also writes both words as one.
  const apart = (word: string) => (/^(?:nova|nowa|nofa)/u.test(word) && LIVE_WORDS.has(word.slice(4)) ? [word.slice(0, 4), word.slice(4)] : [word]);
  const words = text.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean).flatMap(apart);
  if (words.length === 0 || words.length > 8) return false;
  // A single letter is the recognizer's noise ("D life").
  const plain = words.some((w) => LIVE_WORDS.has(w)) && words.every((w) => LIVE_WORDS.has(w) || LIVE_FILLERS.has(w) || [...w].length === 1);
  return plain || liveMisheard(words);
}

// What "NOVA" and "NOVA Live" become (measured 2026-12-21: "Öffne nur live", "Öffnen nur bei
// live", "Öffne Manova Live", "Öffne Nova Leibe"). The same as `live_misheard` in
// nova_live/command.rs; both are checked against live-phrases.json.
const NAME_MISHEARD = new Set(["nur", "nora", "noah", "noa", "nover", "nower", "nowa", "nofa", "nuva", "nova", "novar", "nowar", "norwa", "nava", "manova", "innova", "inova", "genova"]);
const NAME_REST = new Set(["bei", "ver", "wer", "war", "va", "wa", "over"]);
const OPENS = new Set(["öffne", "öffnen", "öffnet", "offne", "offen", "oeffne", "starte", "start", "starten", "aktiviere", "mach"]);
const NOT_NOW = new Set(["nicht", "nie", "kein", "keine", "ohne", "aus", "zu", "beende", "beenden", "stopp", "stop", "stoppe", "schließ", "schließe", "schließen", "verlasse", "was", "wie", "wann", "wo", "wer", "warum", "wieso", "ist", "war", "hat", "über", "von", "erzähl", "erklär", "what", "how", "about", "is"]);
const LIVE_TAIL = new Set(["modus", "mode", "auf", "an", "öffnen", "starten", "bitte"]);

function liveMisheard(words: readonly string[]): boolean {
  const said = [...words];
  while (said.length > 0 && LIVE_TAIL.has(said[said.length - 1]!)) said.pop();
  const last = said.pop();
  if (!last) return false;
  if (said.length > 1 && NAME_REST.has(said[said.length - 1]!) && NAME_MISHEARD.has(said[said.length - 2]!)) said.pop();
  const name = said.pop();
  if (!name || !NAME_MISHEARD.has(name) || said.some((w) => NOT_NOW.has(w))) return false;
  const live = LIVE_WORDS.has(last);
  const opens = said.some((w) => OPENS.has(w));
  const known = said.every((w) => OPENS.has(w) || LIVE_FILLERS.has(w) || w === "mir" || [...w].length === 1);
  // The name is clear, so little is needed of the rest.
  if (name.endsWith("nova")) return (live && said.length <= 4) || (/^l[aeiy].{0,3}$/u.test(last) && opens && known);
  return live && known && (opens || said.length === 0);
}

const FIXED_LINES: ReadonlySet<string> = new Set(Object.values(LINES).flatMap((lines) => Object.values(lines).flat()));

/**
 * NOVA talks German. Only a language the user picked on purpose (English in
 * the voice settings) changes that; "auto" stays German on every system.
 */
export function speaksGerman(language: string): boolean {
  const tag = language.toLowerCase();
  return tag === "auto" || tag === "" || tag.startsWith("de");
}

/**
 * A line NOVA says around a spoken turn: a greeting after waking, an
 * acknowledgement once a spoken request is sent, a request to confirm, a
 * failure, or a pointer to code it won't read out.
 */
export function voiceLine(kind: keyof (typeof LINES)["de"], language: string, random = Math.random): string {
  const lines = LINES[speaksGerman(language) ? "de" : "en"][kind];
  return lines[Math.floor(random() * lines.length) % lines.length]!;
}
