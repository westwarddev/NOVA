// NOVA in the island (2.0): which view shows what NOVA is doing, how big it is and how
// long it stays. Pure functions and two small hooks, so the island's window, Island
// Studio and the dev preview (island.html?demo) all decide the same way.

import { useEffect, useRef, useState } from "react";
import type { AssistantState } from "@/features/nova-assistant/types";
import { IDLE_ASSISTANT, type IslandAssistant, type IslandLinkSpot, type IslandSpeech } from "./assistant";
import { MAX_PILL } from "./priority";

export type NovaView = "listening" | "thinking" | "reply" | "confirm" | "problem" | "loading" | "typing" | "done";

/** Every NOVA view has the same width: switching views only changes the height, which reads calmer. */
export const NOVA_WIDTH = 440;
/** Reply text: this wide (the pill minus its padding). */
const TEXT_WIDTH = NOVA_WIDTH - 40;
const LINE_HEIGHT = 20;
/** The reply's view without its text: the padding, the line above and the gap below that. */
const REPLY_EDGE = 74;
/** Without a canvas to measure with (tests), this many characters make a line. */
const CHARS_PER_LINE = 54;

const WORKING: readonly AssistantState[] = ["activating", "processing", "thinking", "searching", "analyzingScreen", "executing"];
/** NOVA is at it: thinking, or taking a step. */
export const isWorking = (nova: IslandAssistant): boolean => WORKING.includes(nova.state);

/** The view for what NOVA is doing right now. */
export function novaView(nova: IslandAssistant, typing: boolean): NovaView {
  if (nova.confirm) return "confirm";
  if (typing) return "typing";
  if (nova.loading) return "loading";
  if (nova.problem || nova.state === "error") return "problem";
  const replied = Boolean(nova.reply.trim() || nova.result);
  // The microphone stayed open after the reply: that stays in view until words come.
  if (nova.state === "listening") return replied && !nova.heard.trim() ? "reply" : "listening";
  if (nova.state === "activating") return "listening";
  // Text that has started coming in is shown as it comes, even while NOVA still works.
  if (replied) return "reply";
  if (WORKING.includes(nova.state)) return "thinking";
  return shownText(nova) || nova.state === "speaking" ? "reply" : "done";
}

/** What the reply view says: the reply, or a line NOVA said by itself ("Dein Timer ist um"). */
export function shownText(nova: IslandAssistant): string {
  return nova.reply.trim() || (nova.result ? "" : (nova.line?.trim() ?? ""));
}

/** NOVA has something on screen. An open conversation without it leaves the island to everything else. */
export function showsSomething(nova: IslandAssistant): boolean {
  return nova.state !== "idle" || nova.streaming || Boolean(nova.loading) || nova.speech !== null || nova.confirm !== null || nova.problem !== null || nova.result !== null || shownText(nova) !== "";
}

/** The type a text is set in, for measuring it. */
export interface TextStyle {
  size: number;
  lineHeight: number;
  weight: number;
}
export const REPLY_STYLE: TextStyle = { size: 14, lineHeight: LINE_HEIGHT, weight: 450 };
const DETAIL_STYLE: TextStyle = { size: 12.5, lineHeight: 17.5, weight: 400 };
/** A confirmation's title (island.css): up to TITLE_LINES lines. */
const TITLE_STYLE: TextStyle = { size: 15.5, lineHeight: 20, weight: 650 };
const TITLE_LINES = 2;
/** The lines a question's detail takes below its title; longer ones get a box of their own. */
const DETAIL_LINES = 2;
/** The type in that box, and all of it that is no text: the gap above and its padding. */
const WHOLE_STYLE: TextStyle = { size: 12.5, lineHeight: 18.75, weight: 400 };
const WHOLE_EDGE = 12 + 20;
/** The picture in a confirmation with the gap above it: all the island can grow (island.css). */
const PICTURE_HEIGHT = 12 + 150;
/** The confirmation's text column: the pill less its padding, the orb and the gap beside it. */
const DETAIL_WIDTH = NOVA_WIDTH - 38 - 40 - 15;
const WHOLE_WIDTH = NOVA_WIDTH - 38 - 24;
const PROBLEM_STYLE: TextStyle = { size: 13.5, lineHeight: 19, weight: 450 };
/** The same beside a problem, less the two round tools on the right. */
const PROBLEM_WIDTH = DETAIL_WIDTH - 15 - 66;
export const PROBLEM_LINES = 4;

