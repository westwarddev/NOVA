import {
  Anchor,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Bird,
  Brain,
  Cat,
  Check,
  Cherry,
  Clover,
  Cloud,
  Crown,
  Delete,
  Earth,
  Feather,
  Fish,
  Flame,
  Gem,
  Ghost,
  Grid3x3,
  Heart,
  Leaf,
  LoaderPinwheel,
  type LucideIcon,
  Moon,
  Pause,
  Pencil,
  Play,
  Plus,
  Rocket,
  RotateCcw,
  Shapes,
  Shuffle,
  Snowflake,
  Star,
  Sun,
  Trophy,
  Volume2,
  VolumeX,
  Worm,
  X,
  Zap,
} from "lucide-react";
import { type CSSProperties, type PointerEvent as ReactPointerEvent, useCallback, useEffect, useLayoutEffect, useMemo, useReducer, useRef, useState } from "react";
import { CrystalIcon, NovaGlyph } from "@/components/icons";
import { prefersReducedMotion } from "@/design/themeDom";
import { Btn, CardHead, Chips, Ring, TileBox } from "../kit";
import { alertWidget, formatSpan, todayKey, useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./games.css";

// ---------------------------------------------------------------------------
// Shared: chance, what a game keeps, its sounds, its keys
// ---------------------------------------------------------------------------

type Rand = () => number;

/** A copy in random order (Fisher–Yates). */
export function shuffled<T>(items: readonly T[], rand: Rand = Math.random): T[] {
  const out = [...items];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1));
    const keep = out[i]!;
    out[i] = out[j]!;
    out[j] = keep;
  }
  return out;
}

const between = (min: number, max: number, rand: Rand) => min + Math.floor(rand() * (max - min + 1));
const clamp01 = (value: number) => (Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0);
/** A kept count, whatever was kept (a broken entry counts as 0). */
const count = (value: unknown) => (typeof value === "number" && Number.isFinite(value) && value > 0 ? Math.floor(value) : 0);

/** What a game kept over its start values; something that isn't an object (a broken entry) gives the start values. */
function tidy<T extends object>(raw: unknown, fallback: T): T {
  return raw && typeof raw === "object" && !Array.isArray(raw) ? { ...fallback, ...(raw as Partial<T>) } : fallback;
}

/** A game's kept state (shared by its tile and card). A picture keeps nothing. */
function useGameData<T extends object>(id: string, fallback: T, preview: boolean) {
  const [raw, setRaw] = useWidgetData<T>(id, fallback, !preview);
  const data = useMemo(() => tidy(raw, fallback), [raw, fallback]);
  const setData = useCallback((change: (now: T) => T) => setRaw((now) => change(tidy(now, fallback))), [setRaw, fallback]);
  return [data, setData] as const;
}

interface Note {
  f: number;
  at?: number;
  ms?: number;
  to?: number;
  type?: OscillatorType;
  gain?: number;
}

const SOUNDS = {
  eat: [{ f: 760, to: 1240, ms: 90, gain: 0.05 }],
  bonus: [
    { f: 880, ms: 80 },
    { f: 1175, at: 70, ms: 90 },
    { f: 1568, at: 140, ms: 170 },
  ],
  crash: [{ f: 260, to: 70, ms: 380, type: "triangle", gain: 0.09 }],
  flip: [{ f: 540, to: 720, ms: 45, type: "triangle", gain: 0.03 }],
  match: [
    { f: 784, ms: 100 },
    { f: 1175, at: 90, ms: 180 },
  ],
  win: [
    { f: 523, ms: 150 },
    { f: 659, at: 110, ms: 150 },
    { f: 784, at: 220, ms: 150 },
    { f: 1047, at: 330, ms: 340 },
  ],
  lose: [
    { f: 440, ms: 170, type: "triangle" },
    { f: 349, at: 160, ms: 170, type: "triangle" },
    { f: 262, at: 320, ms: 320, type: "triangle" },
  ],
  draw: [
    { f: 587, ms: 140 },
    { f: 587, at: 160, ms: 220 },
  ],
  place: [{ f: 620, ms: 55, type: "triangle", gain: 0.035 }],
  right: [
    { f: 988, ms: 70, gain: 0.045 },
    { f: 1480, at: 60, ms: 120, gain: 0.04 },
  ],
  wrong: [{ f: 220, to: 170, ms: 190, type: "triangle", gain: 0.06 }],
  tick: [{ f: 2100, ms: 12, type: "square", gain: 0.012 }],
  swirl: [
    { f: 330, to: 660, ms: 1000, gain: 0.028 },
    { f: 495, to: 990, at: 140, ms: 900, gain: 0.018 },
  ],
  reveal: [
    { f: 1319, ms: 280, gain: 0.03 },
    { f: 1760, at: 90, ms: 400, gain: 0.024 },
    { f: 2637, at: 180, ms: 520, gain: 0.014 },
  ],
} satisfies Record<string, Note[]>;
type SoundName = keyof typeof SOUNDS;

let audioContext: AudioContext | null = null;

/** A few soft notes – only after something the user did, never in a picture (`on` false). */
function sound(name: SoundName, on: boolean): void {
  if (!on || typeof window === "undefined") return;
  try {
    const Context = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Context) return;
    audioContext ??= new Context();
    const audio = audioContext;
    void audio.resume?.().catch(() => {});
    const start = audio.currentTime + 0.01;
    for (const note of SOUNDS[name] as readonly Note[]) {
      const at = start + (note.at ?? 0) / 1000;
      const length = (note.ms ?? 120) / 1000;
      const tone = audio.createOscillator();
      const gain = audio.createGain();
      tone.type = note.type ?? "sine";
      tone.frequency.setValueAtTime(note.f, at);
      if (note.to) tone.frequency.exponentialRampToValueAtTime(note.to, at + length);
      gain.gain.setValueAtTime(0.0001, at);
      gain.gain.exponentialRampToValueAtTime(note.gain ?? 0.05, at + Math.min(0.012, length / 3));
      gain.gain.exponentialRampToValueAtTime(0.0001, at + length);
      tone.connect(gain).connect(audio.destination);
      tone.start(at);
      tone.stop(at + length + 0.03);
    }
  } catch {
    // No sound where there is none: the game plays on.
  }
}

function SoundToggle({ muted, onToggle }: { muted: boolean | undefined; onToggle: () => void }) {
  return (
    <button type="button" className="nova-w-icon-btn" aria-label={muted ? "Ton einschalten" : "Ton ausschalten"} title={muted ? "Ton an" : "Ton aus"} onClick={onToggle}>
      {muted ? <VolumeX size={13} /> : <Volume2 size={13} />}
    </button>
  );
}

/** A key meant for a game: not typed into a field, not with Ctrl, Alt or Win. */
function gameKey(event: KeyboardEvent): string | null {
  if (event.ctrlKey || event.altKey || event.metaKey) return null;
  const target = event.target as HTMLElement | null;
  if (target?.closest?.("input, textarea, [contenteditable]")) return null;
  return event.key.length === 1 ? event.key.toLowerCase() : event.key;
}

/** A focused button handles its own Enter and Space. */
const onButton = (event: KeyboardEvent) => Boolean((event.target as HTMLElement | null)?.closest?.("button"));

/** Little bits of colour flying out (a win). */
function Confetti({ className, pieces = 14 }: { className: string; pieces?: number }) {
  const colors = ["#ffd166", "#ff8fb1", "#7dd3fc", "#a7f3d0", "#c4b5fd", "var(--dock-accent)"];
  return (
    <span className={className} aria-hidden>
      {Array.from({ length: pieces }, (_, i) => (
        <i key={i} style={{ "--a": `${Math.round((i / pieces) * 360 + (i % 3) * 9)}deg`, "--d": `${34 + (i % 4) * 9}px`, "--c": colors[i % colors.length], "--t": `${(i % 5) * 30}ms` } as CSSProperties} />
      ))}
    </span>
  );
}

// ---------------------------------------------------------------------------
// Tagesaufgabe: one challenge a day across the games (the same for the whole day), a streak of
// days it was done, and each game's best per week
// ---------------------------------------------------------------------------

export type DailyKind = "snake" | "pairs" | "tictactoe" | "mathquiz" | "capitals";
export const DAILY_KINDS: readonly DailyKind[] = ["snake", "pairs", "tictactoe", "mathquiz", "capitals"];
const GAME_NAMES: Record<DailyKind, string> = { snake: "Schlange", pairs: "Memory", tictactoe: "Drei in einer Reihe", mathquiz: "Kopfrechnen", capitals: "Hauptstädte" };
/** What a day may ask of each game. Drei in einer Reihe: 1 a win, 2 a draw on "Unschlagbar". */
const DAILY_GOALS: Record<DailyKind, readonly number[]> = {
  snake: [10, 12, 15, 18, 20],
  pairs: [16, 18, 20, 22],
  tictactoe: [1, 2],
  mathquiz: [12, 15, 18, 20],
  capitals: [7, 8, 9],
};
/** A game counts as in the dock for this many days after its card was last opened. */
const DAILY_SEEN_DAYS = 14;
/** Where the games keep their shared challenge (NOVA's database, like a widget's own data). */
export const DAILY_ID = "games-daily";

export interface DailyTask {
  kind: DailyKind;
  goal: number;
}
export type DailyResult =
  | { kind: "snake"; score: number }
  | { kind: "pairs"; moves: number }
  | { kind: "tictactoe"; outcome: "won" | "draw" | "lost"; level: TttLevel }
  | { kind: "mathquiz"; correct: number }
  | { kind: "capitals"; score: number };

export interface DailyRecord {
  /** The day `task` is for (YYYY-MM-DD). */
  day: string;
  task: DailyTask | null;
  done: boolean;
  /** Days in a row it was done, up to `last`. */
  streak: number;
  best: number;
  last: string | null;
  /** Each game's last day its card was open (which games there are to ask of). */
  seen: Partial<Record<DailyKind, string>>;
}
const DAILY_START: DailyRecord = { day: "", task: null, done: false, streak: 0, best: 0, last: null, seen: {} };

/** A day's own number (FNV-1a): the same day, the same challenge. */
export function daySeed(day: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < day.length; i++) hash = Math.imul(hash ^ day.charCodeAt(i), 0x01000193) >>> 0;
  return hash;
}

/** The day `days` from `day` (YYYY-MM-DD). */
export function shiftDay(day: string, days: number): string {
  const [y, m, d] = day.split("-").map(Number);
  return todayKey(new Date(y ?? 1970, (m ?? 1) - 1, (d ?? 1) + days));
}

/** The day's challenge among the games there are: chosen by the day alone. */
export function dailyTask(day: string, kinds: readonly DailyKind[]): DailyTask | null {
  const pool = DAILY_KINDS.filter((k) => kinds.includes(k));
  if (!pool.length) return null;
  const seed = daySeed(day);
  const kind = pool[seed % pool.length]!;
  const goals = DAILY_GOALS[kind];
  return { kind, goal: goals[Math.floor(seed / 97) % goals.length]! };
}

export function dailyText(task: DailyTask): string {
  switch (task.kind) {
    case "snake":
      return `Schlange: ${task.goal} Punkte`;
    case "pairs":
      return `Memory unter ${task.goal} Zügen`;
    case "tictactoe":
      return task.goal === 2 ? "Drei in einer Reihe: Remis auf Unschlagbar" : "Drei in einer Reihe: ein Sieg";
    case "mathquiz":
      return `Kopfrechnen: ${task.goal} richtig`;
    case "capitals":
      return `Hauptstädte: ${task.goal} von ${CAPITALS_PER_ROUND}`;
  }
}

/** Whether a game's result does the challenge. */
export function dailyMet(task: DailyTask, result: DailyResult): boolean {
  if (task.kind !== result.kind) return false;
  switch (result.kind) {
    case "snake":
      return result.score >= task.goal;
    case "pairs":
      return result.moves < task.goal;
    case "tictactoe":
      return task.goal === 2 ? result.level === "hard" && result.outcome === "draw" : result.outcome === "won";
    case "mathquiz":
      return result.correct >= task.goal;
    case "capitals":
      return result.score >= task.goal;
  }
}

/** A game's card was opened on `day`: it counts as there, and a new day gets its challenge
 * (among the games seen lately). Unchanged: the same object. */
export function rollDaily(record: DailyRecord, day: string, kind: DailyKind): DailyRecord {
  if (record.day === day && record.task && record.seen[kind] === day) return record;
  const seen = { ...record.seen, [kind]: day };
  if (record.day === day && record.task) return { ...record, seen };
  const since = shiftDay(day, -DAILY_SEEN_DAYS);
  const task = dailyTask(
    day,
    DAILY_KINDS.filter((k) => (seen[k] ?? "") >= since),
  );
  return record.day === day ? { ...record, seen, task } : { ...record, day, seen, task, done: false };
}

/** The challenge done on `day`: the streak goes on from yesterday (or starts again). */
export function finishDaily(record: DailyRecord, day: string): DailyRecord {
  if (record.day !== day || record.done || !record.task) return record;
  const streak = record.last === day ? record.streak : record.last === shiftDay(day, -1) ? record.streak + 1 : 1;
  return { ...record, done: true, streak, last: day, best: Math.max(record.best, streak) };
}

/** The streak as of `day`: it holds while yesterday's challenge was done. */
export function dailyStreak(record: DailyRecord, day: string): number {
  return record.last === day || record.last === shiftDay(day, -1) ? record.streak : 0;
}

function tidyDaily(raw: unknown): DailyRecord {
  const r = tidy(raw, DAILY_START);
  const task = r.task && typeof r.task === "object" && DAILY_KINDS.includes(r.task.kind) && typeof r.task.goal === "number" ? r.task : null;
  const seen = r.seen && typeof r.seen === "object" && !Array.isArray(r.seen) ? r.seen : {};
  return { day: typeof r.day === "string" ? r.day : "", task, done: r.done === true, streak: count(r.streak), best: count(r.best), last: typeof r.last === "string" ? r.last : null, seen };
}

/** The ISO week of a day: "2026-W50". */
export function weekKey(at: Date): string {
  const d = new Date(Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()));
  d.setUTCDate(d.getUTCDate() + 4 - (d.getUTCDay() || 7));
  const year = d.getUTCFullYear();
  const week = Math.ceil(((d.getTime() - Date.UTC(year, 0, 1)) / 86_400_000 + 1) / 7);
  return `${year}-W${String(week).padStart(2, "0")}`;
}

/** The kept weeks (the last eight), oldest first; whatever else was kept is left out. */
export function cleanWeeks(raw: unknown): [string, number][] {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return [];
  return Object.entries(raw as Record<string, unknown>)
    .filter((entry): entry is [string, number] => /^\d{4}-W\d{2}$/.test(entry[0]) && typeof entry[1] === "number" && Number.isFinite(entry[1]) && entry[1] >= 0)
    .sort(([a], [b]) => a.localeCompare(b))
    .slice(-8);
}

