import type { IslandAssistant } from "@/features/island/assistant";
import { DEFAULT_ISLAND_PREFS } from "@/features/island/types";
import type { SpeechSetup } from "../speech/api";
import type { AgentEvent, AgentPrefs, AgentStatus, WakeCall } from "../types";
import type { VoiceEvent } from "../voice";

/**
 * A PC for flow.test.tsx: one event bus between the island and NOVA's engine, and everything
 * Rust does for a talk (assistant.rs, voice.rs, speech/setup.rs, the AI), with the same rules:
 * one microphone, one running request, a panel that opens and closes. It notes every time
 * something happens that must never happen.
 */
type Handler = (event: { event: string; id: number; payload: unknown }) => void;

const PREFS: AgentPrefs = {
  provider: "gemini",
  models: {},
  effort: "low",
  monthlyLimitUsd: null,
  speakReplies: false,
  voice: "",
  speechRate: 1,
  speechVolume: 1,
  language: "de",
  keepListening: true,
  autoMode: false,
  memory: false,
};

/** The microphone of one spoken turn. */
interface Mic {
  turn: number;
  quiet: boolean;
  send: (event: VoiceEvent) => void;
  end: () => void;
}

/** One request NOVA AI is working on. */
interface Run {
  text: string;
  voice: boolean;
  send: (event: AgentEvent) => void;
  end: () => void;
}

const fresh = () => ({
  /** Everything called in Rust, in order. */
  calls: [] as { command: string; args: Record<string, unknown> }[],
  /** What must never happen, e.g. two microphones open at once. */
  faults: [] as string[],
  open: false,
  collapsing: false,
  generation: 0,
  inGame: false,
  /** Something can listen on this PC (voice.rs `can_listen`). */
  hears: true,
  mic: null as Mic | null,
  run: null as Run | null,
  /** The microphone opens by itself this soon; null: never. */
  micOpensAfter: 120 as number | null,
  /** What a turn ends with instead of opening the microphone. */
  micFails: null as VoiceEvent | null,
  /** The AI lets go of a stopped request after this long. */
  letsGoAfter: 30,
  agent: { prefs: PREFS, activeProvider: "gemini", activeModel: "gemini-3-flash", keys: {}, usageThisMonth: {}, running: false } as AgentStatus,
  setup: { hears: true, hearing: "offline", hearingBytes: 0, voice: "nova:thorsten", voiceReady: true, voiceBytes: 0, work: { state: "idle" }, covered: false } as SpeechSetup,
  /** What the engine told the island last. */
  shown: null as IslandAssistant | null,
  /** Answers of other commands, by name. */
  answers: new Map<string, (args: Record<string, unknown>) => unknown>(),
});

const listeners = new Map<string, Set<Handler>>();

