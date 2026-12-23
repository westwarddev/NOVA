import { emitTo, listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import { IDLE_ASSISTANT, ISLAND_ASSISTANT_EVENTS, type IslandAssistant, type IslandCommand, type IslandConfirm, islandResultOf, type IslandResult, type IslandSpeech, safeLink } from "@/features/island/assistant";
import { showsSomething } from "@/features/island/nova";
import { callNative } from "@/lib/native";
import { cancelPower, cancelTimer, collapseAssistant, editAskedPicture, openNova, openPath, openWebPage } from "../api";
import { type Item, type ToolItem, useConversation } from "../conversation";
import { cancelHearing, leaveHearing, loadHearing, useHearing } from "../hearing";
import { aiProblem, loadHearingFix, type Problem, voiceProblem } from "../problems";
import { speechClock } from "../speech/clock";
import { endTalk } from "../talk";
import type { AssistantState } from "../types";
import { clearVoiceError, openVoiceSettings, useVoice, type VoiceSettingsPage } from "../voice";
import { onPicture, smallPicture, wholePicture } from "./pictures";
import { readable } from "./readable";

const ISLAND_LABEL = "island";

/** The island asks for the whole state again (it was reloaded and knows nothing). */
export const ISLAND_HELLO = "island://hello";

/** At most this often while text streams in (ms); the last change always goes out. */
const SEND_EVERY_MS = 60;
/** A conversation with nothing going on ends after this long when something in it can still be pressed … */
export const QUIET_END_MS = 20_000;
/** … after this long when there is only a reply (or a problem) to read, longer for a long one … */
const READ_END_MS = 12_000;
const READ_MS_PER_CHAR = 45;
const LONGEST_READ_MS = 60_000;
/** … and at once when there is nothing on screen any more. */
const EMPTY_END_MS = 300;
/** After listening for more in vain: soon, a little later when something can be pressed. */
const OVER_MS = 1_200;
const OVER_RESULT_MS = 9_000;
/** The user took the pointer off the reply: it has been read. */
const AFTER_HELD_MS = 4_000;

export interface LinkInput {
  items: Item[];
  state: AssistantState;
  detail: string | null;
  busy: boolean;
  voice: {
    mode: "idle" | "listening" | "processing" | "speaking";
    transcript: string;
    error: string | null;
    line: string | null;
    ready?: boolean;
    waking?: boolean;
    followUp?: boolean;
    spoke?: boolean;
    errorSettings?: VoiceSettingsPage | null;
    offlineBytes?: number | null;
  };
  /** The last item that belongs to an earlier talk. */
  aside?: string | null;
  /** NOVA's offline hearing being loaded for the user. */
  hearing?: { percent: number | null; wanted: boolean; failed: string | null; bytes: number };
  speech: IslandSpeech | null;
  /** A conversation is under way (the engine page is "open"). */
  open: boolean;
}

/** What the island shows of the voice; its level goes its own way. */
const SHOWN_OF_VOICE = ["mode", "ready", "waking", "followUp", "spoke", "over", "transcript", "error", "errorSettings", "offlineBytes", "line"] as const;

/** Everything the island shows about NOVA, from the engine's own state. */
export function islandAssistantOf(input: LinkInput): IslandAssistant {
  const { voice } = input;
  // What was said in an earlier talk has stepped aside.
  const items = input.aside ? input.items.slice(input.items.findIndex((item) => item.id === input.aside) + 1) : input.items;
  let lastUser = -1;
  for (let index = items.length - 1; index >= 0; index--) {
    if (items[index]!.kind === "user") {
      lastUser = index;
      break;
    }
  }
  const user = lastUser >= 0 ? items[lastUser] : undefined;
  const answer = items.slice(lastUser + 1).findLast((item) => item.kind === "assistant");
  const listening = voice.mode === "listening" || voice.mode === "processing";
  // The microphone stayed open after the reply: that stays too, until the user says something.
  const stillOpen = listening && voice.followUp === true && !voice.spoke;
  // The reply to the latest request; while a new one is spoken, the old reply steps aside.
  const current = answer && answer.kind === "assistant" && (!listening || stillOpen) && !voice.waking ? answer : null;
  const tools: ToolItem[] = current ? current.segments.flatMap((segment) => (segment.type === "tool" ? [segment.tool] : [])) : [];
  const waiting = tools.findLast((tool) => tool.state === "confirm");
  const running = tools.findLast((tool) => tool.state === "running" || tool.state === "confirm");
  let result: IslandResult | null = null;
  for (let index = tools.length - 1; index >= 0 && result === null; index--) {
    const { card } = tools[index]!;
    result = islandResultOf(card);
    if (result?.kind === "screenshot" && card?.kind === "screenshot") result = { ...result, picture: smallPicture(card.dataUrl) };
  }
  const confirm: IslandConfirm | null = waiting ? { id: waiting.id, title: waiting.title, detail: waiting.detail, risk: waiting.risk, picture: waiting.picture } : null;
  const streaming = current?.streaming ?? false;
  // What came before and after a step are two thoughts, not one sentence.
  const said = current ? current.segments.map((segment) => (segment.type === "text" ? segment.text : "\n\n")).join("").trim() : "";
  // NOVA Live hears everything in the room: to what wasn't meant for NOVA the AI says just "…"
  // (LIVE_NOTE in agent/mod.rs), and that is nothing to show, and nothing that was done either.
  const unmeant = /^[\s.…]+$/.test(said);
  const written = unmeant ? "" : said;
  const { text: reply, links } = readable(written, streaming);
  const lastStep = current ? current.segments.findLastIndex((segment) => segment.type === "tool") : -1;
  const after = current && lastStep >= 0 ? current.segments.slice(lastStep + 1).map((segment) => (segment.type === "text" ? segment.text : "")).join("") : null;
  const talk = talkState(input, stillOpen, reply !== "");
  // Having looked at the screen to find that out is nothing that was done, nor a picture to show.
  const nothing = unmeant && !streaming && tools.every((tool) => tool.name === "look_at_screen");
  // Not a word about the last step: "Erledigt" would be a lie if it failed, or if the user said no to it.
  const last = said === "" && !streaming && talk === "completed" ? tools.at(-1)?.state : undefined;
  const state = last === "failed" ? "error" : (nothing || last === "declined") && talk === "completed" ? "idle" : talk;
  const loading = input.hearing?.wanted && input.hearing.percent !== null ? { percent: input.hearing.percent } : null;
  const problem = loading || listening || voice.waking ? null : problemOf(input, current?.error ?? (last === "failed" ? "" : input.state === "error" ? input.detail : null));

  return {
    state,
    active: input.open || input.busy || voice.mode !== "idle" || voice.waking === true || confirm !== null || loading !== null,
    heard: listening ? voice.transcript : !voice.waking && user && user.kind === "user" ? user.text : "",
    reply,
    links,
    source: !streaming && written !== reply ? written : null,
    ...(after === null ? {} : { closing: readable(after, streaming).text }),
    streaming,
    speech: input.speech,
    // The only word about a thought is that the AI is overloaded and NOVA waits: up to half a minute.
    task: running?.title ?? (input.busy && input.state === "thinking" ? input.detail : null),
    confirm,
    result: nothing ? null : result,
    problem: problem?.message ?? null,
    fixes: problem?.fixes ?? [],
    loading,
    line: voice.line,
  };
}

/** One word for all of it: what the voice does comes before what the conversation does. */
function talkState({ state, busy, voice }: LinkInput, stillOpen: boolean, replying: boolean): AssistantState {
  if (voice.waking) return "activating";
  switch (voice.mode) {
    case "idle":
      return state;
    case "listening":
      // Not open yet (a moment, longer while a model loads): "listening" would be a lie, and words would get lost.
      if (voice.ready === false) return stillOpen && replying ? "idle" : "activating";
      return "listening";
    case "processing":
      // Nothing was said after the reply: no sign of work for that.
      return stillOpen && replying ? "listening" : "processing";
    case "speaking":
      // "Einen Moment": said while NOVA works; the work is what there is to show.
      return busy && !replying ? state : "speaking";
    default:
      return voice.mode;
  }
}

/** What went wrong: with listening, with the download, or with the AI. */
function problemOf({ voice, hearing }: LinkInput, failed: string | null): Problem | null {
  const unheard = voiceProblem({ error: voice.error, errorSettings: voice.errorSettings ?? null, offlineBytes: voice.offlineBytes ?? null });
  if (unheard) return unheard;
  if (hearing?.failed) return { message: hearing.failed, fixes: hearing.bytes > 0 ? [loadHearingFix(hearing.bytes)] : [] };
  return failed === null ? null : aiProblem(failed);
}

/** Nothing is going on: no turn, no voice, no question waiting, nothing being read aloud or loaded. */
export function isQuiet(assistant: IslandAssistant): boolean {
  return !assistant.streaming && !assistant.loading && assistant.speech === null && assistant.confirm === null && (["idle", "completed", "error"] as AssistantState[]).includes(assistant.state);
}

/** How long a quiet conversation stays on screen: as long as there is something to read or to press. */
export function quietEndMs(assistant: IslandAssistant, over = false): number {
  // The microphone was open all the while the reply could be read: nobody has more to say.
  if (over) return assistant.result ? OVER_RESULT_MS : OVER_MS;
  const read = Math.min(LONGEST_READ_MS, Math.max(READ_END_MS, assistant.reply.length * READ_MS_PER_CHAR));
  if (assistant.result || (assistant.fixes?.length ?? 0) > 0) return Math.max(QUIET_END_MS, read);
  if (assistant.reply || assistant.problem) return read;
  // "Erledigt" or a short line goes by itself; then there is nothing left.
  return assistant.state === "completed" || assistant.line ? READ_END_MS : EMPTY_END_MS;
}

/** The conversation is over: everything stops, and the island is free. */
async function leave(): Promise<void> {
  leaveHearing();
  clearVoiceError();
  await endTalk();
  await collapseAssistant();
}

/** What the island's buttons do. */
export async function runIslandCommand(command: IslandCommand): Promise<void> {
  const conversation = useConversation.getState();
  switch (command.kind) {
    case "stop":
      await endTalk();
      return;
    case "confirm":
      await conversation.confirm(command.id, command.approved);
      return;
    case "editPicture":
      // Whether it opened there or is gone already: this question is answered with no.
      await editAskedPicture().catch(() => {});
      await conversation.confirm(command.id, false);
      return;
    case "cancelTimer":
      await cancelTimer(command.id);
      return;
    case "cancelPower":
      await cancelPower();
      return;
    case "open":
      await openPath(command.path);
      return;
    case "openLink": {
      // SECURITY: nothing but a web address, whoever asks; Rust looks at it once more.
      const url = safeLink(command.url);
      if (url) await openWebPage(url);
      return;
    }
    case "picture": {
      const whole = wholePicture();
      if (whole) await emitTo(ISLAND_LABEL, ISLAND_ASSISTANT_EVENTS.picture, whole);
      return;
    }
    case "hold":
      // Nothing to do but wait: `useIslandLink` counts the time.
      return;
    case "newChat":
      clearVoiceError();
      await endTalk();
      await conversation.reset();
      return;
    case "loadHearing":
      clearVoiceError();
      await loadHearing();
      return;
    case "cancelHearing":
      await cancelHearing();
      return;
    case "settings":
      openVoiceSettings(command.page);
      return;
    case "openNova":
      await openNova(command.section);
      await leave();
      return;
    case "dismiss":
      await leave();
      return;
  }
}

/**
 * Keeps the island told about NOVA (on every change, text streaming at most ~16 times a
 * second), runs the island's commands, and ends a conversation that has gone quiet, so the
 * island returns to its own things and this page may rest later.
 */
export function useIslandLink(open: boolean): void {
  const openRef = useRef(open);
  openRef.current = open;
  const pokeRef = useRef<() => void>(() => {});

  useEffect(() => {
    let last = "";
    let lastSentAt = 0;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let quietTimer: ReturnType<typeof setTimeout> | null = null;
    let quietFor = 0;
    // The pointer or the keyboard is on the reply: the conversation doesn't end under it.
    let held = false;
    let justRead = false;
    let needs = "";

    const current = (): IslandAssistant => {
      const { items, state, detail, busy, aside } = useConversation.getState();
      return islandAssistantOf({ items, state, detail, busy, aside, voice: useVoice.getState(), hearing: useHearing.getState(), speech: speechClock.read(), open: openRef.current });
    };
    const keepOpen = () => {
      if (quietTimer) clearTimeout(quietTimer);
      quietTimer = null;
    };
    const send = () => {
      if (timer) clearTimeout(timer);
      timer = null;
      const next = current();
      // A conversation with nothing going on ends by itself after a while.
      const json = JSON.stringify(next);
      if (openRef.current && !held && isQuiet(next)) {
        const whole = quietEndMs(next, useVoice.getState().over);
        const ms = justRead ? Math.min(whole, AFTER_HELD_MS) : whole;
        // Something else to read or to press: the time starts over.
        if (json !== last || ms !== quietFor) keepOpen();
        quietFor = ms;
        quietTimer ??= setTimeout(() => {
          quietTimer = null;
          if (openRef.current && !held && isQuiet(current())) void collapseAssistant().catch(() => {});
        }, ms);
      } else keepOpen();
      if (!isQuiet(next)) justRead = false;
      // The island is NOVA's face: Rust brings it up for this, also while it is switched off, and
      // for a question over a game too.
      const now = { shows: next.active && showsSomething(next), asks: next.confirm !== null };
      if (JSON.stringify(now) !== needs) {
        needs = JSON.stringify(now);
        void callNative<void>("island_nova", now).catch(() => {});
      }
      if (json === last) return;
      last = json;
      lastSentAt = Date.now();
      void emitTo(ISLAND_LABEL, ISLAND_ASSISTANT_EVENTS.state, next).catch(() => {});
    };
    const poke = () => {
      if (timer) return;
      timer = setTimeout(send, Math.max(0, SEND_EVERY_MS - (Date.now() - lastSentAt)));
    };
    pokeRef.current = poke;

    const stops = [
      // That a request began goes out at once. A refusal (the month's limit is reached) or an answer
      // without the AI is there before the timer, and the island leaves standing only what came of
      // something it knew was going on.
      useConversation.subscribe((now, before) => (now.busy && !before.busy ? send() : poke())),
      // The level changes many times a second and goes its own way (assistant://activity).
      useVoice.subscribe((now, before) => {
        if (SHOWN_OF_VOICE.some((key) => now[key] !== before[key])) poke();
      }),
      useHearing.subscribe(poke),
      speechClock.subscribe(poke),
      onPicture(poke),
    ];
    const hello = listen(ISLAND_HELLO, () => {
      last = "";
      held = false;
      poke();
    });
    const commands = listen<IslandCommand>(ISLAND_ASSISTANT_EVENTS.command, ({ payload }) => {
      if (payload.kind === "hold") {
        justRead = held && !payload.on;
        held = payload.on;
        keepOpen();
        poke();
        return;
      }
      void runIslandCommand(payload).catch((error: unknown) => console.error("NOVA island command:", error));
    });
    poke();
    return () => {
      for (const stop of stops) stop();
      void hello.then((unlisten) => unlisten());
      void commands.then((unlisten) => unlisten());
      if (timer) clearTimeout(timer);
      keepOpen();
      // Gone: the island shows NOVA at rest.
      void emitTo(ISLAND_LABEL, ISLAND_ASSISTANT_EVENTS.state, IDLE_ASSISTANT).catch(() => {});
      void callNative<void>("island_nova", { shows: false, asks: false }).catch(() => {});
    };
  }, []);

  // Opening or ending a conversation changes what the island shows.
  useEffect(() => pokeRef.current(), [open]);
}