/** A result into its week: the week's best stays (`lower`: fewer is better). */
export function bestOfWeek(weeks: unknown, at: Date, value: number, lower = false): Record<string, number> {
  const kept = Object.fromEntries(cleanWeeks(weeks));
  const key = weekKey(at);
  const was = kept[key];
  if (Number.isFinite(value) && value > 0 && (was === undefined || (lower ? value < was : value > was))) kept[key] = value;
  return Object.fromEntries(cleanWeeks(kept));
}

/** One more for the week (wins). */
export function addToWeek(weeks: unknown, at: Date, amount = 1): Record<string, number> {
  const kept = Object.fromEntries(cleanWeeks(weeks));
  const key = weekKey(at);
  kept[key] = (kept[key] ?? 0) + amount;
  return Object.fromEntries(cleanWeeks(kept));
}

/** The shared challenge read as soon as a game is in the dock (its tile), so that its card,
 * opened later, never writes over what it hasn't read yet. */
function useDailyPreload(preview: boolean) {
  useWidgetData<DailyRecord>(DAILY_ID, DAILY_START, !preview);
}

/** A game card's view of the day's challenge: what it is, whether it's done, the streak, and
 * `report` for a game's result (once done: a trophy on the tile). A picture shows a sample. */
function useDaily(kind: DailyKind, widgetId: string, preview: boolean) {
  const [raw, setRaw] = useWidgetData<DailyRecord>(DAILY_ID, DAILY_START, !preview);
  const record = useMemo(() => tidyDaily(raw), [raw]);
  const latest = useRef(record);
  latest.current = record;
  const now = useNow(60_000);
  const day = todayKey(new Date(now));
  // Opened: this game is in the dock. A moment later (what is kept has surely been read by then),
  // and only when something changes.
  useEffect(() => {
    if (preview) return;
    const timer = setTimeout(() => {
      const today = todayKey();
      if (rollDaily(latest.current, today, kind) !== latest.current) setRaw((was) => rollDaily(tidyDaily(was), today, kind));
    }, 1200);
    return () => clearTimeout(timer);
  }, [preview, kind, day, setRaw]);
  const since = shiftDay(day, -DAILY_SEEN_DAYS);
  const task = preview ? dailyTask(day, DAILY_KINDS) : record.day === day && record.task ? record.task : dailyTask(day, DAILY_KINDS.filter((k) => k === kind || (record.seen[k] ?? "") >= since));
  const done = !preview && record.day === day && record.done;
  const streak = preview ? 3 : dailyStreak(record, day);
  /** A game's result: true when it just did the day's challenge. */
  const report = (result: DailyResult): boolean => {
    if (preview) return false;
    const today = todayKey();
    const rolled = rollDaily(latest.current, today, kind);
    if (!rolled.task || rolled.done || !dailyMet(rolled.task, result)) return false;
    let won = false;
    setRaw((was) => {
      const r = rollDaily(tidyDaily(was), today, kind);
      if (!r.task || r.done || !dailyMet(r.task, result)) return r;
      won = true;
      return finishDaily(r, today);
    });
    if (won) alertWidget(widgetId, { badge: "🏆" });
    return won;
  };
  return { task, done, streak, report, preview };
}
type Daily = ReturnType<typeof useDaily>;

/** A few weeks to show in a picture (the gallery) where nothing was played yet. */
function sampleWeeks(lower: boolean | undefined, unit: string): Record<string, number> {
  const values = lower ? [24, 21, 22, 19] : unit === "Siege" ? [3, 5, 2, 4] : unit.startsWith("von") ? [6, 8, 7, 9] : [9, 12, 11, 15];
  const now = new Date();
  return Object.fromEntries(values.map((value, i) => [weekKey(new Date(now.getFullYear(), now.getMonth(), now.getDate() - (values.length - 1 - i) * 7)), value]));
}

/** The weeks' bests as small columns, the current week lit; a record first if there is one. */
function WeekBests({ weeks, unit, lower, best, bestLabel = "Rekord" }: { weeks: unknown; unit: string; lower?: boolean; best?: number | null; bestLabel?: string }) {
  const entries = cleanWeeks(weeks).slice(-5);
  if (!entries.length && (best === null || best === undefined)) return null;
  const values = entries.map(([, v]) => v).filter((v) => v > 0);
  const top = Math.max(1, ...values);
  const low = values.length ? Math.min(...values) : 1;
  const current = weekKey(new Date());
  return (
    <div className="nova-w-games-weeks" role="list" aria-label={`Bestwerte pro Woche (${unit})`}>
      {best !== null && best !== undefined && (
        <span className="nova-w-games-week" role="listitem" data-best title={`${bestLabel}: ${best} ${unit}`}>
          <b>
            <Trophy size={10} /> {best}
          </b>
          <small>{bestLabel}</small>
        </span>
      )}
      {entries.map(([key, value]) => {
        const week = Number(key.slice(6));
        const fill = lower ? (value > 0 ? low / value : 0) : value / top;
        return (
          <span key={key} className="nova-w-games-week" role="listitem" data-now={key === current || undefined} style={{ "--fill": clamp01(fill).toFixed(3) } as CSSProperties} title={`KW ${week}: ${value} ${unit}${key === current ? " (diese Woche)" : ""}`}>
            <b>{value}</b>
            <small>KW {week}</small>
          </span>
        );
      })}
    </div>
  );
}