export const pc = {
  ...fresh(),

  reset() {
    // Nothing of the test before may still be waiting for an answer.
    pc.endMic();
    pc.endRun();
    Object.assign(pc, fresh());
  },

  // -- The event bus -------------------------------------------------------------------

  listen: async (name: string, handler: Handler) => {
    const set = listeners.get(name) ?? new Set<Handler>();
    listeners.set(name, set);
    set.add(handler);
    return () => void set.delete(handler);
  },

  emit: async (name: string, payload?: unknown) => {
    if (name === "island://assistant") pc.shown = payload as IslandAssistant;
    for (const handler of [...(listeners.get(name) ?? [])]) handler({ event: name, id: 0, payload });
  },

  // -- Being called ----------------------------------------------------------------------

  wake(call: Partial<WakeCall>, fromIsland = false) {
    const full: WakeCall = { source: "phrase", listen: true, hears: pc.hears, chime: true, request: null, toggle: false, ...call, headless: pc.inGame && !fromIsland };
    if (full.headless || (pc.open && !pc.collapsing)) {
      void pc.emit("assistant://wake", full);
      return;
    }
    pc.open = true;
    pc.collapsing = false;
    pc.generation++;
    void pc.emit("assistant://expand", { origin: "topLeft", wake: full });
  },

  shortcut: () => pc.wake({ source: "click", toggle: true }),

  collapse() {
    if (!pc.open) return;
    pc.collapsing = true;
    const generation = ++pc.generation;
    void pc.emit("assistant://collapse", { generation });
    setTimeout(() => pc.hide(generation), 600);
  },

  hide(generation: number) {
    if (generation !== pc.generation) return;
    pc.open = false;
    pc.collapsing = false;
  },

  // -- What the test makes happen --------------------------------------------------------

  /** NOVA's settings are changed somewhere else. */
  change(prefs: Partial<AgentPrefs>) {
    pc.agent = { ...pc.agent, prefs: { ...pc.agent.prefs, ...prefs } };
    void pc.emit("assistant://agent", pc.agent);
  },

  /** NOVA Live's state goes to every window (nova_live/mod.rs `update`); on, listening, unless told otherwise. */
  live(patch: Record<string, unknown> = {}) {
    void pc.emit("nova-live://state", { on: true, phase: "listening", heard: "", final: true, did: null, problem: null, dictating: false, level: 0, since: 1, ...patch });
  },

  /** Live hands a request to the AI (nova_live/mod.rs `ask_ai`, assistant.rs `hand_on`): without opening the panel. */
  handOn(request: string) {
    pc.live({ phase: "thinking", heard: request });
    void pc.emit("assistant://wake", { source: "typed", listen: false, hears: true, chime: false, headless: !(pc.open && !pc.collapsing), request, toggle: false } satisfies WakeCall);
    pc.live({ heard: request });
  },

  /** The user speaks: the words come in, then the turn ends with them. */
  say(text: string) {
    const { mic } = pc;
    if (!mic) throw new Error(`nobody listens to "${text}"`);
    mic.send({ type: "speech" });
    mic.send({ type: "hypothesis", text });
    mic.send({ type: "processing" });
    mic.send({ type: "result", text });
    pc.endMic();
  },

  /** The turn ends without words. */
  hearNothing(event: Partial<Extract<VoiceEvent, { type: "noSpeech" }>> = {}) {
    if (!pc.mic) throw new Error("the microphone is closed");
    if (event.heard) pc.mic.send({ type: "speech" });
    pc.mic.send({ type: "processing" });
    pc.mic.send({ type: "noSpeech", heard: false, switching: false, microphone: "Mikrofon (fifine Microphone)", ...event });
    pc.endMic();
  },

  failMic(event: VoiceEvent) {
    if (!pc.mic) throw new Error("the microphone is closed");
    pc.mic.send(event);
    pc.endMic();
  },

  endMic() {
    const { mic } = pc;
    pc.mic = null;
    mic?.end();
  },

  /** The AI answers and is done. */
  reply(text: string) {
    if (!pc.run) throw new Error("nothing was asked");
    pc.run.send({ type: "text", text });
    pc.run.send({ type: "status", state: "completed", detail: null });
    pc.run.send({ type: "done" });
    pc.endRun();
  },

  fail(error: string) {
    if (!pc.run) throw new Error("nothing was asked");
    pc.run.send({ type: "status", state: "error", detail: null });
    pc.run.send({ type: "failed", error });
    pc.endRun();
  },

  endRun() {
    const { run } = pc;
    pc.run = null;
    run?.end();
  },

  /** speech/setup.rs reports how far the download is. */
  loading(work: SpeechSetup["work"], patch: Partial<SpeechSetup> = {}) {
    pc.setup = { ...pc.setup, ...patch, work };
    void pc.emit("speech://setup", pc.setup);
  },

  called: (command: string) => pc.calls.filter((call) => call.command === command),

  // -- The commands ----------------------------------------------------------------------

  invoke: async (command: string, args: Record<string, unknown> = {}): Promise<unknown> => {
    pc.calls.push({ command, args });
    const answer = pc.answers.get(command);
    if (answer) return answer(args);
    switch (command) {
      case "island_ready":
        return { prefs: { ...DEFAULT_ISLAND_PREFS, modules: { ...DEFAULT_ISLAND_PREFS.modules, music: false } }, calls: [], covered: false };
      case "island_listen":
        return pc.wake({ source: "click" }, true);
      case "island_send":
        return pc.wake({ source: "typed", listen: false, chime: false, request: String(args.text) }, true);
      case "assistant_panel_ready":
        return { open: false, origin: "topLeft", wake: null, snapshot: null };
      case "assistant_collapse":
        return pc.collapse();
      case "assistant_panel_hidden":
        return pc.hide(args.generation as number);
      case "assistant_status":
        return { panelPinned: false };
      case "assistant_agent_status":
        return pc.agent;
      case "finder_status":
        return { folders: [], content: false, progress: { running: false, scanned: 0, indexed: 0, current: null, lastFinished: null, error: null } };
      case "tts_status":
      case "tts_install":
        return { state: "failed", message: "offline" };
      case "voice_listen":
        return voiceListen(args);
      case "voice_stop":
        if (pc.mic && args.discard && (args.turn === undefined || args.turn === pc.mic.turn)) pc.endMic();
        return null;
      case "assistant_send":
        return assistantSend(args);
      case "assistant_cancel": {
        const { run } = pc;
        if (!run) return null;
        setTimeout(() => {
          if (pc.run !== run) return;
          run.send({ type: "status", state: "completed", detail: "Stopped" });
          run.send({ type: "done" });
          pc.endRun();
        }, pc.letsGoAfter);
        return null;
      }
      case "speech_prepare":
        return (pc.setup = { ...pc.setup, work: { state: "loading", percent: 0 } });
      case "speech_prepare_cancel":
        return (pc.setup = { ...pc.setup, work: { state: "idle" } });
      // What the panel's other cards ask for: not on this PC.
      case "scan_status":
      case "media_state":
        throw new Error(`no ${command} here`);
      default:
        return null;
    }
  },
};