/** The lines a problem's sentence takes. */
export function problemLines(problem: string | null): number {
  return Math.min(PROBLEM_LINES, Math.max(1, lineCount(problem ?? PROBLEM_WITHOUT_WORDS, PROBLEM_WIDTH, PROBLEM_STYLE)));
}

/** Only if the engine can't say what it was. */
export const PROBLEM_WITHOUT_WORDS = "Etwas ist schiefgelaufen. Versuch es gleich noch einmal.";

let measurer: HTMLDivElement | null | undefined;

/** A hidden box set like the island's text, so the island knows its height before it shows it. */
function measureBox(): HTMLDivElement | null {
  if (measurer !== undefined && (measurer === null || measurer.isConnected)) return measurer;
  if (typeof document === "undefined" || !document.body) return null;
  const box = document.createElement("div");
  box.setAttribute("aria-hidden", "true");
  Object.assign(box.style, {
    position: "absolute",
    left: "-10000px",
    top: "0",
    visibility: "hidden",
    pointerEvents: "none",
    whiteSpace: "normal",
    overflowWrap: "break-word",
    fontFamily: '"Inter Variable", "Segoe UI Variable Text", system-ui, sans-serif',
    fontFeatureSettings: '"cv11", "ss01"',
  });
  document.body.appendChild(box);
  measurer = box;
  return box;
}

/** How many lines `text` takes at this width and type (an estimate where nothing can measure). `keep`: its own line breaks count. */
export function lineCount(text: string, width = TEXT_WIDTH, style: TextStyle = REPLY_STYLE, keep = false): number {
  // Only what the page folds too: no-break and wide spaces take room, and text hides behind them.
  const clean = text.replace(keep ? /[ \t\r\f]+/g : /[ \t\r\n\f]+/g, " ").trim();
  if (!clean) return 0;
  const box = measureBox();
  if (box) {
    box.style.whiteSpace = keep ? "pre-line" : "normal";
    box.style.width = `${width}px`;
    box.style.fontSize = `${style.size}px`;
    box.style.lineHeight = `${style.lineHeight}px`;
    box.style.fontWeight = String(style.weight);
    box.textContent = clean;
    const height = box.getBoundingClientRect().height;
    if (height > 0) return Math.max(1, Math.round(height / style.lineHeight));
  }
  const perLine = ((CHARS_PER_LINE * width) / TEXT_WIDTH) * (style.size / 14);
  return clean.split("\n").reduce((lines, line) => lines + Math.max(1, Math.ceil(line.length / perLine)), 0);
}

/** Room the thing below the reply takes. */
function resultHeight(nova: IslandAssistant): number {
  const result = nova.result;
  if (!result) return 0;
  if (result.kind === "files" || result.kind === "videos") return 12 + result.items.length * 30;
  return 52;
}

/** The reply's text box: as tall as the text, up to the room the island has; a longer one scrolls. */
export function replyBox(nova: IslandAssistant): { height: number; scrolls: boolean } {
  const whole = Math.max(1, lineCount(shownText(nova), TEXT_WIDTH, REPLY_STYLE, true)) * LINE_HEIGHT;
  const room = MAX_PILL.height - REPLY_EDGE - resultHeight(nova);
  return { height: Math.min(room, whole), scrolls: whole > room };
}