/** Under a game: the day's challenge (and the streak), and its bests per week. */
function GameExtras({ kind, daily, weeks, compact, hint }: { kind: DailyKind; daily: Daily; weeks?: { values: unknown; unit: string; lower?: boolean; best?: number | null; bestLabel?: string }; compact?: boolean; hint?: string }) {
  const { task, done, streak } = daily;
  const here = task?.kind === kind;
  const values = weeks && daily.preview && !cleanWeeks(weeks.values).length ? sampleWeeks(weeks.lower, weeks.unit) : weeks?.values;
  const bests = !compact && weeks ? <WeekBests weeks={values} unit={weeks.unit} lower={weeks.lower} best={weeks.best} bestLabel={weeks.bestLabel} /> : null;
  return (
    <div className="nova-w-games-extra">
      {task && (
        <div className="nova-w-games-daily" data-done={done || undefined} data-here={here || undefined} title={done ? "Die Tagesaufgabe ist für heute geschafft." : here ? "Die Tagesaufgabe von heute – hier in diesem Spiel." : `Die Tagesaufgabe von heute ist in ${GAME_NAMES[task.kind]}.`}>
          <span className="nova-w-games-cup" key={done ? "done" : "open"}>
            {done ? <Check size={12} strokeWidth={3.2} /> : <Trophy size={12} />}
          </span>
          <span className="nova-w-games-task">
            <small>{done ? "Geschafft ·" : "Heute ·"}</small> {dailyText(task)}
          </span>
          {streak > 0 && (
            <em title={`${streak} ${streak === 1 ? "Tag" : "Tage"} in Folge geschafft`}>
              <Flame size={11} /> {streak}
            </em>
          )}
        </div>
      )}
      {bests ?? (hint && !compact ? <p className="nova-w-foot nova-w-games-hint">{hint}</p> : null)}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Schlange: the classic, glowing
// ---------------------------------------------------------------------------

export const SNAKE_COLS = 16;
export const SNAKE_ROWS = 12;
/** How long a golden spark stays (steps). */
export const BONUS_STEPS = 45;

export type Dir = "up" | "down" | "left" | "right";
export interface Cell {
  x: number;
  y: number;
}
export interface SnakeState {
  /** Head first. */
  snake: Cell[];
  dir: Dir;
  food: Cell;
  bonus: { at: Cell; left: number } | null;
  score: number;
  alive: boolean;
  /** What the last step ate. */
  ate: "food" | "bonus" | null;
  steps: number;
}

const MOVE: Record<Dir, Cell> = { up: { x: 0, y: -1 }, down: { x: 0, y: 1 }, left: { x: -1, y: 0 }, right: { x: 1, y: 0 } };
const OPPOSITE: Record<Dir, Dir> = { up: "down", down: "up", left: "right", right: "left" };
const HEADING: Record<Dir, number> = { right: 0, down: 90, left: 180, up: 270 };
const sameCell = (a: Cell, b: Cell) => a.x === b.x && a.y === b.y;

/** A random cell nobody takes (null: the field is full). */
export function freeCell(taken: readonly Cell[], rand: Rand = Math.random): Cell | null {
  const used = new Set(taken.map((c) => c.y * SNAKE_COLS + c.x));
  const free: number[] = [];
  for (let i = 0; i < SNAKE_COLS * SNAKE_ROWS; i++) if (!used.has(i)) free.push(i);
  if (!free.length) return null;
  const at = free[Math.floor(rand() * free.length)]!;
  return { x: at % SNAKE_COLS, y: Math.floor(at / SNAKE_COLS) };
}

/** Three cells long, heading right, the first spark straight ahead. */
export function snakeStart(): SnakeState {
  const y = Math.floor(SNAKE_ROWS / 2);
  return {
    snake: [
      { x: 4, y },
      { x: 3, y },
      { x: 2, y },
    ],
    dir: "right",
    food: { x: 10, y },
    bonus: null,
    score: 0,
    alive: true,
    ate: null,
    steps: 0,
  };
}

/** One step: turn (never straight back), move, eat and grow – or hit a wall or itself. */
export function snakeStep(state: SnakeState, turn: Dir | null, rand: Rand = Math.random): SnakeState {
  if (!state.alive) return state;
  const dir = turn && turn !== OPPOSITE[state.dir] ? turn : state.dir;
  const head = state.snake[0]!;
  const next = { x: head.x + MOVE[dir].x, y: head.y + MOVE[dir].y };
  const eatsFood = sameCell(next, state.food);
  const eatsBonus = state.bonus !== null && sameCell(next, state.bonus.at);
  // Unless it grows, the tail moves on in this step: the head may follow it into its place.
  const body = eatsFood || eatsBonus ? state.snake : state.snake.slice(0, -1);
  const out = next.x < 0 || next.y < 0 || next.x >= SNAKE_COLS || next.y >= SNAKE_ROWS;
  if (out || body.some((c) => sameCell(c, next))) return { ...state, dir, alive: false, ate: null };
  const snake = [next, ...body];
  let score = state.score;
  let food = state.food;
  let bonus = state.bonus && !eatsBonus && state.bonus.left > 1 ? { at: state.bonus.at, left: state.bonus.left - 1 } : null;
  if (eatsBonus) score += 3;
  if (eatsFood) {
    score += 1;
    food = freeCell(bonus ? [...snake, bonus.at] : snake, rand) ?? food;
    // Every fifth spark brings a golden one along, for a little while.
    if (!bonus && score % 5 === 0) {
      const at = freeCell([...snake, food], rand);
      if (at) bonus = { at, left: BONUS_STEPS };
    }
  }
  return { snake, dir, food, bonus, score, alive: true, ate: eatsFood ? "food" : eatsBonus ? "bonus" : null, steps: state.steps + 1 };
}

/** The snake as drawn `t` (0–1) of the way from its last step to this one: the head glides
 * into its new cell, the tail out of its old one, the body in between stays. */
export function snakeShape(before: readonly Cell[], now: readonly Cell[], t: number): Cell[] {
  // No step yet (a new game): it lies still.
  if (before === now || !before.length || !now.length) return [...now];
  const lerp = (a: Cell, b: Cell) => ({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t });
  const points = [lerp(before[0]!, now[0]!), ...before];
  if (now.length <= before.length && before.length > 1) points[points.length - 1] = lerp(before[before.length - 1]!, before[before.length - 2]!);
  return points;
}

/** Time per step: 150 ms at the start, ever quicker with each spark, never below 62 ms. */
export const snakeInterval = (score: number) => Math.round(62 + 88 * Math.pow(0.95, Math.max(0, score)));

interface SnakeData {
  best: number;
  games: number;
  muted?: boolean;
  /** The best score per ISO week. */
  weeks?: Record<string, number>;
}
const SNAKE_DATA: SnakeData = { best: 0, games: 0 };
type SnakeStatus = "ready" | "playing" | "paused" | "over";
const SNAKE_KEYS: Record<string, Dir> = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right", w: "up", s: "down", a: "left", d: "right" };
const DIR_LABEL: Record<Dir, string> = { up: "Nach oben", down: "Nach unten", left: "Nach links", right: "Nach rechts" };
const DIR_ICON: Record<Dir, LucideIcon> = { up: ArrowUp, down: ArrowDown, left: ArrowLeft, right: ArrowRight };
const STAR_PATH = "M0-.46C.07-.12.12-.07.46 0C.12.07.07.12 0 .46C-.07.12-.12.07-.46 0C-.12-.07-.07-.12 0-.46Z";

function SnakeGlyph() {
  return (
    <svg className="nova-w-snake-glyph" viewBox="0 0 28 18" aria-hidden>
      <path className="nova-w-snake-glyph-body" d="M3 13.5C6 13.5 6.6 5.5 10.6 5.5S15 13.5 18.8 13.5C21.2 13.5 22.4 10.5 23 8" />
      <path className="nova-w-snake-glyph-beads" d="M3 13.5C6 13.5 6.6 5.5 10.6 5.5S15 13.5 18.8 13.5C21.2 13.5 22.4 10.5 23 8" />
      <circle className="nova-w-snake-glyph-head" cx="23" cy="8" r="2.7" />
      <circle className="nova-w-snake-glyph-eye" cx="23.9" cy="7.3" r=".75" />
      <path className="nova-w-snake-glyph-food" d="M26.2 1.2l.55 1.45 1.45.55-1.45.55-.55 1.45-.55-1.45-1.45-.55 1.45-.55z" />
    </svg>
  );
}

function SnakeTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useGameData(widget.id, SNAKE_DATA, preview);
  useDailyPreload(preview);
  const best = count(data.best);
  if (size === "s") {
    return (
      <TileBox className="nova-w-snake">
        <span className="nova-w-snake-tile-s" data-empty={!best || undefined}>
          <SnakeGlyph />
          {best > 0 && <b>{best}</b>}
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox className="nova-w-snake">
      <SnakeGlyph />
      <span className="nova-w-stack">
        <b className="nova-w-big">{best || "–"}</b>
        <span className="nova-w-small">Rekord</span>
      </span>
    </TileBox>
  );
}

/** A spark to eat; a golden one shows how long it stays. */
function FoodSpark({ at, gold, left }: { at: Cell; gold?: boolean; left?: number }) {
  return (
    <g transform={`translate(${at.x + 0.5} ${at.y + 0.5})`}>
      {left !== undefined && <circle className="nova-w-snake-timer" r=".66" pathLength={1} strokeDasharray={`${clamp01(left).toFixed(3)} 1`} transform="rotate(-90)" />}
      <g className="nova-w-snake-spawn">
        <g className="nova-w-snake-food" data-gold={gold || undefined}>
          <circle className="nova-w-snake-halo" r=".52" />
          <path d={STAR_PATH} />
        </g>
      </g>
    </g>
  );
}

interface SnakeBurst {
  key: number;
  at: Cell;
  gold: boolean;
  delay: number;
}

function SnakeCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useGameData(widget.id, SNAKE_DATA, preview);
  const daily = useDaily("snake", widget.id, preview);
  const [status, setStatus] = useState<SnakeStatus>("ready");
  const [record, setRecord] = useState(false);
  const [burst, setBurst] = useState<SnakeBurst | null>(null);
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  const game = useRef<SnakeState>(snakeStart());
  /** The snake before the last step (the drawing glides from it). */
  const before = useRef<Cell[]>(game.current.snake);
  const queue = useRef<Dir[]>([]);
  /** When the last step was; while paused, how far into the next one it was. */
  const clock = useRef({ last: 0, held: 0 });
  const body = useRef<SVGPathElement>(null);
  const beads = useRef<SVGPathElement>(null);
  const shine = useRef<SVGPathElement>(null);
  const head = useRef<SVGGElement>(null);
  const on = !preview && !data.muted;
  const best = count(data.best);

  const draw = (t: number) => {
    const points = snakeShape(before.current, game.current.snake, clamp01(t));
    const d = points.map((p, i) => `${i ? "L" : "M"}${(p.x + 0.5).toFixed(3)} ${(p.y + 0.5).toFixed(3)}`).join("");
    for (const path of [body.current, beads.current, shine.current]) path?.setAttribute("d", d);
    const front = points[0];
    if (front) head.current?.setAttribute("transform", `translate(${(front.x + 0.5).toFixed(3)} ${(front.y + 0.5).toFixed(3)}) rotate(${HEADING[game.current.dir]})`);
  };
  const finish = (score: number) => {
    sound("crash", on);
    setStatus("over");
    setRecord(score > 0 && score > best);
    setData((now) => ({ ...now, best: Math.max(count(now.best), score), games: count(now.games) + 1, weeks: bestOfWeek(now.weeks, new Date(), score) }));
    daily.report({ kind: "snake", score });
  };
  const step = (): boolean => {
    const now = game.current;
    const next = snakeStep(now, queue.current.shift() ?? null);
    game.current = next;
    if (!next.alive) {
      finish(next.score);
      return false;
    }
    before.current = now.snake;
    if (next.ate) {
      sound(next.ate === "bonus" ? "bonus" : "eat", on);
      // The day's challenge counts the moment it is reached.
      daily.report({ kind: "snake", score: next.score });
      // It pops once the drawn head gets there (a step later).
      setBurst({ key: next.steps, at: next.snake[0]!, gold: next.ate === "bonus", delay: snakeInterval(next.score) });
    }
    redraw();
    return true;
  };
  const start = () => {
    game.current = snakeStart();
    before.current = game.current.snake;
    queue.current = [];
    clock.current = { last: performance.now(), held: 0 };
    setRecord(false);
    setBurst(null);
    setStatus("playing");
  };
  const pause = () => {
    clock.current.held = Math.min(performance.now() - clock.current.last, snakeInterval(game.current.score));
    setStatus("paused");
  };
  const resume = () => {
    clock.current.last = performance.now() - clock.current.held;
    setStatus("playing");
  };
  const toggle = () => (status === "playing" ? pause() : status === "paused" ? resume() : start());
  /** Up to three turns wait their step; straight back never. */
  const steer = (dir: Dir) => {
    const last = queue.current.at(-1) ?? game.current.dir;
    if (dir === last || dir === OPPOSITE[last] || queue.current.length >= 3) return;
    queue.current.push(dir);
  };
  const grab = () => {
    if (!preview) keyboard(true);
  };

  const live = useRef({ draw, step, steer, toggle, resume, status });
  live.current = { draw, step, steer, toggle, resume, status };
  const keep = useRef(setData);
  keep.current = setData;

  // At rest (ready, paused, over) the drawing stands; while it runs, the loop draws.
  useLayoutEffect(() => {
    if (status === "playing") return;
    draw(status === "ready" ? 0 : status === "over" ? 1 : clock.current.held / snakeInterval(game.current.score));
  });

  useEffect(() => {
    if (status !== "playing") return;
    let frame = 0;
    const tick = (now: number) => {
      const { draw: paint, step: move } = live.current;
      let t = (now - clock.current.last) / snakeInterval(game.current.score);
      if (t >= 1) {
        // More than a step behind (the window slept): no leaps, it goes on from here.
        clock.current.last = t >= 2 ? now : clock.current.last + snakeInterval(game.current.score);
        if (!move()) return paint(1);
        t = (now - clock.current.last) / snakeInterval(game.current.score);
      }
      paint(t);
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [status]);

  // Keys, only in the dock and only once a game is going.
  useEffect(() => {
    if (preview || status === "ready") return;
    const onKey = (event: KeyboardEvent) => {
      const key = gameKey(event);
      if (!key) return;
      const dir = SNAKE_KEYS[key];
      if (dir) {
        event.preventDefault();
        if (live.current.status === "over") return;
        if (live.current.status === "paused") live.current.resume();
        live.current.steer(dir);
        return;
      }
      if (key === "p" || ((key === " " || key === "Enter") && !onButton(event))) {
        event.preventDefault();
        live.current.toggle();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [preview, status]);

  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );
  // Closed mid-game: a new best still counts.
  useEffect(
    () => () => {
      const at = live.current.status;
      const score = game.current.score;
      if ((at === "playing" || at === "paused") && score > 0) keep.current((now) => ({ ...now, best: Math.max(count(now.best), score), weeks: bestOfWeek(now.weeks, new Date(), score) }));
    },
    [],
  );

  const onBoard = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    grab();
    if (status === "ready" || status === "over") return start();
    if (status === "paused") return resume();
    // Playing: a click turns it towards where it was.
    const box = event.currentTarget.getBoundingClientRect();
    if (!box.width || !box.height) return;
    const x = ((event.clientX - box.left) / box.width) * SNAKE_COLS - 0.5;
    const y = ((event.clientY - box.top) / box.height) * SNAKE_ROWS - 0.5;
    const front = game.current.snake[0]!;
    const heading = queue.current.at(-1) ?? game.current.dir;
    if (heading === "left" || heading === "right") {
      if (Math.abs(y - front.y) >= 0.5) steer(y < front.y ? "up" : "down");
    } else if (Math.abs(x - front.x) >= 0.5) steer(x < front.x ? "left" : "right");
  };
  const press = (dir: Dir) => {
    grab();
    if (status === "ready" || status === "over") start();
    else if (status === "paused") resume();
    steer(dir);
  };

  const g = game.current;
  return (
    <div className="nova-w-card nova-w-snake-card">
      <CardHead icon={Worm} title="Schlange">
        <span className="nova-w-snake-best" title="Rekord">
          <Trophy size={12} /> {best}
        </span>
        <SoundToggle muted={data.muted} onToggle={() => setData((now) => ({ ...now, muted: !now.muted }))} />
      </CardHead>
      <div className="nova-w-snake-board" data-status={status} onPointerDown={onBoard} aria-label="Spielfeld">
        <svg viewBox={`0 0 ${SNAKE_COLS} ${SNAKE_ROWS}`} aria-hidden>
          <FoodSpark key={`f${g.food.x}-${g.food.y}`} at={g.food} />
          {g.bonus && <FoodSpark key={`b${g.bonus.at.x}-${g.bonus.at.y}`} at={g.bonus.at} gold left={g.bonus.left / BONUS_STEPS} />}
          {burst && (
            <g key={burst.key} transform={`translate(${burst.at.x + 0.5} ${burst.at.y + 0.5})`}>
              <g className="nova-w-snake-burst" data-gold={burst.gold || undefined} style={{ "--delay": `${burst.delay}ms` } as CSSProperties}>
                <path d={STAR_PATH} />
                <circle r=".55" />
              </g>
            </g>
          )}
          <g className="nova-w-snake-snake">
            <path ref={body} className="nova-w-snake-body" />
            <path ref={beads} className="nova-w-snake-beads" />
            <path ref={shine} className="nova-w-snake-shine" />
            <g ref={head}>
              <path className="nova-w-snake-tongue" d="M.4 0H.72M.72 0L.86-.1M.72 0L.86.1" />
              <circle className="nova-w-snake-skull" r=".47" />
              <circle className="nova-w-snake-eye" cx=".12" cy="-.2" r=".13" />
              <circle className="nova-w-snake-eye" cx=".12" cy=".2" r=".13" />
              <circle className="nova-w-snake-pupil" cx=".17" cy="-.2" r=".065" />
              <circle className="nova-w-snake-pupil" cx=".17" cy=".2" r=".065" />
            </g>
          </g>
        </svg>
        {status !== "playing" && (
          <div className="nova-w-snake-overlay" key={status}>
            {status === "ready" && (
              <>
                <b>Bereit?</b>
                <span>Klick ins Feld zum Starten</span>
                <span className="nova-w-snake-hint">Pfeiltasten, WASD oder Klick lenken</span>
              </>
            )}
            {status === "paused" && (
              <>
                <b>Pause</b>
                <span>Klick oder Leertaste – weiter geht’s</span>
              </>
            )}
            {status === "over" && (
              <>
                <b>{record ? "Neuer Rekord!" : "Erwischt!"}</b>
                <span className="nova-w-snake-final">
                  {g.score} {g.score === 1 ? "Punkt" : "Punkte"}
                </span>
                <span>Klick fürs nächste Spiel</span>
              </>
            )}
            {status === "over" && record && <Confetti className="nova-w-snake-confetti" />}
          </div>
        )}
      </div>
      <div className="nova-w-snake-bar">
        <span className="nova-w-snake-score">
          <b key={g.score}>{g.score}</b>
          <span>{g.score === 1 ? "Punkt" : "Punkte"}</span>
        </span>
        <div className="nova-w-snake-pad" role="group" aria-label="Lenken">
          {(["up", "left", "down", "right"] as const).map((dir) => {
            const Icon = DIR_ICON[dir];
            return (
              <button
                key={dir}
                type="button"
                data-dir={dir}
                aria-label={DIR_LABEL[dir]}
                onMouseDown={(event) => event.preventDefault()}
                onPointerDown={(event) => event.button === 0 && press(dir)}
                onClick={(event) => event.detail === 0 && press(dir)}
              >
                <Icon size={14} strokeWidth={2.6} />
              </button>
            );
          })}
        </div>
        <Btn
          round
          label={status === "playing" ? "Pause" : status === "paused" ? "Weiter" : status === "over" ? "Nochmal" : "Start"}
          onClick={() => {
            grab();
            toggle();
          }}
        >
          {status === "playing" ? <Pause size={15} fill="currentColor" /> : status === "over" ? <RotateCcw size={15} /> : <Play size={15} fill="currentColor" />}
        </Btn>
      </div>
      <GameExtras kind="snake" daily={daily} weeks={{ values: data.weeks, unit: "Punkte" }} />
    </div>
  );
}

export const snakeWidget = defineWidget<Record<string, unknown>>({
  kind: "snake",
  name: "Schlange",
  description: "Die leuchtende Schlange sammelt Funken, wird länger und immer schneller.",
  category: "games",
  icon: Worm,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "snake spiel arcade highscore pfeiltasten retro",
  cardWidth: 300,
  Tile: SnakeTile,
  Card: SnakeCard,
});

// ---------------------------------------------------------------------------
// Memory: find the pairs
// ---------------------------------------------------------------------------

const PAIR_FACES: readonly { icon: LucideIcon; color: string }[] = [
  { icon: Star, color: "#ffd166" },
  { icon: Heart, color: "#ff5d8f" },
  { icon: Moon, color: "#a5b4fc" },
  { icon: Sun, color: "#ffb347" },
  { icon: Cloud, color: "#9bd7ff" },
  { icon: Zap, color: "#f5e663" },
  { icon: Flame, color: "#ff7a45" },
  { icon: Leaf, color: "#5ee08a" },
  { icon: Gem, color: "#4fe3e0" },
  { icon: Rocket, color: "#f78bd8" },
  { icon: Anchor, color: "#6b9dff" },
  { icon: Cat, color: "#f6ad7b" },
  { icon: Fish, color: "#38bdf8" },
  { icon: Bird, color: "#c4a7ff" },
  { icon: Snowflake, color: "#d7f0ff" },
  { icon: Clover, color: "#a3e635" },
  { icon: Crown, color: "#ffcf4d" },
  { icon: Ghost, color: "#eef0ff" },
  { icon: Cherry, color: "#ff4d6d" },
  { icon: Feather, color: "#2dd4bf" },
];
export const PAIRS_CARDS = 16;

export interface PairsGame {
  /** Each card's face (an index into the faces), two of each. */
  deck: number[];
  found: number[];
  /** Turned up and not yet matched (at most two). */
  open: number[];
  moves: number;
  /** Time played until `since` (ms); `since`: when the clock last went on (null: it waits). */
  ms: number;
  since: number | null;
  done: boolean;
}

/** Eight faces of all, each twice, shuffled. */
export function pairsDeck(rand: Rand = Math.random): number[] {
  const faces = shuffled(
    PAIR_FACES.map((_, i) => i),
    rand,
  ).slice(0, PAIRS_CARDS / 2);
  return shuffled([...faces, ...faces], rand);
}

export const pairsGame = (rand: Rand = Math.random): PairsGame => ({ deck: pairsDeck(rand), found: [], open: [], moves: 0, ms: 0, since: null, done: false });

/** A card turned: the second of two is a move; a pair stays up. Two that don't match stay up
 * until `pairsHide` (or the next card turned). */
export function pairsFlip(game: PairsGame, index: number, now: number): PairsGame {
  if (game.done || index < 0 || index >= game.deck.length || game.found.includes(index) || game.open.includes(index)) return game;
  const open = game.open.length >= 2 ? [index] : [...game.open, index];
  // The clock runs from the first card turned (and goes on after a pause).
  const since = game.since ?? now;
  if (open.length < 2) return { ...game, open, since };
  const [a, b] = open as [number, number];
  const moves = game.moves + 1;
  if (game.deck[a] !== game.deck[b]) return { ...game, open, moves, since };
  const found = [...game.found, a, b];
  const done = found.length === game.deck.length;
  return { ...game, open: [], found, moves, done, since: done ? null : since, ms: done ? game.ms + Math.max(0, now - since) : game.ms };
}

export const pairsHide = (game: PairsGame): PairsGame => (game.open.length === 2 ? { ...game, open: [] } : game);
export const pairsTime = (game: PairsGame, now: number) => game.ms + (game.since !== null ? Math.max(0, now - game.since) : 0);

interface PairsBest {
  moves: number;
  ms: number;
}
interface PairsData {
  best: PairsBest | null;
  wins: number;
  game: PairsGame | null;
  muted?: boolean;
  /** The fewest moves per ISO week. */
  weeks?: Record<string, number>;
}
const PAIRS_DATA: PairsData = { best: null, wins: 0, game: null };

function validPairs(game: unknown): game is PairsGame {
  if (!game || typeof game !== "object") return false;
  const g = game as Partial<PairsGame>;
  return (
    Array.isArray(g.deck) &&
    g.deck.length === PAIRS_CARDS &&
    g.deck.every((face) => Number.isInteger(face) && face >= 0 && face < PAIR_FACES.length) &&
    Array.isArray(g.found) &&
    Array.isArray(g.open) &&
    typeof g.moves === "number" &&
    typeof g.ms === "number" &&
    (g.since === null || typeof g.since === "number")
  );
}
const bestOf = (best: unknown): PairsBest | null => (best && typeof best === "object" && typeof (best as PairsBest).moves === "number" && typeof (best as PairsBest).ms === "number" ? (best as PairsBest) : null);
const better = (a: PairsBest, than: PairsBest | null) => !than || a.moves < than.moves || (a.moves === than.moves && a.ms < than.ms);

function PairsTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useGameData(widget.id, PAIRS_DATA, preview);
  useDailyPreload(preview);
  const best = bestOf(data.best);
  return (
    <TileBox className="nova-w-pairs">
      <span className="nova-w-pairs-tile" data-size={size}>
        <span className="nova-w-pairs-fan" aria-hidden>
          <i />
          <i />
          <i>
            <Star size="0.95em" fill="currentColor" />
          </i>
        </span>
        {size === "s" && best && <b className="nova-w-pairs-tile-best">{best.moves}</b>}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{best ? `${best.moves} Züge` : "Memory"}</b>
          <span className="nova-w-small">{best ? "Bestwert" : "Paare finden"}</span>
        </span>
      )}
    </TileBox>
  );
}

function PairsCard({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useGameData(widget.id, PAIRS_DATA, preview);
  const daily = useDaily("pairs", widget.id, preview);
  const [fresh] = useState(() => pairsGame());
  const game = validPairs(data.game) ? data.game : fresh;
  const best = bestOf(data.best);
  const on = !preview && !data.muted;
  const running = game.since !== null && !game.done;
  const now = useNow(1000, running);
  const time = pairsTime(game, now);

  // Closed, its clock waits (and goes on with the next card turned).
  const ticking = useRef(running);
  ticking.current = running;
  useEffect(
    () => () => {
      if (!ticking.current) return;
      setData((d) => {
        const g = d.game;
        return validPairs(g) && g.since !== null && !g.done ? { ...d, game: { ...g, ms: pairsTime(g, Date.now()), since: null } } : d;
      });
    },
    [setData],
  );
  // Two that don't match turn back after a moment.
  const pending = game.open.length === 2;
  const openKey = game.open.join(",");
  useEffect(() => {
    if (!pending) return;
    const timer = setTimeout(() => setData((d) => (validPairs(d.game) ? { ...d, game: pairsHide(d.game) } : d)), 950);
    return () => clearTimeout(timer);
  }, [pending, openKey, setData]);

  const flip = (index: number) => {
    if (pairsFlip(game, index, Date.now()) === game) return;
    // From what is kept right now (two quick clicks never undo each other).
    let heard = null as SoundName | null;
    let solved: number | null = null;
    setData((d) => {
      const now = validPairs(d.game) ? d.game : fresh;
      const next = pairsFlip(now, index, Date.now());
      if (next === now) return d;
      const won = next.done && !now.done;
      heard = won ? "win" : next.found.length > now.found.length ? "match" : "flip";
      if (won) solved = next.moves;
      const top = bestOf(d.best);
      const score = { moves: next.moves, ms: next.ms };
      return { ...d, game: next, best: won && better(score, top) ? score : top, wins: count(d.wins) + (won ? 1 : 0), weeks: won ? bestOfWeek(d.weeks, new Date(), next.moves, true) : d.weeks };
    });
    if (heard) sound(heard, on);
    if (solved !== null) daily.report({ kind: "pairs", moves: solved });
  };
  const deal = () => setData((d) => ({ ...d, game: pairsGame() }));
  const isBest = game.done && best !== null && best.moves === game.moves && best.ms === game.ms;
  const dealt = game.deck.join(".");

  return (
    <div className="nova-w-card nova-w-pairs-card">
      <CardHead icon={Shapes} title="Memory">
        <span className="nova-w-pairs-stats">
          {game.moves} {game.moves === 1 ? "Zug" : "Züge"} · {formatSpan(time)}
        </span>
        <button type="button" className="nova-w-icon-btn" aria-label="Neu mischen" title="Neu mischen" onClick={deal}>
          <Shuffle size={13} />
        </button>
        <SoundToggle muted={data.muted} onToggle={() => setData((d) => ({ ...d, muted: !d.muted }))} />
      </CardHead>
      <div className="nova-w-pairs-grid" data-done={game.done || undefined}>
        {game.deck.map((face, i) => {
          const found = game.found.includes(i);
          const up = found || game.open.includes(i);
          const { icon: Icon, color } = PAIR_FACES[face] ?? PAIR_FACES[0]!;
          return (
            <button
              key={`${dealt}-${i}`}
              type="button"
              className="nova-w-pairs-slot"
              data-up={up || undefined}
              data-found={found || undefined}
              data-wrong={(pending && game.open.includes(i)) || undefined}
              aria-label={up ? `Karte ${i + 1}, aufgedeckt` : `Karte ${i + 1}`}
              style={{ "--face": color, "--i": i } as CSSProperties}
              onClick={() => flip(i)}
            >
              <span className="nova-w-pairs-inner">
                <span className="nova-w-pairs-back">
                  <NovaGlyph size={17} />
                </span>
                <span className="nova-w-pairs-face">
                  <Icon size={24} strokeWidth={2.2} />
                </span>
              </span>
            </button>
          );
        })}
        {game.done && (
          <div className="nova-w-pairs-win">
            <Confetti className="nova-w-pairs-confetti" pieces={16} />
            <Trophy size={28} className="nova-w-pairs-trophy" />
            <b>Geschafft!</b>
            <span>
              {game.moves} Züge · {formatSpan(game.ms)}
            </span>
            {isBest && <em>Neuer Bestwert!</em>}
            <Btn tone="primary" onClick={deal}>
              <Shuffle size={14} /> Nochmal
            </Btn>
          </div>
        )}
      </div>
      <GameExtras kind="pairs" daily={daily} weeks={{ values: data.weeks, unit: "Züge", lower: true, best: best?.moves ?? null }} hint="Finde alle acht Paare – mit möglichst wenigen Zügen." />
    </div>
  );
}

export const pairsWidget = defineWidget<Record<string, unknown>>({
  kind: "pairs",
  name: "Memory",
  description: "Acht Paare, sechzehn Karten: Wie wenige Züge brauchst du?",
  category: "games",
  icon: Shapes,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "memory paare karten gedächtnis merken spiel",
  cardWidth: 290,
  Tile: PairsTile,
  Card: PairsCard,
});

// ---------------------------------------------------------------------------
// Drei in einer Reihe: against NOVA
// ---------------------------------------------------------------------------

export type Mark = "X" | "O";
export type TttBoard = (Mark | null)[];
export type TttLevel = "easy" | "hard";
export const TTT_LINES: readonly (readonly [number, number, number])[] = [
  [0, 1, 2],
  [3, 4, 5],
  [6, 7, 8],
  [0, 3, 6],
  [1, 4, 7],
  [2, 5, 8],
  [0, 4, 8],
  [2, 4, 6],
];
const EMPTY_BOARD: TttBoard = Array<Mark | null>(9).fill(null);
const otherMark = (mark: Mark): Mark => (mark === "X" ? "O" : "X");

export function tttWinner(board: readonly (Mark | null)[]): { mark: Mark; line: readonly [number, number, number] } | null {
  for (const line of TTT_LINES) {
    const [a, b, c] = line;
    const mark = board[a];
    if (mark && mark === board[b] && mark === board[c]) return { mark, line };
  }
  return null;
}

const tttMemo = new Map<string, number>();

/** How good the board is for `turn`, who moves next: a win soon is worth most, a loss late least bad. */
function negamax(board: (Mark | null)[], turn: Mark): number {
  const key = board.map((c) => c ?? "-").join("") + turn;
  const known = tttMemo.get(key);
  if (known !== undefined) return known;
  const won = tttWinner(board);
  const empty = board.filter((c) => c === null).length;
  let value: number;
  if (won) value = won.mark === turn ? 1 + empty : -(1 + empty);
  else if (empty === 0) value = 0;
  else {
    value = -Infinity;
    for (let i = 0; i < 9; i++) {
      if (board[i] !== null) continue;
      board[i] = turn;
      value = Math.max(value, -negamax(board, otherMark(turn)));
      board[i] = null;
    }
  }
  tttMemo.set(key, value);
  return value;
}

/** The best field for `me` (minimax); among equal ones the first, or one by chance. −1: none left. */
export function tttBest(board: readonly (Mark | null)[], me: Mark, rand?: Rand): number {
  const work = [...board];
  let top = -Infinity;
  let moves: number[] = [];
  for (let i = 0; i < 9; i++) {
    if (work[i] !== null) continue;
    work[i] = me;
    const value = -negamax(work, otherMark(me));
    work[i] = null;
    if (value > top) {
      top = value;
      moves = [i];
    } else if (value === top) moves.push(i);
  }
  if (!moves.length) return -1;
  return rand ? moves[Math.floor(rand() * moves.length)]! : moves[0]!;
}

/** NOVA's move: "Unschlagbar" always the best one; "Einfach" now and then just any. */
export function tttMove(board: readonly (Mark | null)[], me: Mark, level: TttLevel, rand: Rand = Math.random): number {
  const free = board.flatMap((c, i) => (c === null ? [i] : []));
  if (!free.length) return -1;
  if (level === "easy" && rand() < 0.4) return free[Math.floor(rand() * free.length)]!;
  return tttBest(board, me, rand);
}

/** Who moves: the starter, when both have as many marks. */
export const tttTurn = (board: readonly (Mark | null)[], starter: Mark): Mark => (board.filter(Boolean).length % 2 === 0 ? starter : otherMark(starter));

interface TttTally {
  won: number;
  draw: number;
  lost: number;
}
interface TttData {
  level: TttLevel;
  board: TttBoard;
  starter: Mark;
  tally: Record<TttLevel, TttTally>;
  muted?: boolean;
  /** Wins per ISO week. */
  weeks?: Record<string, number>;
}
const TTT_DATA: TttData = { level: "easy", board: EMPTY_BOARD, starter: "X", tally: { easy: { won: 0, draw: 0, lost: 0 }, hard: { won: 0, draw: 0, lost: 0 } } };
const cleanBoard = (board: unknown): TttBoard => (Array.isArray(board) && board.length === 9 && board.every((c) => c === null || c === "X" || c === "O") ? (board as TttBoard) : EMPTY_BOARD);
const levelOf = (data: TttData): TttLevel => (data.level === "hard" ? "hard" : "easy");
function tallyOf(data: TttData, level: TttLevel): TttTally {
  const t = (data.tally && typeof data.tally === "object" ? data.tally[level] : undefined) as Partial<TttTally> | undefined;
  return { won: count(t?.won), draw: count(t?.draw), lost: count(t?.lost) };
}

/** A mark set; the round's end goes into the tally of its level. */
function tttPlace(data: TttData, index: number, mark: Mark): TttData {
  const board = cleanBoard(data.board);
  if (index < 0 || index > 8 || board[index] || tttWinner(board) || board.every(Boolean)) return data;
  const next = [...board];
  next[index] = mark;
  const won = tttWinner(next);
  if (!won && !next.every(Boolean)) return { ...data, board: next };
  const level = levelOf(data);
  const before = tallyOf(data, level);
  const tally: Record<TttLevel, TttTally> = { easy: tallyOf(data, "easy"), hard: tallyOf(data, "hard") };
  tally[level] = { won: before.won + (won?.mark === "X" ? 1 : 0), draw: before.draw + (won ? 0 : 1), lost: before.lost + (won?.mark === "O" ? 1 : 0) };
  return { ...data, board: next, tally, weeks: won?.mark === "X" ? addToWeek(data.weeks, new Date()) : data.weeks };
}

const TTT_CELL = 54;
const TTT_GAP = 6;
const TTT_SIZE = TTT_CELL * 3 + TTT_GAP * 2;
const tttCenter = (index: number) => ({ x: (index % 3) * (TTT_CELL + TTT_GAP) + TTT_CELL / 2, y: Math.floor(index / 3) * (TTT_CELL + TTT_GAP) + TTT_CELL / 2 });

function XMark() {
  return (
    <svg className="nova-w-tictactoe-x" viewBox="0 0 40 40" aria-hidden>
      <path pathLength={1} d="M11 11L29 29" />
      <path pathLength={1} d="M29 11L11 29" />
    </svg>
  );
}
function OMark() {
  return (
    <svg className="nova-w-tictactoe-o" viewBox="0 0 40 40" aria-hidden>
      <circle pathLength={1} cx="20" cy="20" r="10.5" />
    </svg>
  );
}

function TttTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useGameData(widget.id, TTT_DATA, preview);
  useDailyPreload(preview);
  const tally = tallyOf(data, levelOf(data));
  return (
    <TileBox className="nova-w-tictactoe">
      <svg className="nova-w-tictactoe-glyph" viewBox="0 0 30 30" aria-hidden>
        <path className="nova-w-tictactoe-glyph-grid" d="M10.5 3.5v23M19.5 3.5v23M3.5 10.5h23M3.5 19.5h23" />
        <path className="nova-w-tictactoe-glyph-x" d="M4.6 4.6l3.8 3.8M8.4 4.6l-3.8 3.8M21.6 21.6l3.8 3.8M25.4 21.6l-3.8 3.8" />
        <circle className="nova-w-tictactoe-glyph-o" cx="15" cy="15" r="2.3" />
        <circle className="nova-w-tictactoe-glyph-o" cx="23.5" cy="6.5" r="2.3" />
      </svg>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">
            {tally.won} : {tally.lost}
          </b>
          <span className="nova-w-small">Du : NOVA</span>
        </span>
      )}
    </TileBox>
  );
}

