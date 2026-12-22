// NOVA Live: the microphone stays open and NOVA acts on what it hears at once, without a word
// back. Rust runs all of it (the hearing, the fast commands, handing the rest to NOVA AI); the
// windows only show its state and start or stop it. The three commands and the event below
// are the contract with Rust.

import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { create } from "zustand";
import { callNative, isDesktop } from "@/lib/native";

export type LivePhase = "off" | "starting" | "listening" | "hearing" | "doing" | "thinking";

/** Mirrors Rust's `LiveState`: the answer of every command, and sent to every window on each change. */
export interface LiveState {
  on: boolean;
  /** hearing: words are coming in; doing: a fast command runs; thinking: handed to NOVA AI. */
  phase: LivePhase;
  /** The words of the current or the last phrase. */
  heard: string;
  /** `heard` is complete; false while it is still being spoken. */
  final: boolean;
  /** What NOVA just did, e.g. "Pinterest geöffnet". */
  did: string | null;
  /** What keeps Live from working, e.g. "Das Mikrofon ist nicht mehr da." */
  problem: string | null;
  /** Everything said is being written into the field with the cursor. */
  dictating: boolean;
  /** The microphone's level, 0–1, about ten times a second while on. */
  level: number;
  /** When Live was started (ms since the epoch). */
  since: number | null;
}

/** Everything but the level: what changes a few times a phrase, not ten times a second. */
export type LiveView = Omit<LiveState, "level">;

export const LIVE_EVENT = "nova-live://state";

const OFF_VIEW: LiveView = { on: false, phase: "off", heard: "", final: true, did: null, problem: null, dictating: false, since: null };
export const LIVE_OFF: LiveState = { ...OFF_VIEW, level: 0 };

const PHASES: readonly LivePhase[] = ["off", "starting", "listening", "hearing", "doing", "thinking"];

/** A state from Rust, safe to draw: what is missing or odd falls back to calm values. */
export function cleanLive(raw: unknown): LiveState {
  const value = (typeof raw === "object" && raw !== null ? raw : {}) as Partial<Record<keyof LiveState, unknown>>;
  const on = value.on === true;
  const phase = PHASES.includes(value.phase as LivePhase) ? (value.phase as LivePhase) : "listening";
  const text = (field: unknown) => (typeof field === "string" && field.trim() ? field.trim() : null);
  const level = Number(value.level);
  const since = Number(value.since);
  return {
    on,
    // On is never "off", and off is never anything else.
    phase: !on ? "off" : phase === "off" ? "listening" : phase,
    heard: typeof value.heard === "string" ? value.heard.replace(/\s+/g, " ").trim() : "",
    final: value.final !== false,
    did: text(value.did),
    // Also once Live has stopped: why it stopped is still worth saying.
    problem: text(value.problem),
    dictating: on && value.dictating === true,
    level: on && Number.isFinite(level) ? Math.min(1, Math.max(0, level)) : 0,
    since: value.since != null && Number.isFinite(since) ? since : null,
  };
}

/** What came of the last phrase: why it didn't work, or what NOVA did. */
const outcome = (view: LiveView) => view.problem ?? view.did;

/**
 * Something new came of a phrase: another `did` (or `problem`), or the same again after a new
 * command ran ("Runter", "Runter"). Rust repeats it in every state until the next phrase, so
 * only this tells them apart.
 */
export function freshDid(before: LiveView, after: LiveView): boolean {
  if (!after.on || !outcome(after)) return false;
  if (outcome(after) !== outcome(before)) return true;
  return (before.phase === "doing" || before.phase === "thinking") && after.phase !== before.phase;
}

function sameView(a: LiveView, b: LiveView): boolean {
  return a.on === b.on && a.phase === b.phase && a.heard === b.heard && a.final === b.final && a.did === b.did && a.problem === b.problem && a.dictating === b.dictating && a.since === b.since;
}