/** The pill's size for a NOVA view (logical px, before the size setting). */
export function novaSize(view: NovaView, nova: IslandAssistant): { width: number; height: number } {
  const size = (() => {
    switch (view) {
      case "listening":
      case "thinking":
      case "loading":
        return 112;
      case "problem":
        // Padding, the line above, the sentence, and a row of buttons if something can be done.
        return Math.max(112, 32 + 19 + problemLines(nova.problem) * 19 + (nova.fixes?.length ? 14 + 34 : 0));
      case "typing":
        return 96;
      case "done":
        return 86;
      case "confirm": {
        const { confirm } = nova;
        if (!confirm) return 120;
        const base = 120 + (Math.min(TITLE_LINES, titleLines(confirm)) - 1) * TITLE_STYLE.lineHeight + (confirm.risk === "high" ? 22 : 0);
        const whole = wholeText(confirm);
        if (whole !== null) {
          const lines = whole.split("\n").reduce((sum, line) => sum + Math.max(1, lineCount(line, WHOLE_WIDTH, WHOLE_STYLE)), 0);
          return base + Math.min(PICTURE_HEIGHT, Math.ceil(WHOLE_EDGE + lines * WHOLE_STYLE.lineHeight));
        }
        const detail = confirm.detail ? Math.min(DETAIL_LINES, lineCount(confirm.detail, DETAIL_WIDTH, DETAIL_STYLE)) : 0;
        return base + detail * 18 + (confirm.picture ? PICTURE_HEIGHT : 0);
      }
      case "reply":
        return REPLY_EDGE + replyBox(nova).height + resultHeight(nova);
    }
  })();
  return { width: Math.min(MAX_PILL.width, NOVA_WIDTH), height: Math.min(MAX_PILL.height, size) };
}

type Question = NonNullable<IslandAssistant["confirm"]>;
const titleLines = (confirm: Question) => Math.max(1, lineCount(confirm.title, DETAIL_WIDTH, TITLE_STYLE));

/**
 * SECURITY: nobody says yes to words they can't see. What doesn't fit beside the orb (a mail to
 * send, a long command) comes whole in a box to scroll through; null if everything fits.
 */
export function wholeText(confirm: Question): string | null {
  if (confirm.picture) return null;
  const detail = confirm.detail?.trim() ?? "";
  const cutTitle = titleLines(confirm) > TITLE_LINES;
  if (!cutTitle && !detail.includes("\n") && lineCount(detail, DETAIL_WIDTH, DETAIL_STYLE) <= DETAIL_LINES) return null;
  return [cutTitle ? confirm.title : "", detail].filter(Boolean).join("\n\n");
}

/** Reading takes this long, up to a minute: the same as the engine gives an open conversation (islandLink.ts). */
const READ_MS_PER_CHAR = 45;
const LONGEST_READ_MS = 60_000;

/**
 * How long a finished reply stays readable after the conversation ends (ms). What NOVA Live hands
 * on opens no conversation, so this is all the time there is to read a long answer.
 */
export function lingerMs(nova: IslandAssistant): number {
  if (!showsSomething(nova)) return 0;
  if (nova.problem) return 8000;
  const text = shownText(nova);
  const read = Math.min(LONGEST_READ_MS, text.length * READ_MS_PER_CHAR);
  if (nova.result) return Math.max(12_000, read);
  if (!text) return 1600;
  return Math.max(Math.min(12_000, 4500 + text.length * 40), read);
}

/** The one line the closed pill says while NOVA leads. */
export function compactText(nova: IslandAssistant): { label: string; detail: string | null } {
  if (nova.confirm) return { label: "Wartet auf dein OK", detail: nova.confirm.title };
  if (nova.loading) return { label: "Lädt mein Gehör", detail: `${nova.loading.percent} %` };
  if (nova.problem) return { label: problemTitle(nova), detail: nova.problem };
  switch (nova.state) {
    case "listening":
      return { label: "Hört zu …", detail: nova.heard.trim() || null };
    case "activating":
      return { label: nova.line?.trim() || "Ja?", detail: null };
    case "processing":
      return { label: "Versteht …", detail: nova.heard.trim() || null };
    case "speaking":
      return { label: "Spricht", detail: nova.reply.trim() || null };
    case "error":
      return { label: "Etwas ist schiefgelaufen", detail: nova.problem };
    case "completed":
    case "idle":
      return { label: shownText(nova) || "Erledigt", detail: null };
    default:
      return { label: nova.task ? `${nova.task} …` : "Denkt nach …", detail: null };
  }
}