function TttCard({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useGameData(widget.id, TTT_DATA, preview);
  const daily = useDaily("tictactoe", widget.id, preview);
  const reportRef = useRef(daily.report);
  reportRef.current = daily.report;
  const board = cleanBoard(data.board);
  const starter: Mark = data.starter === "O" ? "O" : "X";
  const level = levelOf(data);
  const won = tttWinner(board);
  const full = board.every(Boolean);
  const over = Boolean(won) || full;
  const turn = tttTurn(board, starter);
  const tally = tallyOf(data, level);
  const on = !preview && !data.muted;
  const loud = useRef(on);
  loud.current = on;
  const boardKey = board.map((c) => c ?? "-").join("");

  // NOVA's move, after a moment of thought.
  useEffect(() => {
    if (over || turn !== "O") return;
    const timer = setTimeout(
      () => {
        let heard = null as SoundName | null;
        let level: TttLevel = "easy";
        setData((now) => {
          const base = { ...now, board: cleanBoard(now.board) };
          if (tttTurn(base.board, now.starter === "O" ? "O" : "X") !== "O") return now;
          const next = tttPlace(base, tttMove(base.board, "O", levelOf(base)), "O");
          if (next === base) return now;
          heard = tttWinner(next.board) ? "lose" : next.board.every(Boolean) ? "draw" : "place";
          level = levelOf(base);
          return next;
        });
        if (heard) sound(heard, loud.current);
        if (heard === "draw" || heard === "lose") reportRef.current({ kind: "tictactoe", outcome: heard === "draw" ? "draw" : "lost", level });
      },
      420 + Math.random() * 380,
    );
    return () => clearTimeout(timer);
  }, [boardKey, over, turn, setData]);

  const nextRound = () => setData((now) => ({ ...now, board: EMPTY_BOARD, starter: otherMark(now.starter === "O" ? "O" : "X") }));
  const play = (index: number) => {
    if (over) return nextRound();
    if (turn !== "X" || board[index]) return;
    // From what is kept right now (a quick second click can't set a second mark).
    let heard = null as SoundName | null;
    setData((now) => {
      const base = { ...now, board: cleanBoard(now.board) };
      if (tttTurn(base.board, now.starter === "O" ? "O" : "X") !== "X") return now;
      const next = tttPlace(base, index, "X");
      if (next === base) return now;
      heard = tttWinner(next.board) ? "win" : next.board.every(Boolean) ? "draw" : "place";
      return next;
    });
    if (heard) sound(heard, on);
    if (heard === "win" || heard === "draw") daily.report({ kind: "tictactoe", outcome: heard === "win" ? "won" : "draw", level });
  };

  const status = won ? (won.mark === "X" ? "Du gewinnst!" : "NOVA gewinnt") : full ? "Unentschieden" : turn === "X" ? (board.some(Boolean) ? "Du bist dran" : "Du fängst an") : "NOVA überlegt …";
  const line = won ? (() => {
    const a = tttCenter(won.line[0]);
    const b = tttCenter(won.line[2]);
    const length = Math.hypot(b.x - a.x, b.y - a.y) || 1;
    const dx = ((b.x - a.x) / length) * 22;
    const dy = ((b.y - a.y) / length) * 22;
    return { x1: a.x - dx, y1: a.y - dy, x2: b.x + dx, y2: b.y + dy };
  })() : null;

  return (
    // Another strength clears the board: during a round the arrow keys only go to it, Enter chooses it.
    <div className="nova-w-card nova-w-tictactoe-card" data-arrows={!over && board.some(Boolean) ? "focus" : undefined}>
      <CardHead icon={Grid3x3} title="Drei in einer Reihe">
        <span className="nova-w-tictactoe-status" data-turn={over ? undefined : turn}>
          {status}
        </span>
        <SoundToggle muted={data.muted} onToggle={() => setData((now) => ({ ...now, muted: !now.muted }))} />
      </CardHead>
      <Chips
        label="Stärke"
        value={level}
        options={[
          { value: "easy", label: "Einfach" },
          { value: "hard", label: "Unschlagbar" },
        ]}
        onChange={(value) => setData((now) => ({ ...now, level: value, board: EMPTY_BOARD }))}
      />
      <div className="nova-w-tictactoe-board" data-over={over || undefined} style={{ "--win": won?.mark === "O" ? "#ff8fb1" : "var(--dock-accent)" } as CSSProperties}>
        {board.map((cell, i) => (
          <button
            key={i}
            type="button"
            className="nova-w-tictactoe-cell"
            data-win={won?.line.includes(i) || undefined}
            data-open={(!over && !cell && turn === "X") || undefined}
            disabled={!over && (cell !== null || turn !== "X")}
            aria-label={cell ? `Feld ${i + 1}: ${cell === "X" ? "du" : "NOVA"}` : `Feld ${i + 1}`}
            onClick={() => play(i)}
          >
            {cell === "X" && <XMark />}
            {cell === "O" && <OMark />}
          </button>
        ))}
        {line && (
          <svg className="nova-w-tictactoe-line" viewBox={`0 0 ${TTT_SIZE} ${TTT_SIZE}`} aria-hidden>
            <line pathLength={1} {...line} />
          </svg>
        )}
        {over && (
          <div className="nova-w-tictactoe-again">
            <Btn tone="primary" onClick={nextRound}>
              <RotateCcw size={14} /> Nochmal
            </Btn>
          </div>
        )}
      </div>
      <div className="nova-w-tictactoe-tally" aria-label="Spielstand">
        <span data-who="you">
          <b key={`w${tally.won}`}>{tally.won}</b>Du
        </span>
        <span data-who="draw">
          <b key={`d${tally.draw}`}>{tally.draw}</b>Remis
        </span>
        <span data-who="nova">
          <b key={`l${tally.lost}`}>{tally.lost}</b>NOVA
        </span>
      </div>
      <GameExtras kind="tictactoe" daily={daily} weeks={{ values: data.weeks, unit: "Siege" }} />
    </div>
  );
}

export const tictactoeWidget = defineWidget<Record<string, unknown>>({
  kind: "tictactoe",
  name: "Drei in einer Reihe",
  description: "Kreuz gegen Kreis gegen NOVA – einfach oder unschlagbar.",
  category: "games",
  icon: Grid3x3,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "tic tac toe kreis kreuz x o drei gewinnt spiel ki",
  cardWidth: 280,
  Tile: TttTile,
  Card: TttCard,
});

// ---------------------------------------------------------------------------
// Kopfrechnen: 60 seconds of mental arithmetic
// ---------------------------------------------------------------------------

export type MathOp = "+" | "−" | "×" | "÷";
export interface MathTask {
  text: string;
  answer: number;
  op: MathOp;
}
type Span = readonly [number, number];
const MATH_LEVELS: readonly { ops: readonly MathOp[]; add: Span; sub: Span; mul: readonly [Span, Span]; div: readonly [Span, Span] }[] = [
  { ops: ["+", "−"], add: [1, 10], sub: [3, 15], mul: [[2, 5], [2, 5]], div: [[2, 5], [2, 5]] },
  { ops: ["+", "−", "×"], add: [4, 30], sub: [10, 40], mul: [[2, 5], [2, 10]], div: [[2, 5], [2, 10]] },
  { ops: ["+", "−", "×", "÷"], add: [10, 60], sub: [20, 80], mul: [[2, 10], [2, 10]], div: [[2, 10], [2, 10]] },
  { ops: ["+", "−", "×", "÷"], add: [20, 120], sub: [30, 150], mul: [[3, 12], [3, 12]], div: [[2, 12], [3, 12]] },
  { ops: ["+", "−", "×", "÷"], add: [50, 300], sub: [80, 400], mul: [[11, 19], [2, 9]], div: [[3, 12], [5, 15]] },
  { ops: ["+", "−", "×", "÷"], add: [100, 999], sub: [150, 999], mul: [[12, 25], [3, 9]], div: [[4, 15], [6, 20]] },
];
export const MATH_TOP_LEVEL = MATH_LEVELS.length;
const MATH_ROUND = 60_000;

/** A task of a level (1–6): whole, never negative results; division always exact. */
export function mathTask(level: number, rand: Rand = Math.random): MathTask {
  const spec = MATH_LEVELS[Math.max(1, Math.min(MATH_TOP_LEVEL, Math.floor(level) || 1)) - 1]!;
  const op = spec.ops[Math.floor(rand() * spec.ops.length)] ?? "+";
  if (op === "+") {
    const a = between(spec.add[0], spec.add[1], rand);
    const b = between(spec.add[0], spec.add[1], rand);
    return { op, text: `${a} + ${b}`, answer: a + b };
  }
  if (op === "−") {
    const a = between(spec.sub[0], spec.sub[1], rand);
    const b = between(1, a - 1, rand);
    return { op, text: `${a} − ${b}`, answer: a - b };
  }
  if (op === "×") {
    const a = between(spec.mul[0][0], spec.mul[0][1], rand);
    const b = between(spec.mul[1][0], spec.mul[1][1], rand);
    return rand() < 0.5 ? { op, text: `${a} × ${b}`, answer: a * b } : { op, text: `${b} × ${a}`, answer: a * b };
  }
  const divisor = between(spec.div[0][0], spec.div[0][1], rand);
  const answer = between(spec.div[1][0], spec.div[1][1], rand);
  return { op, text: `${divisor * answer} ÷ ${divisor}`, answer };
}

/** The level after so many right answers: one up every four. */
export const mathLevel = (correct: number) => Math.min(MATH_TOP_LEVEL, 1 + Math.floor(Math.max(0, correct) / 4));

function nextTask(level: number, last: MathTask | null): MathTask {
  for (let i = 0; i < 6; i++) {
    const task = mathTask(level);
    if (task.text !== last?.text) return task;
  }
  return mathTask(level);
}

interface MathData {
  best: number;
  bestStreak: number;
  rounds: number;
  muted?: boolean;
  /** The best points per ISO week. */
  weeks?: Record<string, number>;
}
const MATH_DATA: MathData = { best: 0, bestStreak: 0, rounds: 0 };
type MathStatus = "ready" | "playing" | "done";
interface MathPlay {
  endsAt: number;
  task: MathTask;
  entry: string;
  score: number;
  correct: number;
  wrong: number;
  streak: number;
  topStreak: number;
  /** The last answer's flash (a key so it plays again). */
  flash: { key: number; kind: "right" | "wrong"; points: number } | null;
  /** A wrong answer: the right one shows a moment. */
  reveal: boolean;
}
const MATH_KEYS = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "⌫", "0", "✓"] as const;

function MathTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useGameData(widget.id, MATH_DATA, preview);
  useDailyPreload(preview);
  const best = count(data.best);
  return (
    <TileBox className="nova-w-mathquiz">
      <span className="nova-w-mathquiz-tile" data-size={size}>
        <span className="nova-w-mathquiz-glyph" aria-hidden>
          <i>+</i>
          <i>×</i>
          <i>−</i>
          <i>÷</i>
        </span>
        {size === "s" && best > 0 && <b className="nova-w-mathquiz-tile-best">{best}</b>}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{best || "–"}</b>
          <span className="nova-w-small">Rekord</span>
        </span>
      )}
    </TileBox>
  );
}

function MathCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useGameData(widget.id, MATH_DATA, preview);
  const daily = useDaily("mathquiz", widget.id, preview);
  const [status, setStatus] = useState<MathStatus>("ready");
  const [play, setPlay] = useState<MathPlay | null>(null);
  const [record, setRecord] = useState(false);
  const now = useNow(100, status === "playing");
  const left = play && status === "playing" ? Math.max(0, play.endsAt - now) : MATH_ROUND;
  const on = !preview && !data.muted;
  const best = count(data.best);
  const reveal = useRef<ReturnType<typeof setTimeout> | null>(null);
  const grab = () => {
    if (!preview) keyboard(true);
  };

  const start = () => {
    grab();
    if (reveal.current) clearTimeout(reveal.current);
    setPlay({ endsAt: Date.now() + MATH_ROUND, task: nextTask(1, null), entry: "", score: 0, correct: 0, wrong: 0, streak: 0, topStreak: 0, flash: null, reveal: false });
    setRecord(false);
    setStatus("playing");
  };
  const finish = (p: MathPlay) => {
    if (reveal.current) clearTimeout(reveal.current);
    setStatus("done");
    setPlay({ ...p, reveal: false, entry: "" });
    const isRecord = p.score > 0 && p.score > best;
    setRecord(isRecord);
    sound(isRecord ? "win" : "draw", on);
    setData((d) => ({ ...d, best: Math.max(count(d.best), p.score), bestStreak: Math.max(count(d.bestStreak), p.topStreak), rounds: count(d.rounds) + 1, weeks: bestOfWeek(d.weeks, new Date(), p.score) }));
    daily.report({ kind: "mathquiz", correct: p.correct });
  };
  const check = (p: MathPlay, entry: string): MathPlay => {
    const key = (p.flash?.key ?? 0) + 1;
    if (Number(entry) === p.task.answer) {
      const streak = p.streak + 1;
      // Harder tasks are worth more; from five in a row everything counts double.
      const points = mathLevel(p.correct) * (streak >= 5 ? 2 : 1);
      const correct = p.correct + 1;
      sound("right", on);
      // The day's challenge counts the moment it is reached.
      daily.report({ kind: "mathquiz", correct });
      return { ...p, entry: "", score: p.score + points, correct, streak, topStreak: Math.max(p.topStreak, streak), task: nextTask(mathLevel(correct), p.task), flash: { key, kind: "right", points } };
    }
    sound("wrong", on);
    if (reveal.current) clearTimeout(reveal.current);
    reveal.current = setTimeout(() => setPlay((q) => (q ? { ...q, reveal: false, entry: "", task: nextTask(mathLevel(q.correct), q.task) } : q)), 750);
    return { ...p, entry, streak: 0, wrong: p.wrong + 1, reveal: true, flash: { key, kind: "wrong", points: 0 } };
  };
  const press = (key: string) => {
    const p = play;
    if (status !== "playing" || !p || p.reveal) return;
    if (key === "⌫") return setPlay({ ...p, entry: p.entry.slice(0, -1) });
    if (key === "✓") {
      if (p.entry) setPlay(check(p, p.entry));
      return;
    }
    if (!/^[0-9]$/.test(key)) return;
    const entry = (p.entry + key).replace(/^0+(?=\d)/, "").slice(0, 4);
    // As soon as it has as many digits as the answer, it counts.
    setPlay(entry.length >= String(p.task.answer).length ? check(p, entry) : { ...p, entry });
  };

  const live = useRef({ press, finish, status, play });
  live.current = { press, finish, status, play };
  const keep = useRef(setData);
  keep.current = setData;

  useEffect(() => {
    if (status === "playing" && play && left <= 0) live.current.finish(play);
  }, [status, left, play]);
  useEffect(() => {
    if (preview || status !== "playing") return;
    const onKey = (event: KeyboardEvent) => {
      const key = gameKey(event);
      if (!key) return;
      const mapped = /^[0-9]$/.test(key) ? key : key === "Backspace" ? "⌫" : key === "Enter" && !onButton(event) ? "✓" : null;
      if (!mapped) return;
      event.preventDefault();
      live.current.press(mapped);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [preview, status]);
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );
  useEffect(
    () => () => {
      if (reveal.current) clearTimeout(reveal.current);
      // Closed mid-round: a new best still counts.
      const { status: at, play: p } = live.current;
      if (at === "playing" && p && p.score > 0) keep.current((d) => ({ ...d, best: Math.max(count(d.best), p.score), bestStreak: Math.max(count(d.bestStreak), p.topStreak), weeks: bestOfWeek(d.weeks, new Date(), p.score) }));
    },
    [],
  );

  const level = play ? mathLevel(play.correct) : 1;
  return (
    <div className="nova-w-card nova-w-mathquiz-card" onPointerDown={status === "playing" ? grab : undefined}>
      <CardHead icon={Brain} title="Kopfrechnen">
        <span className="nova-w-mathquiz-best">
          <Trophy size={12} /> {best}
        </span>
        <SoundToggle muted={data.muted} onToggle={() => setData((d) => ({ ...d, muted: !d.muted }))} />
      </CardHead>
      {status === "playing" && play ? (
        <>
          <div className="nova-w-mathquiz-top">
            <Ring value={left / MATH_ROUND} size={3} width={3.4} color={left < 10_000 ? "#fb7185" : "var(--dock-accent)"}>
              <b className="nova-w-mathquiz-secs">{Math.ceil(left / 1000)}</b>
            </Ring>
            <span className="nova-w-mathquiz-info">
              <span className="nova-w-mathquiz-level">
                Stufe {level}
                {play.streak >= 5 && <em>×2</em>}
              </span>
              <span className="nova-w-mathquiz-streak" data-hot={play.streak >= 5 || undefined}>
                <Flame size={13} /> Serie {play.streak}
              </span>
            </span>
            <span className="nova-w-mathquiz-score">
              <b>{play.score}</b>
              <span>Punkte</span>
              {play.flash?.kind === "right" && (
                <i key={play.flash.key} className="nova-w-mathquiz-gain">
                  +{play.flash.points}
                </i>
              )}
            </span>
          </div>
          <div className="nova-w-mathquiz-screen" data-reveal={play.reveal || undefined} aria-live="polite">
            <span className="nova-w-mathquiz-task" key={`${play.task.text}-${play.correct + play.wrong}`}>
              {play.task.text} =
            </span>
            <span className="nova-w-mathquiz-entry" data-empty={(!play.entry && !play.reveal) || undefined}>
              {play.reveal ? play.task.answer : play.entry || "?"}
            </span>
            {play.flash && <span key={play.flash.key} className="nova-w-mathquiz-flash" data-kind={play.flash.kind} aria-hidden />}
          </div>
          <div className="nova-w-mathquiz-pad">
            {MATH_KEYS.map((key) => (
              <button key={key} type="button" data-kind={key === "✓" ? "ok" : key === "⌫" ? "back" : undefined} aria-label={key === "⌫" ? "Löschen" : key === "✓" ? "Prüfen" : key} onMouseDown={(event) => event.preventDefault()} onClick={() => press(key)}>
                {key === "⌫" ? <Delete size={17} /> : key === "✓" ? <Check size={18} strokeWidth={3} /> : key}
              </button>
            ))}
          </div>
        </>
      ) : status === "done" && play ? (
        <div className="nova-w-mathquiz-done">
          <span className="nova-w-mathquiz-label">Zeit um!</span>
          <b className="nova-w-mathquiz-final">{play.score}</b>
          <span className="nova-w-mathquiz-unit">Punkte</span>
          {record && (
            <em className="nova-w-mathquiz-record">
              <Trophy size={13} /> Neuer Rekord!
            </em>
          )}
          {record && <Confetti className="nova-w-mathquiz-confetti" />}
          <div className="nova-w-mathquiz-stats">
            <span>
              <b>{play.correct}</b> richtig
            </span>
            <span>
              <b>{play.wrong}</b> daneben
            </span>
            <span>
              <b>{play.topStreak}</b> beste Serie
            </span>
          </div>
          <Btn tone="primary" wide onClick={start}>
            <RotateCcw size={14} /> Nochmal
          </Btn>
          <GameExtras kind="mathquiz" daily={daily} compact />
        </div>
      ) : (
        <div className="nova-w-mathquiz-intro">
          <div className="nova-w-mathquiz-float" aria-hidden>
            <span>7 × 8</span>
            <span>36 ÷ 4</span>
            <span>45 + 17</span>
            <span>91 − 28</span>
          </div>
          <b>60 Sekunden – so viele Aufgaben wie möglich.</b>
          <span>Jede richtige Antwort macht’s kniffliger. Ab fünf in Folge zählt alles doppelt.</span>
          <Btn tone="primary" wide onClick={start}>
            <Play size={14} fill="currentColor" /> Los geht’s
          </Btn>
          <span className="nova-w-foot">{count(data.rounds) ? `Rekord ${best} · Beste Serie ${count(data.bestStreak)}` : "Tippen geht auch: Ziffern, Enter, Rücktaste."}</span>
          <GameExtras kind="mathquiz" daily={daily} weeks={{ values: data.weeks, unit: "Punkte" }} />
        </div>
      )}
    </div>
  );
}