interface LiveStore {
  /** NOVA Live as Rust last said, without the level: a new level alone re-renders nothing. */
  view: LiveView;
  level: number;
  /** When `did` or `problem` last came new (ms): the island shows it for a moment from then. */
  didAt: number | null;
  /** When Live last handed a phrase to NOVA AI (ms): Rust listens on at once, the AI takes a moment to begin. */
  handedAt: number | null;
  apply: (next: LiveState, at?: number) => void;
}

/** Grows with every state taken in, so an answer to an older question can tell it came late. */
let taken = 0;

export const useLive = create<LiveStore>()((set) => ({
  view: OFF_VIEW,
  level: 0,
  didAt: null,
  handedAt: null,
  apply: (next, at = Date.now()) => {
    taken++;
    set((now) => {
      const { level, ...view } = next;
      if (sameView(now.view, view)) return { level };
      const handed = view.phase === "thinking" && now.view.phase !== "thinking";
      return { view, level, didAt: !view.on ? null : freshDid(now.view, view) ? at : now.didAt, handedAt: !view.on ? null : handed ? at : now.handedAt };
    });
  },
}));

async function command(name: "nova_live_start" | "nova_live_stop" | "nova_live_status"): Promise<LiveState> {
  const next = cleanLive(await callNative<unknown>(name));
  useLive.getState().apply(next);
  return next;
}

/** Starts NOVA Live; rejects with Rust's reason in German (the offline hearing is missing, say). */
export const startLive = () => command("nova_live_start");
export const stopLive = () => command("nova_live_stop");
export const liveStatus = () => command("nova_live_status");

let watching: { count: number; stop: () => void } | null = null;

/**
 * Keeps `useLive` current in this window: Rust's event, and the state once at the start for
 * a window that opened while Live was already on. One subscription however many ask.
 */
export function watchLive(): () => void {
  if (watching) {
    watching.count++;
  } else if (isDesktop()) {
    let alive = true;
    const unlisten = listen<unknown>(LIVE_EVENT, ({ payload }) => useLive.getState().apply(cleanLive(payload))).catch(() => null);
    // What came in meanwhile (an event, a start) is newer than the answer to this question.
    const before = taken;
    callNative<unknown>("nova_live_status").then(
      (raw) => {
        if (alive && taken === before) useLive.getState().apply(cleanLive(raw));
      },
      () => {},
    );
    watching = {
      count: 1,
      stop: () => {
        alive = false;
        void unlisten.then((stop) => stop?.());
      },
    };
  } else {
    // In a plain browser there is nothing to hear from, and nothing to let go of.
    watching = { count: 1, stop: () => {} };
  }
  return () => {
    if (!watching) return;
    watching.count--;
    if (watching.count > 0) return;
    watching.stop();
    watching = null;
  };
}

/** NOVA Live as this window knows it (without the level), kept current while mounted. */
export function useLiveState(): LiveView {
  useEffect(() => watchLive(), []);
  return useLive((s) => s.view);
}

/**
 * The level in tenths. The dot changes in steps the eye sees and not at all in the quiet, so
 * the island draws nothing while nobody speaks: with a game in the background every frame
 * waits for the graphics card (measured 2026-12-17: Fortnite took 83 % of it).
 */
export function levelStep(level: number): number {
  return Math.round(Math.min(1, Math.max(0, level)) * 10) / 10;
}

/** Writes the microphone's level into `--live` on `target` while `on`, without a React render. */
export function useLiveLevel(target: { current: HTMLElement | null }, on: boolean): void {
  useEffect(() => {
    if (!on) {
      target.current?.style.removeProperty("--live");
      return;
    }
    let shown = -1;
    const write = (level: number) => {
      const step = levelStep(level);
      if (step === shown) return;
      shown = step;
      target.current?.style.setProperty("--live", step.toFixed(3));
    };
    write(useLive.getState().level);
    return useLive.subscribe((state, before) => {
      if (state.level !== before.level) write(state.level);
    });
  }, [target, on]);
}
