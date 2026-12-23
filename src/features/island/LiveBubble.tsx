// NOVA Live in the island: for as long as the microphone is open, the island is a bubble, a
// small glass flower that hangs free of the edge and grows with the voice. It stays that,
// whatever NOVA does. Under it, only while there is something to say: the words as they come,
// what NOVA is at, what it did or answers, and the way out. What needs more room than a line
// (a long answer, a question, a problem) is one of NOVA's own views, on a card of the same
// glass. Like the rest of the island it only shows: what is pressed goes through IslandActions.

import { Check } from "lucide-react";
import { type CSSProperties, type MouseEvent, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { levelStep } from "@/features/nova-live/live";
import { BUBBLE, BUBBLE_GAP, drop, flower, pane } from "./bubble";
import type { IslandAssistant } from "./assistant";
import type { IslandLive } from "./data";
import { useIslandActions } from "./modules";
import { heardTail, isWorking, lineCount, type NovaView, novaView, showsSomething, shownText, type TextStyle } from "./nova";
import { NovaOpen } from "./NovaViews";
import { LIVE_CARD_GAP, LIVE_LABEL_WIDTH, liveLabelHeight, type LiveLabelKind } from "./priority";
import type { IslandAnchor } from "./types";

/** How long "Pinterest geöffnet" stays (ms). */
export const DID_SHOWN_MS = 2600;
/** A whole sentence takes longer to read (ms). */
export const SENTENCE_SHOWN_MS = 5200;
/** Why something didn't work: longer still, it may take two lines (ms). */
export const PROBLEM_SHOWN_MS = 8000;
/** How long the last words stay once nothing more comes of them (ms). */
export const WORDS_SHOWN_MS = 2200;
/** NOVA AI has begun with what Live handed on by then; it lets go of its last task first (ms). */
export const HANDED_MS = 6500;
/** How long Live says "Ich höre zu" when it begins (ms): the bubble's label shows once where the stop is. */
export const READY_SHOWN_MS = 4000;
/** The label's type (island.css, .live-words), to know whether an answer fits into its one line. */
const LABEL_STYLE: TextStyle = { size: 13.5, lineHeight: 18, weight: 600 };
/** The label without its text: the padding and the stop. */
const LABEL_EDGE = 54;
/** A problem or an answer of Live's own takes this many lines at most. */
const MOST_LINES = 3;
/** One petal further (ms), while NOVA works. */
const TURN_MS = 2800;

export interface LiveLabel {
  kind: LiveLabelKind;
  text: string;
  /** The words are complete; false while they are still being spoken. */
  final: boolean;
  /** NOVA is at a task, whatever the label says right now: its button stops that, not Live. */
  busy: boolean;
  /** How many lines the text takes; only a sentence gets more than one. */
  lines: number;
}

/** Whether `at` lies less than `ms` back; turns false by itself. */
function useRecent(at: number | null, ms: number): boolean {
  const [, setTick] = useState(0);
  useEffect(() => {
    if (at === null) return;
    const left = at + ms - Date.now();
    if (left <= 0) return;
    const timer = setTimeout(() => setTick((n) => n + 1), left + 20);
    return () => clearTimeout(timer);
  }, [at, ms]);
  return at !== null && Date.now() - at < ms;
}

/** NOVA as Live shows it: a look at the screen is a step on the way there, not an answer to press. */
export function novaInLive(nova: IslandAssistant): IslandAssistant {
  return nova.result?.kind === "screenshot" ? { ...nova, result: null } : nova;
}

/** NOVA's answer, if it fits into the label's one line; null if it needs a card. */
function shortReply(nova: IslandAssistant): string | null {
  if (nova.result || (nova.links?.length ?? 0) > 0) return null;
  const text = (nova.closing ?? shownText(nova)).trim();
  return !text.includes("\n") && lineCount(text, LIVE_LABEL_WIDTH.say - LABEL_EDGE, LABEL_STYLE) <= 1 ? text : null;
}

/** When what NOVA shows last changed, and when it last took something on (ms). */
interface NovaMoment {
  key: string;
  phase: "rest" | "work" | "over";
  at: number;
  begunAt: number;
}

/** Follows what NOVA shows, to tell whether that or something Live did itself is the newer. */
export function useNovaMoment(nova: IslandAssistant): NovaMoment {
  const [seen, setSeen] = useState<NovaMoment>({ key: "", phase: "rest", at: 0, begunAt: 0 });
  const begun = isWorking(nova) ? "work" : nova.state === "completed" || nova.state === "error" ? "over" : null;
  // Coming to rest after a task, or stopped in it, is nothing new: "Lauter" said meanwhile stays the newer.
  const phase = begun ?? seen.phase;
  const key = JSON.stringify([phase, nova.heard, nova.reply, nova.line, nova.problem, nova.result?.kind, nova.confirm?.id, Boolean(nova.loading)]);
  if (key === seen.key) return seen;
  const now = Date.now();
  const next: NovaMoment = { key, phase, at: now, begunAt: begun ? now : seen.begunAt };
  setSeen(next);
  return next;
}

/**
 * Whether what NOVA said is over because Live did something after it ("Lauter", a new request on
 * its way to the AI): the old answer doesn't come back over what was just done. A task that runs
 * and a question stay, and so does an answer that is being read with the pointer on it.
 */
export function usePassed(live: IslandLive | null, nova: IslandAssistant, moment: NovaMoment, hovered: boolean): boolean {
  const deed = Math.max(live?.didAt ?? 0, live?.handedAt ?? 0);
  const [last, setLast] = useState({ key: "", deed: 0, kept: false });
  if (deed <= moment.at || isWorking(nova) || nova.confirm !== null || nova.loading) return false;
  if (last.key === moment.key && last.deed === deed) return !last.kept;
  const kept = hovered && (last.key !== moment.key || last.kept);
  setLast({ key: moment.key, deed, kept });
  return !kept;
}

/** NOVA's view that stands on a card under the bubble; null while a line says it all. */
export function liveCard(live: IslandLive, nova: IslandAssistant, typing: boolean): NovaView | null {
  const view = novaView(nova, typing);
  if (view === "confirm" || view === "typing") return view;
  // The user speaks: their words come first.
  if (live.phase === "hearing" && live.heard.trim()) return null;
  if (view === "problem" || view === "loading") return view;
  // Between two steps NOVA has only thought aloud.
  if (view !== "reply" || (isWorking(nova) && nova.task !== null)) return null;
  return shortReply(nova) === null ? "reply" : null;
}

/** How many lines a sentence takes in the label. */
const linesOf = (kind: LiveLabelKind, text: string) => Math.min(MOST_LINES, Math.max(1, lineCount(text, LIVE_LABEL_WIDTH[kind] - LABEL_EDGE, LABEL_STYLE)));

/**
 * What stands under the bubble right now; null in the quiet, when it is the bubble alone. `nova`:
 * only while it has something to show. `begunAt`: when NOVA last took something on (`useNovaMoment`).
 */
export function useLiveLabel(live: IslandLive | null, hovered: boolean, nova: IslandAssistant | null = null, begunAt = 0): LiveLabel | null {
  const heard = live ? heardTail(live.heard, 90) : "";
  const [words, setWords] = useState({ heard, at: Date.now() });
  if (words.heard !== heard) setWords({ heard, at: Date.now() });
  const fresh = useRecent(heard ? words.at : null, WORDS_SHOWN_MS);
  // "Was soll ich öffnen?", "Es ist 14:05 Uhr.": NOVA says something, it is no tick on a list.
  // Also with one behind it that was done ("Word ist noch offen. · Paint geöffnet").
  const sentence = /[.?!]( · |$)/.test(live?.did ?? "");
  const told = useRecent(live?.problem || live?.did ? live.didAt : null, live?.problem ? PROBLEM_SHOWN_MS : sentence ? SENTENCE_SHOWN_MS : DID_SHOWN_MS);
  // Not once something came of what was said since: after "Angehalten" nothing begins any more.
  const handedAt = live?.handedAt ?? 0;
  const handed = useRecent(live?.handedAt ?? null, HANDED_MS) && begunAt < handedAt && (live?.didAt ?? 0) <= handedAt;
  const ready = useRecent(live?.since ?? null, READY_SHOWN_MS);
  if (!live) return null;
  const works = nova !== null && isWorking(nova);
  const busy = live.phase === "thinking" || works;
  const say = (kind: LiveLabelKind, text: string, final = true): LiveLabel => ({ kind, text, final, busy, lines: kind === "warn" || kind === "say" ? linesOf(kind, text) : 1 });
  if (live.phase === "starting") return say("ready", "Startet …");
  // The user speaks: their words come first, also before what didn't work a moment ago.
  if (heard && (live.phase === "hearing" || live.phase === "doing")) return say("words", heard, live.final);
  // Said while NOVA works on something else ("Lauter", "Danach: …"): seen for its moment, then the task again.
  if (told && live.phase !== "thinking") {
    if (live.problem) return say("warn", live.problem);
    if (live.did) return say(sentence ? "say" : "did", live.did);
  }
  if (busy) return say("work", nova?.task ?? "Denkt nach");
  // On its way to NOVA AI, which hasn't begun yet.
  if (handed && !nova) return { ...say("work", "Denkt nach"), busy: true };
  // Under the pointer NOVA keeps the island a little longer, also with nothing on it any more.
  if (nova && showsSomething(nova)) {
    const reply = shortReply(nova);
    return reply ? say("say", reply) : say("did", "Erledigt");
  }
  if (heard && fresh) return say("words", heard, live.final);
  // As long as it lasts: whoever talks to somebody else meanwhile wants to know.
  if (live.dictating) return say("ready", "Ich schreibe mit");
  return hovered || ready ? say("ready", "Ich höre zu") : null;
}

export interface LiveBubbleProps {
  live: IslandLive;
  label: LiveLabel | null;
  /** NOVA's view under the bubble instead of the label, how big it is, and what it shows. */
  card: { view: NovaView; size: { width: number; height: number } } | null;
  nova: IslandAssistant;
  onTyping: (typing: boolean) => void;
  /** The island as it was when Live began: the bubble grows out of it. */
  from: { width: number; height: number };
  /** What the island will be once Live is over: the bubble turns into it. */
  to: { width: number; height: number };
  anchor: IslandAnchor;
  edge: boolean;
  /** Live has ended: it is turning back into the island. */
  over: boolean;
}

export function LiveBubble({ live, label, card, nova, onTyping, from, to, anchor, edge, over }: LiveBubbleProps) {
  const actions = useIslandActions();
  const id = useId().replace(/[^\w-]/g, "");
  // The shapes belong to the moment it began: a label coming and going doesn't play it again.
  const top = edge ? -BUBBLE_GAP : 0;
  const island = (size: { width: number; height: number }) =>
    `path("${pane(anchor === "left" ? 0 : anchor === "right" ? BUBBLE - size.width : (BUBBLE - size.width) / 2, top, size.width, size.height, edge ? 0 : 22, 22)}")`;
  const [began] = useState(() => ({ "--live-from": island(from), "--live-drop": `path("${drop(top)}")` }));
  const shape = useMemo(flower, []);
  const working = live.phase === "thinking" || label?.busy === true;
  const petals = useRef<SVGSVGElement>(null);
  const turning = useRef<Animation>(undefined);
  // While NOVA works the petals turn, twelve small steps a second: enough to see, and next to
  // nothing for the graphics card. One petal further looks the same, so it ends on a whole one.
  useEffect(() => {
    const calm = document.documentElement.dataset.motion === "reduced" || (document.documentElement.dataset.motion !== "full" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches);
    if (!working || calm) return;
    const turn = petals.current?.animate?.([{ rotate: "0deg" }, { rotate: `${360 / 7}deg` }], { duration: TURN_MS, iterations: Infinity, easing: "steps(34)" });
    turning.current = turn;
    return () => turn?.effect?.updateTiming({ iterations: Math.floor(Number(turn.currentTime ?? 0) / TURN_MS) + 1 });
  }, [working]);
  // The island it turns back into stands straight.
  useEffect(() => {
    if (over) turning.current?.cancel();
  }, [over]);

  return (
    <div className="live" data-phase={live.phase} data-working={working || undefined} data-problem={label?.kind === "warn" || undefined} data-side={anchor} style={{ paddingTop: edge ? BUBBLE_GAP : 0, "--live-foot": `${BUBBLE + (edge ? BUBBLE_GAP : 0) - 4}px` } as CSSProperties}>
      <span className="live-bubble" style={{ ...began, "--live-to": island(to), width: BUBBLE, height: BUBBLE, ...(live.level === undefined ? {} : { "--live": levelStep(live.level).toFixed(3) }) } as CSSProperties} aria-hidden>
        <i className="live-glow" />
        <svg ref={petals} className="live-petals" viewBox={`0 0 ${BUBBLE} ${BUBBLE}`}>
          <defs>
            <radialGradient id={`${id}-glass`} gradientUnits="userSpaceOnUse" cx={BUBBLE / 2} cy={BUBBLE / 2} r={BUBBLE / 2}>
              <stop offset="0" stopColor="#35b6f7" stopOpacity="0.96" />
              <stop offset="0.46" stopColor="#5cc3fb" stopOpacity="0.94" />
              <stop offset="0.74" stopColor="#a9dfff" stopOpacity="0.92" />
              <stop offset="1" stopColor="#f3fbff" stopOpacity="0.96" />
            </radialGradient>
          </defs>
          <path className="live-shape live-edge" d={shape} />
          <path className="live-shape live-glass" d={shape} fill={`url(#${id}-glass)`} />
          <path className="live-shape live-halo" d={shape} />
          <path className="live-shape live-ink" d={shape} />
        </svg>
        <i className="live-tint" />
        <svg className="live-mark" viewBox="0 0 28 28">
          <defs>
            <linearGradient id={`${id}-mark`} gradientUnits="userSpaceOnUse" x1="8" y1="4" x2="17" y2="25">
              <stop offset="0" stopColor="#0a1734" />
              <stop offset="0.55" stopColor="#0c3a56" />
              <stop offset="1" stopColor="#11807f" />
            </linearGradient>
          </defs>
          <path d="M7 7.4 20.6 12.2 15.4 16.2 11.6 21.8Z" fill={`url(#${id}-mark)`} stroke={`url(#${id}-mark)`} strokeWidth="9" strokeLinejoin="round" />
        </svg>
      </span>
      {card ? (
        <>
          <Stop className="live-stop live-stop--aside" onStop={() => actions.liveStop?.()} />
          <div className="live-card" key={card.view} data-view={card.view} style={{ ...card.size, marginTop: LIVE_CARD_GAP }}>
            <NovaOpen nova={nova} view={card.view} onTyping={onTyping} live />
          </div>
        </>
      ) : (
        <Label label={label} onStop={() => (label?.busy ? actions.command({ kind: "stop" }) : actions.liveStop?.())} />
      )}
    </div>
  );
}

/** The pill under the bubble. It stays there unseen in the quiet, so the keyboard still finds the stop. */
function Label({ label, onStop }: { label: LiveLabel | null; onStop: () => void }) {
  // What it said last, for the moment it takes to go.
  const [last, setLast] = useState<LiveLabel>(label ?? { kind: "ready", text: "Ich höre zu", final: true, busy: false, lines: 1 });
  if (label && (label.kind !== last.kind || label.text !== last.text || label.final !== last.final)) setLast(label);
  const shown = label ?? last;
  const words = useRef<HTMLSpanElement>(null);
  const [width, setWidth] = useState<number>();
  // As wide as its text, up to a limit. From there on the newest words stay in view and the
  // oldest go out on the left (island.css aligns them to the right).
  useLayoutEffect(() => {
    const box = words.current;
    if (!box) return;
    const text = (box.firstElementChild as HTMLElement | null)?.offsetWidth ?? 0;
    const needed = Math.ceil(text) + (shown.kind === "did" ? 68 : LABEL_EDGE);
    setWidth(shown.lines > 1 ? LIVE_LABEL_WIDTH[shown.kind] : text ? Math.min(LIVE_LABEL_WIDTH[shown.kind], needed) : undefined);
    box.toggleAttribute("data-cut", shown.kind === "words" && needed > LIVE_LABEL_WIDTH.words);
  }, [shown.kind, shown.text, shown.lines]);
  return (
    <div className="live-label" data-kind={shown.kind} data-shown={label !== null || undefined} data-lines={shown.lines > 1 || undefined} style={{ width, height: shown.lines > 1 ? liveLabelHeight(shown.lines) : undefined }}>
      {shown.kind === "did" && <Check className="live-done" size={14} strokeWidth={2.8} aria-hidden />}
      <span ref={words} className="live-words" data-final={shown.final} role={label && shown.kind !== "words" ? "status" : undefined}>
        <span className="live-text" key={shown.kind === "work" ? shown.text : shown.kind}>
          {shown.text}
        </span>
      </span>
      {/* While NOVA is at something, it stops that; Live goes on. */}
      <Stop className="live-stop" name={label?.busy ? "Aufgabe stoppen" : undefined} onStop={onStop} />
    </div>
  );
}

function Stop({ className, name = "NOVA Live beenden", onStop }: { className: string; name?: string; onStop: () => void }) {
  const stop = (event: MouseEvent) => {
    event.stopPropagation();
    onStop();
  };
  return (
    <button type="button" className={className} aria-label={name} title={name} onClick={stop}>
      <i aria-hidden />
    </button>
  );
}