export const mathquizWidget = defineWidget<Record<string, unknown>>({
  kind: "mathquiz",
  name: "Kopfrechnen",
  description: "60 Sekunden rechnen gegen die Uhr – es wird mit jeder Antwort kniffliger.",
  category: "games",
  icon: Brain,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "mathe rechnen quiz plus minus mal geteilt gehirn training",
  cardWidth: 280,
  Tile: MathTile,
  Card: MathCard,
});

// ---------------------------------------------------------------------------
// Hauptstädte: a quiz around the world
// ---------------------------------------------------------------------------

export type CapitalRegion = "Europa" | "Amerika" | "Asien" | "Afrika" | "Ozeanien";
const CAPITAL_LIST: readonly (readonly [string, string, CapitalRegion])[] = [
  ["Deutschland", "Berlin", "Europa"],
  ["Frankreich", "Paris", "Europa"],
  ["Italien", "Rom", "Europa"],
  ["Spanien", "Madrid", "Europa"],
  ["Portugal", "Lissabon", "Europa"],
  ["Vereinigtes Königreich", "London", "Europa"],
  ["Irland", "Dublin", "Europa"],
  ["Niederlande", "Amsterdam", "Europa"],
  ["Belgien", "Brüssel", "Europa"],
  ["Schweiz", "Bern", "Europa"],
  ["Österreich", "Wien", "Europa"],
  ["Liechtenstein", "Vaduz", "Europa"],
  ["Polen", "Warschau", "Europa"],
  ["Tschechien", "Prag", "Europa"],
  ["Slowakei", "Bratislava", "Europa"],
  ["Ungarn", "Budapest", "Europa"],
  ["Rumänien", "Bukarest", "Europa"],
  ["Bulgarien", "Sofia", "Europa"],
  ["Griechenland", "Athen", "Europa"],
  ["Kroatien", "Zagreb", "Europa"],
  ["Slowenien", "Ljubljana", "Europa"],
  ["Serbien", "Belgrad", "Europa"],
  ["Bosnien und Herzegowina", "Sarajevo", "Europa"],
  ["Montenegro", "Podgorica", "Europa"],
  ["Albanien", "Tirana", "Europa"],
  ["Nordmazedonien", "Skopje", "Europa"],
  ["Dänemark", "Kopenhagen", "Europa"],
  ["Schweden", "Stockholm", "Europa"],
  ["Norwegen", "Oslo", "Europa"],
  ["Finnland", "Helsinki", "Europa"],
  ["Island", "Reykjavík", "Europa"],
  ["Estland", "Tallinn", "Europa"],
  ["Lettland", "Riga", "Europa"],
  ["Litauen", "Vilnius", "Europa"],
  ["Belarus", "Minsk", "Europa"],
  ["Russland", "Moskau", "Europa"],
  ["Türkei", "Ankara", "Europa"],
  ["Malta", "Valletta", "Europa"],
  ["Zypern", "Nikosia", "Europa"],
  ["Vereinigte Staaten", "Washington, D.C.", "Amerika"],
  ["Kanada", "Ottawa", "Amerika"],
  ["Mexiko", "Mexiko-Stadt", "Amerika"],
  ["Kuba", "Havanna", "Amerika"],
  ["Jamaika", "Kingston", "Amerika"],
  ["Dominikanische Republik", "Santo Domingo", "Amerika"],
  ["Costa Rica", "San José", "Amerika"],
  ["Panama", "Panama-Stadt", "Amerika"],
  ["Kolumbien", "Bogotá", "Amerika"],
  ["Venezuela", "Caracas", "Amerika"],
  ["Ecuador", "Quito", "Amerika"],
  ["Peru", "Lima", "Amerika"],
  ["Brasilien", "Brasília", "Amerika"],
  ["Argentinien", "Buenos Aires", "Amerika"],
  ["Chile", "Santiago de Chile", "Amerika"],
  ["Uruguay", "Montevideo", "Amerika"],
  ["Paraguay", "Asunción", "Amerika"],
  ["China", "Peking", "Asien"],
  ["Japan", "Tokio", "Asien"],
  ["Südkorea", "Seoul", "Asien"],
  ["Nordkorea", "Pjöngjang", "Asien"],
  ["Mongolei", "Ulaanbaatar", "Asien"],
  ["Indien", "Neu-Delhi", "Asien"],
  ["Pakistan", "Islamabad", "Asien"],
  ["Bangladesch", "Dhaka", "Asien"],
  ["Nepal", "Kathmandu", "Asien"],
  ["Thailand", "Bangkok", "Asien"],
  ["Vietnam", "Hanoi", "Asien"],
  ["Kambodscha", "Phnom Penh", "Asien"],
  ["Laos", "Vientiane", "Asien"],
  ["Malaysia", "Kuala Lumpur", "Asien"],
  ["Philippinen", "Manila", "Asien"],
  ["Afghanistan", "Kabul", "Asien"],
  ["Iran", "Teheran", "Asien"],
  ["Irak", "Bagdad", "Asien"],
  ["Syrien", "Damaskus", "Asien"],
  ["Jordanien", "Amman", "Asien"],
  ["Libanon", "Beirut", "Asien"],
  ["Saudi-Arabien", "Riad", "Asien"],
  ["Katar", "Doha", "Asien"],
  ["Vereinigte Arabische Emirate", "Abu Dhabi", "Asien"],
  ["Oman", "Maskat", "Asien"],
  ["Kasachstan", "Astana", "Asien"],
  ["Usbekistan", "Taschkent", "Asien"],
  ["Ägypten", "Kairo", "Afrika"],
  ["Marokko", "Rabat", "Afrika"],
  ["Algerien", "Algier", "Afrika"],
  ["Tunesien", "Tunis", "Afrika"],
  ["Libyen", "Tripolis", "Afrika"],
  ["Senegal", "Dakar", "Afrika"],
  ["Mali", "Bamako", "Afrika"],
  ["Ghana", "Accra", "Afrika"],
  ["Nigeria", "Abuja", "Afrika"],
  ["Kamerun", "Yaoundé", "Afrika"],
  ["Äthiopien", "Addis Abeba", "Afrika"],
  ["Kenia", "Nairobi", "Afrika"],
  ["Uganda", "Kampala", "Afrika"],
  ["Ruanda", "Kigali", "Afrika"],
  ["Angola", "Luanda", "Afrika"],
  ["Simbabwe", "Harare", "Afrika"],
  ["Mosambik", "Maputo", "Afrika"],
  ["Namibia", "Windhoek", "Afrika"],
  ["Madagaskar", "Antananarivo", "Afrika"],
  ["Australien", "Canberra", "Ozeanien"],
  ["Neuseeland", "Wellington", "Ozeanien"],
  ["Fidschi", "Suva", "Ozeanien"],
  ["Papua-Neuguinea", "Port Moresby", "Ozeanien"],
];
export const CAPITALS: readonly { country: string; capital: string; region: CapitalRegion }[] = CAPITAL_LIST.map(([country, capital, region]) => ({ country, capital, region }));
export const CAPITALS_PER_ROUND = 10;

export interface CapitalQuestion {
  country: string;
  capital: string;
  region: string;
  /** Four cities: the right one and three of the same part of the world (as far as there are). */
  options: string[];
}

/** A round: different countries, each with its capital among three others, all shuffled. */
export function capitalRound(rand: Rand = Math.random, size = CAPITALS_PER_ROUND): CapitalQuestion[] {
  const picks = shuffled(CAPITALS, rand).slice(0, size);
  return picks.map((entry) => {
    const near = shuffled(
      CAPITALS.filter((c) => c.region === entry.region && c.capital !== entry.capital),
      rand,
    );
    const far = shuffled(
      CAPITALS.filter((c) => c.region !== entry.region),
      rand,
    );
    const wrong: string[] = [];
    for (const c of [...near, ...far]) {
      if (wrong.length === 3) break;
      if (c.capital !== entry.capital && !wrong.includes(c.capital)) wrong.push(c.capital);
    }
    return { country: entry.country, capital: entry.capital, region: entry.region, options: shuffled([entry.capital, ...wrong], rand) };
  });
}

interface CapitalsRound {
  questions: CapitalQuestion[];
  answers: string[];
}
interface CapitalsData {
  best: number | null;
  rounds: number;
  round: CapitalsRound | null;
  muted?: boolean;
  /** The best score per ISO week. */
  weeks?: Record<string, number>;
}
const CAPITALS_DATA: CapitalsData = { best: null, rounds: 0, round: null };
const PRAISE = ["Richtig!", "Genau!", "Stimmt!", "Super!", "Klasse!"];

function validRound(round: unknown): CapitalsRound | null {
  if (!round || typeof round !== "object") return null;
  const r = round as Partial<CapitalsRound>;
  if (!Array.isArray(r.questions) || !r.questions.length || !Array.isArray(r.answers)) return null;
  const fine = r.questions.every((q) => q && typeof q.country === "string" && typeof q.capital === "string" && Array.isArray(q.options) && q.options.every((o) => typeof o === "string"));
  return fine && r.answers.every((a) => typeof a === "string") ? (r as CapitalsRound) : null;
}
const scoreOf = (round: CapitalsRound) => round.answers.filter((a, i) => a === round.questions[i]?.capital).length;

