import { startLive, useLive } from "@/features/nova-live/live";
import { prewarmAssistant } from "./api";
import { conversationSettled, useConversation } from "./conversation";
import { awaitHearing } from "./hearing";
import { speechSetup } from "./speech/api";
import { beginTurn, discardTurn, mark } from "./speech/timings";
import type { AgentStatus, WakeCall } from "./types";
import { clearVoiceError, isLiveCommand, isStopCommand, listen, speak, speaksGerman, speechActive, speechAudible, stopListening, stopSpeaking, useVoice, voiceLine } from "./voice";
import { playChime } from "./wake";

/**
 * Talking with NOVA as one line of steps: called → (chime, greeting) → listening → thinking →
 * speaking → listening again → over. Everything that begins or ends a talk takes a new number,
 * and whatever was begun under an older one lets go at its next step. So two wakes can't open
 * two microphones, a greeting can't talk into one, and nothing comes back after "Stopp".
 */
let current = 0;

/** A greeting whose audio never ends must not keep the microphone closed. */
const GREETING_LIMIT_MS = 8_000;
/** A routine waits this long for a quiet moment; after that its time has passed. */
const ROUTINE_WAIT_MS = 30 * 60_000;

export interface TalkOptions {
  agent: AgentStatus | null;
  /** Nobody sees the island (a game is in front): what went wrong is said. */
  unseen?: boolean;
  /** The conversation goes on: NOVA has said hello already. */
  greeted?: boolean;
}

const languageOf = (options: TalkOptions) => options.agent?.prefs.language ?? "auto";

/** The microphone is open, or about to be. */
export function isHearing(): boolean {
  const { mode, waking } = useVoice.getState();
  return waking || mode === "listening" || mode === "processing";
}

/** Something is going on that "end it" can mean: listening, thinking or speaking. */
export function isTalking(): boolean {
  return isHearing() || useConversation.getState().busy || speechActive();
}

const askedToConfirm = () =>
  useConversation.getState().items.some((item) => item.kind === "assistant" && item.streaming && item.segments.some((segment) => segment.type === "tool" && segment.tool.state === "confirm"));

/** A new talk: the one before lets go of the microphone, and what it left on screen steps aside. */
function begin(): number {
  const { mode } = useVoice.getState();
  if (mode === "listening" || mode === "processing") stopListening(true);
  clearVoiceError();
  useVoice.setState({ waking: false, line: null, over: false });
  useConversation.getState().stepAside();
  return ++current;
}

/** NOVA falls silent and stops what it is working on. */
async function quietDown(): Promise<void> {
  stopSpeaking();
  const conversation = useConversation.getState();
  if (conversation.busy) await conversation.cancel();
}

/** The user is done, whatever NOVA is doing: microphone closed, silent, the running reply stopped. */
export async function endTalk(): Promise<void> {
  current++;
  discardTurn();
  stopListening(true);
  useVoice.setState({ waking: false, line: null });
  await quietDown();
}

/** Shows and speaks a short line; resolves when it has been said. */
export function say(text: string, options: TalkOptions, label?: string): Promise<void> {
  useVoice.setState({ line: text });
  return speak(text, options.agent?.prefs ?? { voice: "", speechRate: 1, speechVolume: 1 }, label, speaksGerman(languageOf(options)));
}

/** NOVA speaks up by itself (a timer ran out): said and shown, unless it is busy with the user. */
export async function announce(text: string, options: TalkOptions, label: string): Promise<void> {
  if (isTalking()) return;
  const mine = begin();
  await say(text, options, label);
  // Long enough to read it, too.
  await new Promise((resolve) => setTimeout(resolve, 2500));
  if (mine === current && useVoice.getState().line === text) useVoice.setState({ line: null });
}