/** Above a problem: a step that is still missing isn't a failure. */
export function problemTitle(nova: IslandAssistant): string {
  return nova.fixes?.some((fix) => fix.command.kind === "loadHearing") ? "Ein Schritt fehlt noch" : "Das hat nicht geklappt";
}

export interface Word {
  text: string;
  /** Where the word starts, as a share of the whole text (0–1): when it gets said. */
  at: number;
  /** What comes before it: a new line, a space, or nothing (a link ends in the middle of a word). */
  gap: "line" | "space" | null;
  /** The address it belongs to. */
  link: IslandLinkSpot | null;
}

/** The text as words, each knowing when it is reached and where it leads. */
export function wordsOf(text: string, links: readonly IslandLinkSpot[] = []): Word[] {
  const words: Word[] = [];
  let end = 0;
  for (const found of text.matchAll(/\S+/g)) {
    const before = text.slice(end, found.index);
    end = found.index + found[0].length;
    let gap: Word["gap"] = words.length === 0 ? null : before.includes("\n") ? "line" : "space";
    // Cut where an address begins or ends, so "(Quelle)." links the word and not its brackets.
    const cuts = links.flatMap((link) => [link.start, link.end]).filter((cut) => cut > found.index && cut < end);
    let from = found.index;
    for (const to of [...new Set(cuts)].sort((a, b) => a - b).concat(end)) {
      words.push({ text: text.slice(from, to), at: from / text.length, gap, link: links.find((link) => from >= link.start && from < link.end) ?? null });
      from = to;
      gap = null;
    }
  }
  return words;
}

/** What has been said of a reply by `now`: a share (null while the end isn't known yet) and the seconds left. */
export function speechProgress(speech: IslandSpeech | null, now: number): { share: number | null; secondsLeft: number | null } | null {
  if (!speech) return null;
  if (speech.endsAt === null || speech.endsAt <= speech.startedAt) return { share: null, secondsLeft: null };
  const share = Math.min(1, Math.max(0, (now - speech.startedAt) / (speech.endsAt - speech.startedAt)));
  return { share, secondsLeft: Math.max(0, Math.ceil((speech.endsAt - now) / 1000)) };
}

/** The tail of what was heard, so the newest words are always in view. */
export function heardTail(text: string, most = 110): string {
  const clean = text.replace(/\s+/g, " ").trim();
  if (clean.length <= most) return clean;
  const cut = clean.slice(clean.length - most);
  const space = cut.indexOf(" ");
  return `… ${space > 0 ? cut.slice(space + 1) : cut}`;
}

/** Open-Meteo's weather code in words, for the result chip. */
export function weatherWords(code: number): string {
  if (code === 0) return "Klar";
  if (code <= 2) return "Leicht bewölkt";
  if (code === 3) return "Bedeckt";
  if (code === 45 || code === 48) return "Nebel";
  if (code >= 51 && code <= 57) return "Niesel";
  if (code >= 61 && code <= 67) return "Regen";
  if (code >= 71 && code <= 77) return "Schnee";
  if (code >= 80 && code <= 82) return "Schauer";
  if (code >= 85 && code <= 86) return "Schneeschauer";
  if (code >= 95) return "Gewitter";
  return "Wetter";
}

/** Bytes the German way: "12,3 GB". */
export function bytesDe(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const text = unit === 0 ? String(Math.round(value)) : value.toFixed(1).replace(".0", "");
  return `${text.replace(".", ",")} ${units[unit]}`;
}

export interface NovaPresence {
  /** NOVA leads the island: a conversation runs, a step waits for an OK, the user types, or the last reply is still being read. */
  focus: boolean;
  /** Grows each time NOVA wakes up: keys the light that spreads from the pill. */
  wake: number;
}

/** Even a reply that has been on screen long enough doesn't vanish the moment a conversation ends (ms). */
const SHORTEST_LINGER = 1500;
/** The pointer left a reply that was only still there because of it (ms). */
const AFTER_HELD = 2500;