function verdict(score: number, total: number): string {
  if (score === total) return "Perfekt – du kennst die Welt!";
  if (score >= total * 0.8) return "Stark! Fast alles gewusst.";
  if (score >= total * 0.5) return "Gut gemacht – da geht noch was.";
  return "Die Welt ist groß. Nächste Runde?";
}

function CapitalsTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useGameData(widget.id, CAPITALS_DATA, preview);
  useDailyPreload(preview);
  const best = typeof data.best === "number" ? data.best : null;
  return (
    <TileBox className="nova-w-capitals">
      <span className="nova-w-capitals-tile" data-size={size}>
        <Earth className="nova-w-capitals-earth" size="2.1em" strokeWidth={1.7} />
        {size === "s" && best !== null && (
          <b className="nova-w-capitals-tile-best">
            {best}/{CAPITALS_PER_ROUND}
          </b>
        )}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{best !== null ? `${best}/${CAPITALS_PER_ROUND}` : "Quiz"}</b>
          <span className="nova-w-small">{best !== null ? "Bestwert" : "Hauptstädte"}</span>
        </span>
      )}
    </TileBox>
  );
}

function CapitalsCard({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useGameData(widget.id, CAPITALS_DATA, preview);
  const daily = useDaily("capitals", widget.id, preview);
  const round = validRound(data.round);
  const [shown, setShown] = useState(0);
  const [record, setRecord] = useState(false);
  const on = !preview && !data.muted;
  const total = round?.questions.length ?? CAPITALS_PER_ROUND;
  const answered = round?.answers.length ?? 0;
  // Where it is: the question shown, never behind the last one answered (a round kept from before).
  const at = round ? Math.min(total, Math.max(shown, answered - 1)) : 0;
  const question = round?.questions[at];
  const picked = round?.answers[at];
  const revealing = picked !== undefined && at < total;

  // After an answer the next question comes on its own (a wrong one shows the right city longer).
  useEffect(() => {
    if (!revealing || !question) return;
    const timer = setTimeout(() => setShown(at + 1), picked === question.capital ? 1000 : 1800);
    return () => clearTimeout(timer);
  }, [revealing, at, picked, question]);

  const begin = () => {
    setData((d) => ({ ...d, round: { questions: capitalRound(), answers: [] } }));
    setShown(0);
    setRecord(false);
  };
  const pick = (option: string) => {
    if (!round || !question) return;
    if (revealing) return setShown(at + 1);
    if (answered !== at) return;
    const right = option === question.capital;
    const answers = [...round.answers, option];
    const done = answers.length === total;
    const score = scoreOf({ ...round, answers });
    sound(done && score >= total * 0.8 ? "win" : right ? "right" : "wrong", on);
    if (done) setRecord(score > 0 && score > (typeof data.best === "number" ? data.best : 0));
    setData((d) => ({ ...d, round: { ...round, answers }, ...(done ? { best: Math.max(typeof d.best === "number" ? d.best : 0, score), rounds: count(d.rounds) + 1, weeks: bestOfWeek(d.weeks, new Date(), score) } : {}) }));
    if (done) daily.report({ kind: "capitals", score });
  };

  const best = typeof data.best === "number" ? data.best : null;
  let body;
  if (!round) {
    body = (
      <div className="nova-w-capitals-intro">
        <span className="nova-w-capitals-globe" aria-hidden>
          <Earth size={50} strokeWidth={1.5} />
        </span>
        <b>Wie gut kennst du die Welt?</b>
        <span>
          {CAPITALS_PER_ROUND} Länder, je vier Städte zur Wahl – {CAPITALS.length} Länder sind im Spiel.
        </span>
        <Btn tone="primary" wide onClick={begin}>
          <Play size={14} fill="currentColor" /> Los geht’s
        </Btn>
        <GameExtras kind="capitals" daily={daily} weeks={{ values: data.weeks, unit: `von ${CAPITALS_PER_ROUND}`, best }} />
      </div>
    );
  } else if (at >= total || !question) {
    const score = scoreOf(round);
    const mistakes = round.questions.filter((q, i) => round.answers[i] !== q.capital);
    body = (
      <div className="nova-w-capitals-result">
        <Ring value={score / total} size={6.6} width={2.8} color={score >= total * 0.8 ? "#4ade80" : score >= total * 0.5 ? "var(--dock-accent)" : "#fb923c"}>
          <b className="nova-w-capitals-score">
            {score}
            <small>/{total}</small>
          </b>
        </Ring>
        <b className="nova-w-capitals-verdict">{verdict(score, total)}</b>
        {record && <em className="nova-w-capitals-record">Neuer Bestwert!</em>}
        {record && score >= total * 0.8 && <Confetti className="nova-w-capitals-confetti" />}
        {mistakes.length > 0 && (
          <ul className="nova-w-capitals-learn" aria-label="Zum Merken">
            {mistakes.slice(0, 3).map((q) => (
              <li key={q.country}>
                <span>{q.country}</span>
                <b>{q.capital}</b>
              </li>
            ))}
          </ul>
        )}
        <Btn tone="primary" wide onClick={begin}>
          <RotateCcw size={14} /> Neue Runde
        </Btn>
        <GameExtras kind="capitals" daily={daily} compact />
      </div>
    );
  } else {
    const right = scoreOf({ ...round, answers: round.answers.slice(0, at) });
    body = (
      <>
        <div className="nova-w-capitals-dots" role="progressbar" aria-label={`Frage ${at + 1} von ${total}`} aria-valuemin={0} aria-valuemax={total} aria-valuenow={at + 1}>
          {round.questions.map((q, i) => (
            <i key={i} data-state={i < answered && (i < at || revealing) ? (round.answers[i] === q.capital ? "right" : "wrong") : i === at ? "now" : undefined} />
          ))}
        </div>
        <div className="nova-w-capitals-question" key={at}>
          <span>Die Hauptstadt von</span>
          <b>{question.country}</b>
          <em>{question.region}</em>
        </div>
        <div className="nova-w-capitals-options">
          {question.options.map((option) => {
            const state = picked === undefined ? undefined : option === question.capital ? "right" : option === picked ? "wrong" : "off";
            return (
              <button key={option} type="button" data-state={state} onClick={() => pick(option)}>
                <span>{option}</span>
                {state === "right" && <Check size={14} strokeWidth={3} />}
                {state === "wrong" && <X size={14} strokeWidth={3} />}
              </button>
            );
          })}
        </div>
        <p className="nova-w-foot nova-w-capitals-foot" data-state={picked === undefined ? undefined : picked === question.capital ? "right" : "wrong"}>
          {picked === undefined ? `${right} von ${at} richtig${best !== null ? ` · Bestwert ${best}/${total}` : ""}` : picked === question.capital ? PRAISE[at % PRAISE.length] : `Richtig wäre ${question.capital}.`}
        </p>
      </>
    );
  }

  return (
    <div className="nova-w-card nova-w-capitals-card">
      <CardHead icon={Earth} title="Hauptstädte">
        {round && at < total && (
          <span className="nova-w-capitals-count">
            {Math.min(at + 1, total)}/{total}
          </span>
        )}
        <SoundToggle muted={data.muted} onToggle={() => setData((d) => ({ ...d, muted: !d.muted }))} />
      </CardHead>
      {body}
    </div>
  );
}

export const capitalsWidget = defineWidget<Record<string, unknown>>({
  kind: "capitals",
  name: "Hauptstädte",
  description: "Zehn Länder, vier Städte: Weißt du, wo regiert wird?",
  category: "games",
  icon: Earth,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "quiz geografie länder erdkunde welt hauptstadt wissen",
  cardWidth: 300,
  Tile: CapitalsTile,
  Card: CapitalsCard,
});

// ---------------------------------------------------------------------------
// Orakel: a crystal ball for yes-or-no questions
// ---------------------------------------------------------------------------

export type OracleMood = "yes" | "maybe" | "no";
export const ORACLE_ANSWERS: readonly { text: string; mood: OracleMood }[] = [
  { text: "Die Sterne nicken.", mood: "yes" },
  { text: "Ja – und zwar mit Glitzer.", mood: "yes" },
  { text: "Alles in mir leuchtet grün.", mood: "yes" },
  { text: "Mach es. Du wirst lächeln.", mood: "yes" },
  { text: "Das Universum hat längst zugesagt.", mood: "yes" },
  { text: "Dein Bauch weiß es schon: ja.", mood: "yes" },
  { text: "Ja, wenn du heute mutig bist.", mood: "yes" },
  { text: "Der Nebel ist heute schüchtern.", mood: "maybe" },
  { text: "Die Antwort trägt noch Schlafanzug.", mood: "maybe" },
  { text: "Halb ja, halb Abenteuer.", mood: "maybe" },
  { text: "Erst ein Glas Wasser, dann nochmal.", mood: "maybe" },
  { text: "Das liegt ganz in deiner Hand.", mood: "maybe" },
  { text: "Die Kugel zwinkert nur.", mood: "maybe" },
  { text: "Schlaf eine Nacht drüber.", mood: "maybe" },
  { text: "Nur, wenn du dabei tanzt.", mood: "maybe" },
  { text: "Heute lieber nicht.", mood: "no" },
  { text: "Die Sterne schütteln den Kopf.", mood: "no" },
  { text: "Nein – aber nett, dass du fragst.", mood: "no" },
  { text: "Sogar der Nebel sagt nein.", mood: "no" },
  { text: "Spar dir die Kraft für Schöneres.", mood: "no" },
  { text: "Eher nicht. Plan B klingt besser.", mood: "no" },
];

/** The answer to a question: the same question on the same day always gets the same one (an
 * oracle keeps its word); without a question, any – but not the last one again. */
export function oracleIndex(question: string, day: string, rand: Rand = Math.random, last: number | null = null): number {
  const n = ORACLE_ANSWERS.length;
  const words = question
    .trim()
    .toLowerCase()
    .replace(/\s+/g, " ")
    .replace(/[?!.…\s]+$/, "");
  if (words) {
    let hash = 2166136261;
    for (const ch of `${day}|${words}`) {
      hash ^= ch.codePointAt(0)!;
      hash = Math.imul(hash, 16777619);
    }
    return (hash >>> 0) % n;
  }
  const pick = Math.floor(rand() * n) % n;
  return pick === last ? (pick + 1 + Math.floor(rand() * (n - 1))) % n : pick;
}

interface OracleData {
  last: number | null;
  asked: number;
  muted?: boolean;
}
const ORACLE_DATA: OracleData = { last: null, asked: 0 };
type OraclePhase = "idle" | "swirl" | "shown";
const answerOf = (index: unknown) => (typeof index === "number" ? ORACLE_ANSWERS[index] : undefined);

function OracleTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useGameData(widget.id, ORACLE_DATA, preview);
  const last = answerOf(data.last);
  return (
    <TileBox className="nova-w-oracle">
      <span className="nova-w-oracle-mini" data-mood={last?.mood} aria-hidden>
        <i />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Orakel</b>
          <span className="nova-w-small">{last ? last.text : "Frag mich etwas"}</span>
        </span>
      )}
    </TileBox>
  );
}

function OracleCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useGameData(widget.id, ORACLE_DATA, preview);
  const [question, setQuestion] = useState("");
  const [phase, setPhase] = useState<OraclePhase>("idle");
  const [answer, setAnswer] = useState<number | null>(null);
  const [asked, setAsked] = useState("");
  const [shownCount, setShownCount] = useState(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const on = !preview && !data.muted;
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );
  const grab = () => {
    if (!preview) keyboard(true);
  };
  const ask = () => {
    if (phase === "swirl") return;
    const text = question.trim();
    const index = oracleIndex(text, todayKey(), Math.random, typeof data.last === "number" ? data.last : null);
    setPhase("swirl");
    sound("swirl", on);
    timer.current = setTimeout(() => {
      setAnswer(index);
      setAsked(text);
      setPhase("shown");
      setShownCount((n) => n + 1);
      sound("reveal", on);
      setData((d) => ({ ...d, last: index, asked: count(d.asked) + 1 }));
    }, 1300);
  };
  const shown = phase === "shown" ? answerOf(answer) : undefined;
  return (
    <div className="nova-w-card nova-w-oracle-card">
      <CardHead icon={CrystalIcon} title="Orakel">
        {count(data.asked) > 0 && <span className="nova-w-oracle-asked">{count(data.asked)}× gefragt</span>}
        <SoundToggle muted={data.muted} onToggle={() => setData((d) => ({ ...d, muted: !d.muted }))} />
      </CardHead>
      <button type="button" className="nova-w-oracle-stage" data-phase={phase} data-mood={shown?.mood} onClick={ask} aria-label="Das Orakel befragen">
        <span className="nova-w-oracle-aura" aria-hidden />
        <span className="nova-w-oracle-orb">
          <span className="nova-w-oracle-swirl" aria-hidden />
          <span className="nova-w-oracle-mist" aria-hidden />
          <span className="nova-w-oracle-core" aria-hidden />
          <span className="nova-w-oracle-text" key={phase === "shown" ? `a${shownCount}` : phase} data-idle={!shown || undefined} aria-live="polite">
            {shown ? shown.text : phase === "swirl" ? "" : "Frag mich …"}
          </span>
          <span className="nova-w-oracle-shine" aria-hidden />
        </span>
        <span className="nova-w-oracle-base" aria-hidden />
        <span className="nova-w-oracle-motes" aria-hidden>
          {Array.from({ length: 7 }, (_, i) => (
            <i key={i} />
          ))}
        </span>
      </button>
      <form
        className="nova-w-oracle-ask"
        onSubmit={(event) => {
          event.preventDefault();
          ask();
        }}
      >
        <input value={question} maxLength={90} placeholder="Deine Ja-oder-Nein-Frage …" aria-label="Deine Frage" onPointerDown={grab} onFocus={grab} onChange={(event) => setQuestion(event.target.value)} />
        <button type="submit" className="nova-w-btn" data-tone="primary" disabled={phase === "swirl"}>
          <CrystalIcon size={14} /> Fragen
        </button>
      </form>
      <p className="nova-w-foot nova-w-oracle-foot">{shown && asked ? `„${asked}“` : "Gleiche Frage, gleicher Tag – gleiche Antwort."}</p>
    </div>
  );
}

export const oracleWidget = defineWidget<Record<string, unknown>>({
  kind: "oracle",
  name: "Orakel",
  description: "Eine leuchtende Kristallkugel beantwortet deine Ja-oder-Nein-Fragen.",
  category: "games",
  icon: CrystalIcon,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "kristallkugel wahrsager entscheidung frage antwort zufall magie",
  cardWidth: 280,
  Tile: OracleTile,
  Card: OracleCard,
});