function voiceListen(args: Record<string, unknown>): Promise<void> {
  const channel = args.onEvent as FakeChannel;
  if (pc.mic) pc.faults.push("two microphones at once");
  if (speech.speaking) pc.faults.push("the microphone opened while NOVA was speaking");
  return new Promise((resolve) => {
    let over = false;
    const mic: Mic = {
      turn: args.turn as number,
      quiet: args.quiet === true,
      send: (event) => channel.onmessage(event),
      end: () => {
        over = true;
        resolve();
      },
    };
    pc.mic = mic;
    const fails = pc.micFails;
    if (fails) {
      setTimeout(() => {
        if (over) return;
        mic.send(fails);
        pc.endMic();
      }, 20);
    } else if (pc.micOpensAfter !== null) {
      setTimeout(() => {
        if (!over) mic.send({ type: "listening", language: "offline" });
      }, pc.micOpensAfter);
    }
  });
}

function assistantSend(args: Record<string, unknown>): Promise<void> {
  const channel = args.onEvent as FakeChannel;
  if (pc.run) {
    pc.faults.push("two requests at once");
    return Promise.reject(new Error("NOVA is still working on your last request."));
  }
  return new Promise((resolve) => {
    pc.run = { text: String(args.text), voice: args.voice === true, send: (event) => channel.onmessage(event), end: resolve };
    pc.run.send({ type: "status", state: "thinking", detail: null });
  });
}

export class FakeUtterance {
  voice: unknown = null;
  lang = "";
  rate = 1;
  volume = 1;
  onstart: (() => void) | null = null;
  onend: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onboundary: (() => void) | null = null;
  constructor(public text: string) {}
}

/** Windows' voices: every sentence takes 60 ms a character, or never ends (`stuck`). */
export const speech = {
  queue: [] as FakeUtterance[],
  said: [] as string[],
  stuck: false,
  timer: null as ReturnType<typeof setTimeout> | null,
  getVoices: () => [{ name: "Microsoft Katja", lang: "de-DE", localService: true, default: true }],
  get speaking(): boolean {
    return speech.queue.length > 0;
  },
  get pending(): boolean {
    return speech.queue.length > 1;
  },
  speak(utterance: FakeUtterance) {
    if (pc.mic) pc.faults.push(`NOVA said "${utterance.text}" into the open microphone`);
    speech.queue.push(utterance);
    if (speech.queue.length === 1) speech.next();
  },
  next() {
    const now = speech.queue[0];
    if (!now) return;
    speech.timer = setTimeout(() => {
      now.onstart?.();
      speech.said.push(now.text);
      if (speech.stuck) return;
      speech.timer = setTimeout(() => {
        speech.queue.shift();
        now.onend?.();
        speech.next();
      }, now.text.length * 60);
    }, 20);
  },
  cancel() {
    if (speech.timer) clearTimeout(speech.timer);
    speech.timer = null;
    const dropped = speech.queue;
    speech.queue = [];
    for (const utterance of dropped) utterance.onerror?.();
  },
};

export class FakeChannel {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  onmessage: (event: any) => void = () => {};
}

/** Web Audio without sound: the chime's tones and a voice that never gets to deliver anything. */
export class FakeAudio {
  currentTime = 0;
  destination = {};
  private node = () => {
    const param = { value: 0, setValueAtTime: () => {}, linearRampToValueAtTime: () => {}, exponentialRampToValueAtTime: () => {} };
    return { gain: param, frequency: param, type: "", fftSize: 512, connect: (next: unknown) => next, disconnect: () => {}, start: () => {}, stop: () => {}, getByteTimeDomainData: () => {} };
  };
  createOscillator = this.node;
  createGain = this.node;
  createAnalyser = this.node;
  resume = async () => {};
  close = async () => {};
}