/** "Nova, Stopp": whatever runs stops, a new chat begins and the microphone stays closed. */
async function endConversation(options: TalkOptions): Promise<void> {
  discardTurn();
  const mine = begin();
  await quietDown();
  await useConversation.getState().reset().catch((error: unknown) => console.warn("NOVA reset:", error));
  if (mine === current) await say(voiceLine("bye", languageOf(options)), options, "bye");
}

/**
 * "Hey NOVA, live": NOVA Live takes over without a word. The talk ends quietly (no greeting, no
 * reply, the microphone closed for Live); only a start that fails is shown and said.
 */
async function goLive(options: TalkOptions): Promise<void> {
  discardTurn();
  const mine = begin();
  await quietDown();
  if (mine !== current) return;
  try {
    await startLive();
  } catch (error) {
    if (mine !== current) return;
    const problem = error instanceof Error ? error.message : String(error);
    // On a new PC what is missing is the offline hearing: the button that gets it comes along.
    const missing = await speechSetup().then((setup) => setup.hearingBytes, () => 0);
    if (mine !== current) return;
    useVoice.setState({ error: problem, offlineBytes: missing || null });
    await say(problem, options, "problem");
  }
}

/** Hands a request to NOVA AI once the reply before it has let go. */
async function ask(mine: number, text: string, how: { voice?: boolean; ack?: string; unasked?: boolean } = {}): Promise<void> {
  if (useConversation.getState().busy) await useConversation.getState().cancel();
  await conversationSettled();
  if (mine !== current) return;
  if (useConversation.getState().busy) {
    useVoice.setState({ error: "Einen Moment, ich bin noch beim letzten Auftrag. Versuch es gleich noch mal." });
    return;
  }
  await useConversation.getState().send(text, how);
}

/** Opens the microphone and passes on what was said. `followUp`: by itself, after a reply. */
async function hear(mine: number, options: TalkOptions, followUp = false): Promise<void> {
  const german = speaksGerman(languageOf(options));
  for (let attempt = 0; attempt < 2; attempt++) {
    if (mine !== current) return;
    beginTurn("voice");
    // Warm the AI provider while the user speaks (skipped when that has just happened).
    void Promise.resolve(prewarmAssistant()).catch(() => {});
    const text = await listen(german, undefined, followUp);
    if (mine !== current) return;
    if (text) {
      if (isStopCommand(text)) return endConversation(options);
      if (isLiveCommand(text)) return goLive(options);
      useVoice.setState({ line: null });
      // The reply is read aloud as it arrives; "one moment" plays only if it takes a while.
      return ask(mine, text, { voice: true, ack: voiceLine("ack", languageOf(options)) });
    }
    discardTurn();
    // Windows understood nothing and NOVA's own hearing takes over: the same again, once.
    if (!useVoice.getState().again || attempt > 0) break;
  }
  if (followUp) {
    // Somebody spoke, but not to NOVA: the reply had made room for it and doesn't come back.
    if (useVoice.getState().spoke) useConversation.getState().stepAside();
    useVoice.setState({ over: true });
  }
  const { error, again, offlineBytes } = useVoice.getState();
  useVoice.setState({ line: null, again: false });
  if (offlineBytes && awaitHearing()) {
    clearVoiceError();
    if (options.unseen) await say("Ich lade mein Gehör noch. Gleich höre ich dich.", options, "problem");
    return;
  }
  if (again && !error) useVoice.setState({ error: german ? "Das habe ich nicht verstanden. Versuch es noch mal." : "I didn't catch that. Try again." });
  const problem = useVoice.getState().error;
  if (problem && options.unseen) await say(problem, options, "problem");
}

/** After a spoken reply: in case there is more to say. Says nothing: the conversation is over. */
export async function keepListening(options: TalkOptions): Promise<void> {
  // NOVA Live has the microphone already; a second one would end it.
  if (isTalking() || useLive.getState().view.on) return;
  clearVoiceError();
  useVoice.setState({ line: null });
  await hear(++current, options, true);
}