// ---------------------------------------------------------------------------
// Glücksrad: your own options on a wheel
// ---------------------------------------------------------------------------

export const WHEEL_COLORS = ["#ff6b6b", "#ffa94d", "#ffd43b", "#8ce99a", "#38d9a9", "#4dabf7", "#748ffc", "#b197fc", "#f783ac", "#66d9e8", "#ffc078", "#a9e34b"] as const;
export const WHEEL_MAX = 12;
const WHEEL_MIN = 2;
const WHEEL_LABEL_MAX = 24;
const WHEEL_DEFAULTS = ["Pizza", "Sushi", "Burger", "Pasta", "Curry", "Salat"];
const WHEEL_C = 110;
const WHEEL_R = 96;

/** A segment's colour: spread over the palette, so neighbours always differ. */
export const wheelColor = (index: number, total: number) => WHEEL_COLORS[Math.round((index * WHEEL_COLORS.length) / Math.max(1, total)) % WHEEL_COLORS.length]!;

/** The segment under the pointer (at the top) when the wheel is turned `turn` degrees clockwise.
 * Segment i spans i·(360/n) to (i+1)·(360/n) degrees, clockwise from the top. */
export function wheelSegmentAt(turn: number, total: number): number {
  if (total <= 0) return -1;
  const size = 360 / total;
  const under = (((-turn % 360) + 360) % 360) % 360;
  return Math.min(total - 1, Math.floor(under / size));
}

/** Where to stop for `winner`: several full turns on from `from`, the pointer well inside it. */
export function wheelTarget(from: number, total: number, winner: number, rand: Rand = Math.random): number {
  const size = 360 / total;
  const spot = (winner + 0.5 + (rand() - 0.5) * 0.7) * size;
  const want = (360 - spot) % 360;
  const base = from + 360 * (5 + Math.floor(rand() * 3));
  return base + ((((want - base) % 360) + 360) % 360);
}

function cleanOptions(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [...WHEEL_DEFAULTS];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const item of raw) {
    if (typeof item !== "string") continue;
    const text = item.trim().slice(0, WHEEL_LABEL_MAX);
    if (!text || seen.has(text.toLowerCase())) continue;
    seen.add(text.toLowerCase());
    out.push(text);
    if (out.length === WHEEL_MAX) break;
  }
  return out;
}

const polar = (deg: number, r: number) => {
  const a = (deg * Math.PI) / 180;
  return [WHEEL_C + r * Math.sin(a), WHEEL_C - r * Math.cos(a)] as const;
};
function slicePath(index: number, total: number): string {
  const size = 360 / total;
  const [x0, y0] = polar(index * size, WHEEL_R);
  const [x1, y1] = polar((index + 1) * size, WHEEL_R);
  return `M${WHEEL_C} ${WHEEL_C}L${x0.toFixed(2)} ${y0.toFixed(2)}A${WHEEL_R} ${WHEEL_R} 0 ${size > 180 ? 1 : 0} 1 ${x1.toFixed(2)} ${y1.toFixed(2)}Z`;
}
const labelSize = (total: number) => (total <= 4 ? 15 : total <= 6 ? 13.5 : total <= 8 ? 12 : 10.5);
const labelText = (text: string, total: number) => {
  const max = total <= 6 ? 11 : total <= 9 ? 9 : 8;
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
};

function WheelFace({ options, highlight, labels }: { options: readonly string[]; highlight: number | null; labels: boolean }) {
  const total = options.length;
  if (total < 2) return <circle className="nova-w-wheel-blank" cx={WHEEL_C} cy={WHEEL_C} r={WHEEL_R} fill={total ? WHEEL_COLORS[0] : "#3a3f4d"} />;
  return (
    <>
      {options.map((label, i) => (
        <g key={`${i}-${label}`} className="nova-w-wheel-slice" data-win={highlight === i || undefined} data-dim={(highlight !== null && highlight !== i) || undefined}>
          <path d={slicePath(i, total)} fill={wheelColor(i, total)} />
          {labels && (
            <text transform={`rotate(${((i + 0.5) * 360) / total - 90} ${WHEEL_C} ${WHEEL_C})`} x={WHEEL_C + WHEEL_R - 13} y={WHEEL_C} textAnchor="end" dominantBaseline="central" fontSize={labelSize(total)}>
              {labelText(label, total)}
            </text>
          )}
        </g>
      ))}
    </>
  );
}

interface WheelData {
  options: string[];
  last: string | null;
  /** Where the wheel stopped (degrees, clockwise). */
  turn: number;
  spins: number;
  muted?: boolean;
}
const WHEEL_DATA: WheelData = { options: WHEEL_DEFAULTS, last: null, turn: 0, spins: 0 };
const turnOf = (data: WheelData) => (typeof data.turn === "number" && Number.isFinite(data.turn) ? data.turn : 0);

function WheelTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useGameData(widget.id, WHEEL_DATA, preview);
  const options = useMemo(() => cleanOptions(data.options), [data.options]);
  const last = typeof data.last === "string" ? data.last : null;
  return (
    <TileBox className="nova-w-wheel">
      <span className="nova-w-wheel-mini" aria-hidden>
        <svg viewBox="0 0 220 220">
          <g transform={`rotate(${turnOf(data).toFixed(1)} ${WHEEL_C} ${WHEEL_C})`}>
            <WheelFace options={options} highlight={null} labels={false} />
          </g>
          <circle className="nova-w-wheel-mini-rim" cx={WHEEL_C} cy={WHEEL_C} r={WHEEL_R + 3} />
          <circle className="nova-w-wheel-mini-hub" cx={WHEEL_C} cy={WHEEL_C} r="24" />
          <path className="nova-w-wheel-mini-pointer" d="M110 52L92 4H128Z" />
        </svg>
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{last ?? "Glücksrad"}</b>
          <span className="nova-w-small">{last ? "zuletzt gedreht" : "dreh mich"}</span>
        </span>
      )}
    </TileBox>
  );
}

interface WheelSpin {
  from: number;
  to: number;
  winner: number;
  label: string;
  ms: number;
}

function WheelCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useGameData(widget.id, WHEEL_DATA, preview);
  const options = useMemo(() => cleanOptions(data.options), [data.options]);
  const total = options.length;
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState("");
  const [hint, setHint] = useState<string | null>(null);
  const [spin, setSpin] = useState<WheelSpin | null>(null);
  const [won, setWon] = useState<number | null>(null);
  const rotor = useRef<SVGGElement>(null);
  const pointer = useRef<SVGGElement>(null);
  const turn = turnOf(data);
  const on = !preview && !data.muted;
  const last = typeof data.last === "string" ? data.last : null;
  const grab = () => {
    if (!preview) keyboard(true);
  };
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );

  // At rest the wheel shows where it stopped; while it spins, the loop turns it.
  useLayoutEffect(() => {
    if (!spin) rotor.current?.setAttribute("transform", `rotate(${turn.toFixed(2)} ${WHEEL_C} ${WHEEL_C})`);
  });

  useEffect(() => {
    if (!spin) return;
    let frame = 0;
    let finished = false;
    let kick = 0;
    let lastSegment = wheelSegmentAt(spin.from, total);
    let lastTick = 0;
    const begin = performance.now();
    // The result is kept as soon as the wheel stops – or when the card closes before it does.
    const settle = () => {
      finished = true;
      setData((d) => ({ ...d, turn: ((spin.to % 360) + 360) % 360, last: spin.label, spins: count(d.spins) + 1 }));
    };
    const tick = (now: number) => {
      const t = Math.min(1, (now - begin) / spin.ms);
      // Fast at first, then it slows down, ever more, the way a real wheel runs out.
      const angle = spin.from + (spin.to - spin.from) * (1 - Math.pow(1 - t, 3.2));
      rotor.current?.setAttribute("transform", `rotate(${angle.toFixed(2)} ${WHEEL_C} ${WHEEL_C})`);
      const segment = wheelSegmentAt(angle, total);
      if (segment !== lastSegment) {
        lastSegment = segment;
        kick = 1;
        if (now - lastTick > 28) {
          lastTick = now;
          sound("tick", on);
        }
      } else kick *= 0.8;
      pointer.current?.setAttribute("transform", `rotate(${(-24 * kick).toFixed(2)} ${WHEEL_C} 12)`);
      if (t < 1) {
        frame = requestAnimationFrame(tick);
        return;
      }
      pointer.current?.setAttribute("transform", "");
      settle();
      setSpin(null);
      setWon(spin.winner);
      sound("win", on);
    };
    frame = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(frame);
      if (!finished) settle();
    };
    // Options and sound are as they were when it began (editing waits for the wheel).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [spin]);

  const go = () => {
    if (spin || editing || total < WHEEL_MIN) return;
    const winner = Math.floor(Math.random() * total);
    // Less motion wished: a short turn instead of a long one.
    const calm = prefersReducedMotion();
    setWon(null);
    setSpin({ from: turn, to: wheelTarget(turn, total, winner), winner, label: options[winner]!, ms: calm ? 1200 : 4300 + Math.random() * 1000 });
  };
  const add = () => {
    const text = draft.trim().slice(0, WHEEL_LABEL_MAX);
    if (!text || total >= WHEEL_MAX) return;
    if (options.some((o) => o.toLowerCase() === text.toLowerCase())) return setHint(`„${text}“ ist schon drauf.`);
    setData((d) => ({ ...d, options: [...cleanOptions(d.options), text].slice(0, WHEEL_MAX) }));
    setDraft("");
    setHint(null);
    setWon(null);
  };
  const remove = (index: number) => {
    if (total <= WHEEL_MIN) return;
    setData((d) => ({ ...d, options: cleanOptions(d.options).filter((_, i) => i !== index) }));
    setWon(null);
  };

  return (
    <div className="nova-w-card nova-w-wheel-card">
      <CardHead icon={LoaderPinwheel} title="Glücksrad">
        <button type="button" className="nova-w-icon-btn" aria-label={editing ? "Fertig" : "Optionen bearbeiten"} title={editing ? "Fertig" : "Optionen bearbeiten"} aria-pressed={editing} disabled={Boolean(spin)} onClick={() => setEditing((e) => !e)}>
          {editing ? <Check size={13} /> : <Pencil size={13} />}
        </button>
        <SoundToggle muted={data.muted} onToggle={() => setData((d) => ({ ...d, muted: !d.muted }))} />
      </CardHead>
      {editing ? (
        <div className="nova-w-wheel-edit">
          <div className="nova-w-wheel-list">
            {options.map((option, i) => (
              <span key={option} className="nova-w-wheel-item" style={{ "--c": wheelColor(i, total) } as CSSProperties}>
                <i aria-hidden />
                <span>{option}</span>
                <button type="button" aria-label={`${option} entfernen`} disabled={total <= WHEEL_MIN} onClick={() => remove(i)}>
                  <X size={12} strokeWidth={2.6} />
                </button>
              </span>
            ))}
          </div>
          <form
            className="nova-w-wheel-add"
            onSubmit={(event) => {
              event.preventDefault();
              add();
            }}
          >
            <input
              value={draft}
              maxLength={WHEEL_LABEL_MAX}
              placeholder={total >= WHEEL_MAX ? "Das Rad ist voll" : "Neue Option …"}
              aria-label="Neue Option"
              disabled={total >= WHEEL_MAX}
              onPointerDown={grab}
              onFocus={grab}
              onChange={(event) => {
                setDraft(event.target.value);
                setHint(null);
              }}
            />
            <button type="submit" className="nova-w-btn" data-round data-tone="primary" aria-label="Hinzufügen" disabled={!draft.trim() || total >= WHEEL_MAX}>
              <Plus size={16} strokeWidth={2.6} />
            </button>
          </form>
          <div className="nova-w-row nova-w-wheel-edit-foot">
            <span className="nova-w-foot">{hint ?? `${total} von ${WHEEL_MAX} · mindestens ${WHEEL_MIN}`}</span>
            <Btn tone="primary" onClick={() => setEditing(false)}>
              Fertig
            </Btn>
          </div>
        </div>
      ) : (
        <>
          <div className="nova-w-wheel-stage" data-spinning={spin ? "" : undefined}>
            <svg className="nova-w-wheel-svg" viewBox="0 0 220 220" onClick={go} aria-hidden>
              <circle className="nova-w-wheel-rim" cx={WHEEL_C} cy={WHEEL_C} r={WHEEL_R + 5} />
              <g ref={rotor}>
                <WheelFace options={options} highlight={spin ? null : won} labels />
              </g>
              <g className="nova-w-wheel-bulbs">
                {Array.from({ length: 24 }, (_, i) => {
                  const [x, y] = polar(i * 15 + 7.5, WHEEL_R + 5);
                  return <circle key={i} cx={x.toFixed(2)} cy={y.toFixed(2)} r="2.2" data-odd={i % 2 || undefined} />;
                })}
              </g>
              <g ref={pointer} className="nova-w-wheel-pointer">
                <path d="M110 34L98.5 8.5Q110 0 121.5 8.5Z" />
                <circle cx={WHEEL_C} cy="12" r="3.2" />
              </g>
            </svg>
            <span className="nova-w-wheel-shade" aria-hidden />
            <span className="nova-w-wheel-hub" aria-hidden>
              <Star size={15} strokeWidth={2.4} />
            </span>
            {won !== null && !spin && <Confetti key={count(data.spins)} className="nova-w-wheel-confetti" pieces={12} />}
          </div>
          <div className="nova-w-wheel-foot">
            <span className="nova-w-wheel-result" key={won ?? "none"} data-on={(won !== null && !spin) || undefined} aria-live="polite">
              {spin ? (
                "Das Rad dreht sich …"
              ) : won !== null ? (
                <>
                  <Trophy size={14} /> {options[won]}
                </>
              ) : total < WHEEL_MIN ? (
                "Mindestens zwei Optionen, bitte."
              ) : last ? (
                `Zuletzt: ${last}`
              ) : (
                "Wohin fällt die Wahl?"
              )}
            </span>
            <Btn tone="primary" onClick={go} disabled={Boolean(spin) || total < WHEEL_MIN}>
              <LoaderPinwheel size={15} /> Drehen
            </Btn>
          </div>
        </>
      )}
    </div>
  );
}

export const wheelWidget = defineWidget<Record<string, unknown>>({
  kind: "wheel",
  name: "Glücksrad",
  description: "Dein eigenes Glücksrad entscheidet: Pizza, Sushi oder doch Pasta?",
  category: "games",
  icon: LoaderPinwheel,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "entscheidung zufall drehen rad auswahl essen los",
  cardWidth: 290,
  Tile: WheelTile,
  Card: WheelCard,
});