/**
 * When NOVA takes the island and when it gives it back. While a conversation runs
 * (`active`) and shows something, a confirmation waits or the user types, NOVA leads; once
 * the conversation is over, what it said stays readable for a while (lingerMs, counted from
 * when it was all there), then the island is free. `dismissed`: the user closed NOVA, so
 * nothing lingers until it is called again. `held`: the pointer or the keyboard is on what
 * NOVA said, so it doesn't go away underneath.
 */
export function useNovaPresence(nova: IslandAssistant, typing: boolean, dismissed = false, held = false): NovaPresence {
  const [lingerUntil, setLingerUntil] = useState(0);
  const [wake, setWake] = useState(0);
  const [, setTick] = useState(0);
  const previous = useRef<IslandAssistant>(IDLE_ASSISTANT);
  const readable = useRef({ text: "", since: 0 });

  useEffect(() => {
    const was = previous.current;
    previous.current = nova;
    const text = `${nova.problem ?? ""}${shownText(nova)}`;
    if (text !== readable.current.text || nova.streaming) readable.current = { text, since: Date.now() };
    const hearing = (of: IslandAssistant) => of.state === "listening" || of.state === "activating";
    // Listening on after a reply is no new wake: what was closed by hand stays closed.
    const goesOn = nova.state === "listening" && shownText(nova) !== "" && was.active;
    const woke = (!was.active && nova.active) || (!hearing(was) && hearing(nova) && !nova.confirm && !goesOn);
    if (woke) {
      setWake((count) => count + 1);
      setLingerUntil(0);
    }
    if (was.active && !nova.active) {
      const whole = lingerMs(nova);
      setLingerUntil(Date.now() + (whole === 0 ? 0 : Math.max(SHORTEST_LINGER, whole - (Date.now() - readable.current.since))));
    }
  }, [nova]);

  // Wake up once the linger is over, so the island lets go by itself.
  useEffect(() => {
    const left = lingerUntil - Date.now();
    if (left <= 0) return;
    const timer = setTimeout(() => setTick((n) => n + 1), left + 20);
    return () => clearTimeout(timer);
  }, [lingerUntil]);

  const shows = nova.active && showsSomething(nova);
  const there = useRef(false);
  const focus = nova.confirm !== null || typing || (!dismissed && (shows || Date.now() < lingerUntil || (held && there.current)));
  useEffect(() => {
    there.current = focus;
  }, [focus]);
  useEffect(() => {
    if (!held) return;
    return () => {
      if (there.current) setLingerUntil((until) => Math.max(until, Date.now() + AFTER_HELD));
    };
  }, [held]);
  return { focus, wake };
}

/**
 * Runs while NOVA speaks: writes how much is said into `--spoken` on `target` and the
 * seconds left into `label`, once a frame, without a React render. Stops by itself.
 */
export function useSpeechClock(speech: IslandSpeech | null, target: { current: HTMLElement | null }, label: { current: HTMLElement | null }) {
  const latest = useRef(speech);
  latest.current = speech;
  const speaking = speech !== null;
  useEffect(() => {
    const element = target.current;
    if (!speaking) {
      element?.style.setProperty("--spoken", "1");
      element?.removeAttribute("data-unknown-end");
      if (label.current) label.current.textContent = "";
      return;
    }
    let frame = 0;
    let shown = "";
    const step = () => {
      const progress = speechProgress(latest.current, Date.now());
      if (element) {
        if (progress?.share === null || !progress) {
          element.style.setProperty("--spoken", "0");
          element.setAttribute("data-unknown-end", "");
        } else {
          element.style.setProperty("--spoken", progress.share.toFixed(4));
          element.removeAttribute("data-unknown-end");
        }
      }
      const text = progress?.secondsLeft ? `noch ${progress.secondsLeft} s` : "";
      if (label.current && text !== shown) {
        label.current.textContent = text;
        shown = text;
      }
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [speaking, target, label]);
}