/** The user talks over a spoken reply: NOVA falls silent at once and listens to that instead. */
export async function cutIn(options: TalkOptions): Promise<void> {
  if (useVoice.getState().mode !== "speaking") return;
  // "Stopp" in NOVA Live, which has the microphone and goes on listening.
  if (useLive.getState().view.on) return quietDown();
  const mine = begin();
  useVoice.setState({ waking: true });
  await quietDown();
  await hear(mine, options);
}

/** A routine's time has come. Nobody asked just now, so it waits until nobody is talking. */
async function routine(request: string, chime: boolean): Promise<void> {
  const latest = Date.now() + ROUTINE_WAIT_MS;
  while (isTalking() && Date.now() < latest) await new Promise((resolve) => setTimeout(resolve, 500));
  if (isTalking()) return;
  const mine = begin();
  if (chime) await playChime();
  if (mine === current) await ask(mine, request, { voice: true, unasked: true });
}

/**
 * NOVA was called: by its name, a double clap, a click, the shortcut, a typed request or a
 * routine. `line` is shown instead of a greeting (and not said).
 */
export async function wakeUp(call: WakeCall, options: TalkOptions, line: string | null = null): Promise<void> {
  const request = call.request?.trim() || null;
  if (call.toggle && isTalking()) {
    await endTalk();
    return;
  }
  if (request && call.source === "schedule") return routine(request, call.chime);
  // "Hey NOVA, stopp" also ends a reply that is still running.
  if (request && isStopCommand(request)) return endConversation(options);
  // "Hey NOVA, live" in one breath: straight into NOVA Live. Typed, "live" is a question like any other.
  if (request && call.source !== "typed" && isLiveCommand(request)) return goLive(options);
  // "Hey NOVA, wie spät ist es?" or typed into the island: the request is already there.
  if (request) {
    const mine = begin();
    beginTurn("wake");
    await quietDown();
    if (call.chime) await playChime();
    if (mine !== current) return;
    // Typed: sent as typed, read aloud only if spoken replies are on.
    return ask(mine, request, call.source === "typed" ? {} : { voice: true, ack: voiceLine("ack", languageOf(options)) });
  }
  if (isHearing()) {
    // Already at it. If the microphone had only stayed open after a reply, it is the user's now.
    if (useVoice.getState().followUp) {
      useConversation.getState().stepAside();
      useVoice.setState({ followUp: false, spoke: true });
    }
    return;
  }
  // A step waits for a yes or no: that comes first, and the island shows it.
  if (askedToConfirm()) return;
  // Two bangs in the room are no reason to stop what NOVA is working on.
  if (call.source === "clap" && useConversation.getState().busy && !speechAudible()) return;

  const interrupted = isTalking();
  const mine = begin();
  useVoice.setState({ waking: true, line });
  try {
    beginTurn("wake");
    mark("wake");
    await quietDown();
    // Nothing can listen yet: no sign that it does, the turn says right away what is missing.
    const hears = call.hears !== false;
    if (call.chime && hears) await playChime();
    mark("chimeEnd");
    if (mine !== current) return;
    // Greeted when called from across the room, and once; whoever clicks is about to speak.
    if (hears && !options.greeted && !interrupted && (call.source === "phrase" || call.source === "clap")) {
      // Said before the microphone opens, so NOVA doesn't hear itself.
      const greeted = say(voiceLine("greet", languageOf(options)), options, "greet");
      let timer: ReturnType<typeof setTimeout> | undefined;
      const late = new Promise<"late">((resolve) => (timer = setTimeout(() => resolve("late"), GREETING_LIMIT_MS)));
      if ((await Promise.race([greeted, late])) === "late" && mine === current) stopSpeaking();
      clearTimeout(timer);
    }
    if (mine !== current || !call.listen) return;
    await hear(mine, options);
  } finally {
    if (mine === current) useVoice.setState({ waking: false });
  }
}
