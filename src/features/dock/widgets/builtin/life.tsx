import { ArrowLeftRight, ArrowUpDown, Briefcase, Cake, Check, ChevronDown, Coffee, Copy, Droplets, Fish, Hourglass, KeyRound, LockKeyhole, Minus, PartyPopper, Plus, RefreshCw, Settings2, Snowflake, Sprout, Sun, Trash2 } from "lucide-react";
import { type CSSProperties, type HTMLAttributes, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent, type ReactNode, type Ref, useEffect, useMemo, useRef, useState } from "react";
import { prefersReducedMotion } from "@/design/themeDom";
import { Btn, CardHead, Chips, Ring, Stepper, TileBox } from "../kit";
import { alertWidget, chime, clearWidgetAlert, copyText, todayKey, useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./life.css";

// ---------------------------------------------------------------------------
// Shared: days, numbers, a little randomness for looks, confetti
// ---------------------------------------------------------------------------

const DAY = 86_400_000;
const WEEKDAYS = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];
const DAY_SHORT = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"];
/** The week as Germans read it: Monday first (JS day numbers). */
const WEEK_ORDER = [1, 2, 3, 4, 5, 6, 0];
const MONTHS = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];

const clamp01 = (v: number) => Math.min(1, Math.max(0, Number.isFinite(v) ? v : 0));
const pad2 = (n: number) => String(n).padStart(2, "0");

/** Calendar days from `a` to `b` (their local dates; a clock change doesn't count). */
export function daysBetween(a: Date, b: Date): number {
  return Math.round((Date.UTC(b.getFullYear(), b.getMonth(), b.getDate()) - Date.UTC(a.getFullYear(), a.getMonth(), a.getDate())) / DAY);
}

const dateOfKey = (key: string): Date | null => {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(key);
  return match ? new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3])) : null;
};

/** The same "random" number for the same seed (looks that must not jump between drawings). */
const noise = (seed: number) => {
  const x = Math.sin(seed * 12.9898 + 78.233) * 43758.5453;
  return x - Math.floor(x);
};

/** "95 %", "62,4 %": rounded down, so it never says 100 before the end. */
const percent = (fraction: number, digits = 0) => {
  const f = 10 ** digits;
  const value = Math.floor(clamp01(fraction) * 100 * f + 1e-7) / f;
  return `${value.toLocaleString("de-DE", { minimumFractionDigits: digits, maximumFractionDigits: digits })} %`;
};

/** "1:23" (hours and minutes, rounded up). */
export const hoursMinutes = (ms: number) => {
  const total = Math.max(0, Math.ceil(ms / 60_000));
  return `${Math.floor(total / 60)}:${pad2(total % 60)}`;
};
/** "1:23:05". */
const hoursMinutesSeconds = (ms: number) => {
  const total = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(total / 3600)}:${pad2(Math.floor((total % 3600) / 60))}:${pad2(total % 60)}`;
};

const CONFETTI_COLORS = ["#fbbf24", "#f472b6", "#60a5fa", "#34d399", "#a78bfa", "#fb7185", "#fde68a", "#5eead4"];

/** A burst of paper confetti (CSS only), new with every `burst`. */
function Confetti({ kind, burst }: { kind: "workday" | "birthdays"; burst: number }) {
  if (burst <= 0) return null;
  return (
    <span key={burst} className={`nova-w-${kind}-confetti`} aria-hidden>
      {Array.from({ length: 34 }, (_, i) => {
        const a = noise(i + burst * 31);
        const b = noise(i * 3.7 + burst);
        const c = noise(i * 9.1 + 2);
        const angle = (i / 34) * Math.PI * 2 + a * 0.6;
        const reach = 46 + b * 96;
        const style = {
          "--x": `${(Math.cos(angle) * reach).toFixed(1)}px`,
          "--y": `${(Math.sin(angle) * reach * 0.75 - 46).toFixed(1)}px`,
          "--r": `${Math.round((c - 0.5) * 1080)}deg`,
          "--d": `${Math.round(a * 160)}ms`,
          "--w": `${(5 + c * 4).toFixed(1)}px`,
          "--c": CONFETTI_COLORS[i % CONFETTI_COLORS.length],
        } as CSSProperties;
        return <i key={i} style={style} data-round={i % 5 === 0 || undefined} />;
      })}
    </span>
  );
}

// ===========================================================================
// Fortschritt: how much of the day, the week, the month and the year has gone
// ===========================================================================

export type PeriodId = "day" | "week" | "month" | "year";
export interface Period {
  id: PeriodId;
  label: string;
  short: string;
  color: string;
  /** "Sonntag", "KW 50", "Dezember", "2026". */
  detail: string;
  /** "Tag 347 von 365". */
  of: string;
  fraction: number;
  /** ms until it ends. */
  left: number;
}

const PERIOD_LOOK: Record<PeriodId, { label: string; short: string; color: string }> = {
  day: { label: "Tag", short: "T", color: "#fcd34d" },
  week: { label: "Woche", short: "W", color: "#5eead4" },
  month: { label: "Monat", short: "M", color: "#c4b5fd" },
  year: { label: "Jahr", short: "J", color: "var(--dock-accent)" },
};

/** The ISO week (Monday first; week 1 holds the year's first Thursday). */
export function isoWeekNumber(at: Date): number {
  const d = new Date(Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()));
  d.setUTCDate(d.getUTCDate() - ((d.getUTCDay() + 6) % 7) + 3);
  return 1 + Math.floor((d.getTime() - Date.UTC(d.getUTCFullYear(), 0, 1)) / DAY / 7);
}

/** Where a period begins and where the next one does (local time; a week starts on Monday). */
export function periodRange(id: PeriodId, at: Date): [Date, Date] {
  const y = at.getFullYear();
  const m = at.getMonth();
  const d = at.getDate();
  switch (id) {
    case "day":
      return [new Date(y, m, d), new Date(y, m, d + 1)];
    case "week": {
      const back = (at.getDay() + 6) % 7;
      return [new Date(y, m, d - back), new Date(y, m, d - back + 7)];
    }
    case "month":
      return [new Date(y, m, 1), new Date(y, m + 1, 1)];
    case "year":
      return [new Date(y, 0, 1), new Date(y + 1, 0, 1)];
  }
}

/** How far each period has come at `at` (0–1). */
export function periodsAt(at: Date): Period[] {
  const t = at.getTime();
  return (["day", "week", "month", "year"] as const).map((id) => {
    const [start, end] = periodRange(id, at);
    const of =
      id === "day"
        ? `Stunde ${at.getHours() + 1} von 24`
        : id === "week"
          ? `Tag ${((at.getDay() + 6) % 7) + 1} von 7`
          : id === "month"
            ? `Tag ${at.getDate()} von ${new Date(at.getFullYear(), at.getMonth() + 1, 0).getDate()}`
            : `Tag ${daysBetween(start, at) + 1} von ${daysBetween(start, end)}`;
    const detail = id === "day" ? WEEKDAYS[at.getDay()]! : id === "week" ? `KW ${isoWeekNumber(at)}` : id === "month" ? MONTHS[at.getMonth()]! : String(at.getFullYear());
    return { id, ...PERIOD_LOOK[id], detail, of, fraction: clamp01((t - start.getTime()) / (end.getTime() - start.getTime())), left: Math.max(0, end.getTime() - t) };
  });
}

/** "noch 14 Min.", "noch 2 Std. 14 Min.", "noch 3 Tage 5 Std.", "noch 18 Tage". */
export function leftText(ms: number): string {
  const minutes = Math.max(0, Math.ceil(ms / 60_000));
  if (minutes < 60) return `noch ${minutes} Min.`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return minutes % 60 ? `noch ${hours} Std. ${minutes % 60} Min.` : `noch ${hours} Std.`;
  const days = Math.floor(hours / 24);
  const word = days === 1 ? "Tag" : "Tage";
  return days < 7 && hours % 24 ? `noch ${days} ${word} ${hours % 24} Std.` : `noch ${days} ${word}`;
}

function ProgressTile({ size }: DockWidgetProps) {
  const now = useNow(60_000);
  const periods = periodsAt(new Date(now));
  const year = periods[3]!;
  if (size === "s") {
    return (
      <TileBox className="nova-w-progress">
        <Ring value={year.fraction} size={3.3} width={3.3} className="nova-w-progress-year">
          <span className="nova-w-progress-pct">
            <b>{Math.floor(year.fraction * 100)}</b>
            <small>%</small>
          </span>
        </Ring>
      </TileBox>
    );
  }
  return (
    <TileBox className="nova-w-progress">
      <span className="nova-w-progress-bars" data-size={size}>
        {periods.map((p) => (
          <span key={p.id} className="nova-w-progress-mini" style={{ "--c": p.color } as CSSProperties}>
            <em>{size === "l" ? p.label : p.short}</em>
            <span className="nova-w-progress-mini-track">
              <i style={{ width: `${(p.fraction * 100).toFixed(1)}%` }} />
            </span>
            <b>{Math.floor(p.fraction * 100)} %</b>
          </span>
        ))}
      </span>
    </TileBox>
  );
}

function ProgressCard(_: DockWidgetProps) {
  const now = useNow(5_000);
  const at = new Date(now);
  const periods = periodsAt(at);
  const [focus, setFocus] = useState<PeriodId>("year");
  const shown = periods.find((p) => p.id === focus) ?? periods[3]!;
  return (
    <div className="nova-w-card nova-w-progress-card">
      <CardHead icon={Hourglass} title="Fortschritt">
        {at.toLocaleDateString("de-DE", { weekday: "short", day: "numeric", month: "short" })}
      </CardHead>
      <div className="nova-w-progress-hero">
        <svg className="nova-w-progress-rings" viewBox="0 0 120 120" aria-hidden>
          {periods.map((p, i) => {
            const r = 20 + i * 11;
            const round = 2 * Math.PI * r;
            return (
              <g key={p.id} style={{ "--c": p.color } as CSSProperties} data-on={p.id === focus || undefined}>
                <circle className="nova-w-progress-ring-track" cx="60" cy="60" r={r} />
                <circle className="nova-w-progress-ring-fill" cx="60" cy="60" r={r} strokeDasharray={`${(p.fraction * round).toFixed(2)} ${round.toFixed(2)}`} transform="rotate(-90 60 60)" />
              </g>
            );
          })}
        </svg>
        <div className="nova-w-progress-focus" style={{ "--c": shown.color } as CSSProperties}>
          <span className="nova-w-progress-kicker">
            {shown.label} · {shown.detail}
          </span>
          <b>{percent(shown.fraction, 1)}</b>
          <span>{shown.of}</span>
          <span className="nova-w-progress-left">{leftText(shown.left)}</span>
        </div>
      </div>
      <div className="nova-w-progress-list">
        {periods.map((p) => (
          <button key={p.id} type="button" className="nova-w-progress-row" aria-pressed={p.id === focus} style={{ "--c": p.color } as CSSProperties} onClick={() => setFocus(p.id)}>
            <span className="nova-w-progress-row-top">
              <b>{p.label}</b>
              <span>{p.detail}</span>
              <em>{leftText(p.left)}</em>
            </span>
            <span className="nova-w-progress-row-bar">
              <span className="nova-w-progress-track">
                <i style={{ width: `${(p.fraction * 100).toFixed(2)}%` }} />
              </span>
              <strong>{percent(p.fraction)}</strong>
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

export const progressWidget = defineWidget<Record<string, unknown>>({
  kind: "progress",
  name: "Fortschritt",
  description: "Wie viel vom Tag, von der Woche, vom Monat und vom Jahr schon geschafft ist.",
  category: "info",
  icon: Hourglass,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "jahr fortschritt prozent woche monat tag verbleibend year progress",
  cardWidth: 300,
  Tile: ProgressTile,
  Card: ProgressCard,
});

// ===========================================================================
// Feierabend: today's working hours, counting down to the evening
// ===========================================================================

export interface WorkdayConfig {
  start: string;
  end: string;
  /** JS day numbers (0 = Sunday). */
  days: number[];
  lunch: boolean;
  lunchAt: string;
  lunchMinutes: number;
}
const WORKDAY_DEFAULTS: WorkdayConfig = { start: "09:00", end: "17:00", days: [1, 2, 3, 4, 5], lunch: false, lunchAt: "12:30", lunchMinutes: 30 };

/** "09:30" → 570 (minutes into the day); null for anything else. */
export function clockMinutes(text: string | undefined): number | null {
  const match = /^(\d{1,2}):(\d{2})/.exec(text ?? "");
  if (!match) return null;
  const hours = Number(match[1]);
  const minutes = Number(match[2]);
  if (hours > 24 || minutes > 59 || (hours === 24 && minutes > 0)) return null;
  return hours * 60 + minutes;
}
const clockText = (minutes: number) => `${Math.floor(minutes / 60)}:${pad2(minutes % 60)}`;

export type WorkPhase = "off" | "before" | "work" | "lunch" | "after";
export interface WorkdayState {
  phase: WorkPhase;
  /** How much of today's working hours has passed (0–1). */
  fraction: number;
  /** ms to the end of work (working, lunch) or to its start (before). */
  left: number;
  /** ms to the end of lunch (lunch) or to its start (working, before it). */
  lunchLeft: number | null;
  start: number;
  end: number;
  lunch: [number, number] | null;
  /** The next working day's start after today, and in how many days. */
  next: { at: number; days: number } | null;
  startMinutes: number;
  endMinutes: number;
}

/** Where the working day is at `at`. An end before the start is read as eight hours later. */
export function workdayState(at: Date, config: WorkdayConfig): WorkdayState {
  const y = at.getFullYear();
  const mo = at.getMonth();
  const d = at.getDate();
  const startMinutes = clockMinutes(config.start) ?? 540;
  let endMinutes = clockMinutes(config.end) ?? 1020;
  if (endMinutes <= startMinutes) endMinutes = Math.min(1440, startMinutes + 480);
  const stamp = (offset: number, minutes: number) => new Date(y, mo, d + offset, Math.floor(minutes / 60), minutes % 60).getTime();
  const start = stamp(0, startMinutes);
  const end = stamp(0, endMinutes);
  let lunch: [number, number] | null = null;
  const lunchAt = clockMinutes(config.lunchAt);
  if (config.lunch && lunchAt !== null) {
    const from = Math.max(startMinutes, lunchAt);
    const to = Math.min(endMinutes, lunchAt + Math.max(5, config.lunchMinutes || 0));
    if (to > from) lunch = [stamp(0, from), stamp(0, to)];
  }
  const days = new Set(Array.isArray(config.days) ? config.days : WORKDAY_DEFAULTS.days);
  let next: WorkdayState["next"] = null;
  for (let i = 1; i <= 7; i++) {
    if (days.has(new Date(y, mo, d + i).getDay())) {
      next = { at: stamp(i, startMinutes), days: i };
      break;
    }
  }
  const t = at.getTime();
  const base = { start, end, lunch, next, startMinutes, endMinutes, lunchLeft: null, fraction: clamp01((t - start) / (end - start)) };
  if (!days.has(at.getDay())) return { ...base, phase: "off", fraction: 0, left: 0 };
  if (t < start) return { ...base, phase: "before", left: start - t, lunchLeft: lunch ? lunch[0] - t : null };
  if (t >= end) return { ...base, phase: "after", fraction: 1, left: 0 };
  if (lunch && t >= lunch[0] && t < lunch[1]) return { ...base, phase: "lunch", left: end - t, lunchLeft: lunch[1] - t };
  return { ...base, phase: "work", left: end - t, lunchLeft: lunch && t < lunch[0] ? lunch[0] - t : null };
}

/** "Mo–Fr", "Mo, Mi, Fr", "täglich". */
export function workdaysText(days: readonly number[]): string {
  const set = new Set(days);
  const order = WEEK_ORDER.filter((d) => set.has(d));
  if (order.length === 0) return "keine Arbeitstage";
  if (order.length === 7) return "täglich";
  const at = order.map((d) => WEEK_ORDER.indexOf(d));
  const unbroken = at.every((v, i) => i === 0 || v === at[i - 1]! + 1);
  if (unbroken && order.length >= 3) return `${DAY_SHORT[order[0]!]}–${DAY_SHORT[order.at(-1)!]}`;
  return order.map((d) => DAY_SHORT[d]).join(", ");
}

/** "Morgen um 9:00", "Montag um 9:00". */
const nextStartText = (state: WorkdayState) => {
  if (!state.next) return null;
  const when = state.next.days === 1 ? "Morgen" : WEEKDAYS[new Date(state.next.at).getDay()]!;
  return `${when} um ${clockText(state.startMinutes)}`;
};
/** Free days between today and the next working day include Saturday or Sunday. */
const weekendAhead = (at: Date, state: WorkdayState) => {
  if (!state.next) return false;
  for (let i = 0; i < state.next.days; i++) {
    const day = new Date(at.getFullYear(), at.getMonth(), at.getDate() + i).getDay();
    if ((i > 0 || state.phase === "off") && (day === 0 || day === 6)) return true;
  }
  return false;
};

/** How long after the end of work its alert still comes (the PC slept through it: none). */
const WORKDAY_ALERT_WITHIN = 30 * 60_000;

/** Whether the end of work is to be said now: work (or lunch) was seen ending just now, and
 * not said yet today. */
export function workdayEndDue(before: WorkPhase | null, state: WorkdayState, now: number, alerted: string | undefined, day: string): boolean {
  return (before === "work" || before === "lunch") && state.phase === "after" && now - state.end < WORKDAY_ALERT_WITHIN && alerted !== day;
}

/** The end of work's message: the weekend, if it comes next. */
export function workdayEndText(at: Date, state: WorkdayState): string {
  return weekendAhead(at, state) ? "Feierabend! Schönes Wochenende – du hast es dir verdient. 🎉" : "Feierabend! Schön gemacht – genieß den Abend. 🎉";
}

function WorkdayTile({ widget, config, size, preview }: DockWidgetProps<WorkdayConfig>) {
  const now = useNow(60_000);
  const at = new Date(now);
  const state = workdayState(at, config);
  // The moment work ends (seen from the tile, minute by minute): one alert, once a day.
  const [kept, setKept] = useWidgetData<{ alerted?: string }>(widget.id, {}, !preview);
  const before = useRef<WorkPhase | null>(null);
  useEffect(() => {
    const was = before.current;
    before.current = state.phase;
    const day = todayKey(new Date(now));
    if (preview || !workdayEndDue(was, state, now, kept.alerted, day)) return;
    alertWidget(widget.id, { badge: "🎉", title: "Feierabend", message: workdayEndText(new Date(now), state) });
    setKept((k) => ({ ...k, alerted: day }));
    // Only a new phase (or a new minute) is a reason to look.
  }, [state.phase, now, preview]);
  const color = state.phase === "after" ? "#4ade80" : state.phase === "lunch" ? "#fbbf24" : "var(--dock-accent)";
  const center =
    state.phase === "work" ? (
      <b className="nova-w-workday-num">{hoursMinutes(state.left)}</b>
    ) : state.phase === "before" ? (
      <b className="nova-w-workday-num">{clockText(state.startMinutes)}</b>
    ) : state.phase === "lunch" ? (
      <Coffee size="1.2em" />
    ) : state.phase === "after" ? (
      <PartyPopper size="1.2em" />
    ) : (
      <Sun size="1.2em" />
    );
  const wide = size === "l";
  const start = clockText(state.startMinutes);
  const end = clockText(state.endMinutes);
  // "Mo 9:00" (m) or "Montag um 9:00" (l).
  const next = !state.next ? "" : wide ? (nextStartText(state) ?? "") : `${state.next.days === 1 ? "morgen" : DAY_SHORT[new Date(state.next.at).getDay()]} ${start}`;
  const weekend = at.getDay() % 6 === 0;
  const [title, small, big] =
    state.phase === "work"
      ? wide
        ? [`Feierabend in ${hoursMinutes(state.left)}`, `${percent(state.fraction)} · bis ${end}`, false]
        : [hoursMinutes(state.left), `bis ${end}`, true]
      : state.phase === "lunch"
        ? wide
          ? [`Mittagspause · ${hoursMinutes(state.lunchLeft ?? 0)}`, `danach bis ${end}`, false]
          : [hoursMinutes(state.lunchLeft ?? 0), "Pause", true]
        : state.phase === "before"
          ? wide
            ? [`Start in ${hoursMinutes(state.left)}`, `Arbeitsbeginn ${start}`, false]
            : [hoursMinutes(state.left), `Start ${start}`, true]
          : state.phase === "after"
            ? [wide ? "Feierabend! 🎉" : "Geschafft!", wide ? next : "Feierabend 🎉", false]
            : [wide ? (weekend ? "Wochenende 🌿" : "Freier Tag 🌿") : "Frei 🌿", next, false];
  return (
    <TileBox className="nova-w-workday" tone={state.phase === "off" ? "free" : state.phase}>
      <Ring value={state.phase === "off" ? 0 : state.fraction} size={size === "s" ? 3.3 : 2.95} width={3.4} color={color}>
        {center}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack nova-w-workday-text">
          <b className={big ? "nova-w-big" : "nova-w-mid"}>{title}</b>
          {wide && (state.phase === "work" || state.phase === "lunch") && (
            <span className="nova-w-workday-tilebar">
              <i style={{ width: `${(state.fraction * 100).toFixed(1)}%` }} />
            </span>
          )}
          <span className="nova-w-small">{small}</span>
        </span>
      )}
    </TileBox>
  );
}

function WorkdayCard({ config, setConfig, keyboard, preview }: DockWidgetProps<WorkdayConfig>) {
  const now = useNow(1000);
  const at = new Date(now);
  const state = workdayState(at, config);
  const [settings, setSettings] = useState(false);
  // Just after the end of the day (or the moment it ends while the card is open): confetti.
  const [burst, setBurst] = useState(() => (state.phase === "after" && now - state.end < 2 * 3600_000 ? 1 : 0));
  const phase = useRef(state.phase);
  useEffect(() => {
    if (phase.current === "work" && state.phase === "after") {
      setBurst((b) => b + 1);
      if (!preview) chime(2);
    }
    phase.current = state.phase;
  }, [state.phase, preview]);
  useEffect(() => () => keyboard(false), [keyboard]);
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const days = Array.isArray(config.days) ? config.days : WORKDAY_DEFAULTS.days;
  const next = nextStartText(state);
  const weekend = weekendAhead(at, state);
  const hero: { kicker: string; big: string; text?: boolean; sub: string } =
    state.phase === "work"
      ? { kicker: "Feierabend in", big: hoursMinutesSeconds(state.left), sub: `um ${clockText(state.endMinutes)} · ${percent(state.fraction)} geschafft` }
      : state.phase === "lunch"
        ? { kicker: "Mittagspause", big: hoursMinutesSeconds(state.lunchLeft ?? 0), sub: `Guten Appetit! Danach noch ${hoursMinutes(state.end - (state.lunch?.[1] ?? state.end))}` }
        : state.phase === "before"
          ? { kicker: "Arbeitsbeginn in", big: hoursMinutesSeconds(state.left), sub: `Um ${clockText(state.startMinutes)} geht's los` }
          : state.phase === "after"
            ? { kicker: "Geschafft", big: "Feierabend! 🎉", text: true, sub: weekend ? `Schönes Wochenende! ${next ? `${next} geht's weiter.` : ""}` : next ? `${next} geht's weiter.` : "Genieß den Abend." }
            : { kicker: at.getDay() % 6 === 0 ? "Heute ist" : "Heute", big: at.getDay() % 6 === 0 ? "Wochenende 🌿" : "Freier Tag 🌿", text: true, sub: next ? `${next} geht's weiter.` : "Keine Arbeitstage gewählt." };
  const span = state.end - state.start;
  const at01 = (t: number) => `${(clamp01((t - state.start) / span) * 100).toFixed(2)}%`;
  const toggleDay = (day: number) => setConfig({ days: days.includes(day) ? days.filter((d) => d !== day) : [...days, day].sort() });
  const time = (key: "start" | "end" | "lunchAt", label: string) => (
    <label className="nova-w-workday-time">
      <span>{label}</span>
      <input type="time" value={config[key]} step={300} onPointerDown={takeKeys} onFocus={takeKeys} onChange={(event) => event.target.value && setConfig({ [key]: event.target.value } as Partial<WorkdayConfig>)} />
    </label>
  );
  return (
    <div className="nova-w-card nova-w-workday-card" data-phase={state.phase}>
      <Confetti kind="workday" burst={burst} />
      <CardHead icon={Briefcase} title="Feierabend">
        <button type="button" className="nova-w-link nova-w-workday-gear" aria-pressed={settings} onClick={() => setSettings((s) => !s)}>
          {settings ? (
            "Fertig"
          ) : (
            <>
              <Settings2 size={12} /> Zeiten
            </>
          )}
        </button>
      </CardHead>
      {!settings ? (
        <>
          <button type="button" className="nova-w-workday-hero" data-text={hero.text || undefined} onClick={() => state.phase === "after" && setBurst((b) => b + 1)}>
            <span className="nova-w-workday-kicker">{hero.kicker}</span>
            <b>{hero.big}</b>
            <span className="nova-w-workday-sub">{hero.sub}</span>
          </button>
          <div className="nova-w-workday-bar" aria-label={`${percent(state.fraction)} des Arbeitstags`}>
            <span className="nova-w-workday-track">
              {state.lunch && <span className="nova-w-workday-lunch" style={{ left: at01(state.lunch[0]), width: `calc(${at01(state.lunch[1])} - ${at01(state.lunch[0])})` }} />}
              <i style={{ width: `${(state.fraction * 100).toFixed(2)}%` }} />
              {(state.phase === "work" || state.phase === "lunch") && <b className="nova-w-workday-now" style={{ left: `${(state.fraction * 100).toFixed(2)}%` }} />}
            </span>
            <span className="nova-w-workday-ends">
              <span>{clockText(state.startMinutes)}</span>
              {state.lunch && <span>Pause {clockText(Math.round((state.lunch[0] - new Date(at.getFullYear(), at.getMonth(), at.getDate()).getTime()) / 60_000))}</span>}
              <span>{clockText(state.endMinutes)}</span>
            </span>
          </div>
          <p className="nova-w-foot nova-w-workday-summary">
            {workdaysText(days)} · {clockText(state.startMinutes)}–{clockText(state.endMinutes)}
            {config.lunch ? ` · ${config.lunchMinutes} Min. Pause` : ""}
          </p>
        </>
      ) : (
        <div className="nova-w-workday-settings">
          <div className="nova-w-workday-times">
            {time("start", "Beginn")}
            {time("end", "Ende")}
          </div>
          <div className="nova-w-workday-days" role="group" aria-label="Arbeitstage">
            {WEEK_ORDER.map((day) => (
              <button key={day} type="button" aria-pressed={days.includes(day)} aria-label={WEEKDAYS[day]} onClick={() => toggleDay(day)}>
                {DAY_SHORT[day]}
              </button>
            ))}
          </div>
          <div className="nova-w-workday-lunchrow">
            <button type="button" className="nova-w-check" aria-pressed={config.lunch} aria-label="Mittagspause" onClick={() => setConfig({ lunch: !config.lunch })}>
              <Check size={13} strokeWidth={3.2} />
            </button>
            <span>Mittagspause</span>
            {config.lunch && time("lunchAt", "um")}
          </div>
          {config.lunch && <Stepper label="Dauer der Pause" value={config.lunchMinutes} min={15} max={120} step={15} format={(v) => `${v} Min.`} onChange={(lunchMinutes) => setConfig({ lunchMinutes })} />}
        </div>
      )}
    </div>
  );
}

export const workdayWidget = defineWidget<WorkdayConfig>({
  kind: "workday",
  name: "Feierabend",
  description: "Wie viel vom Arbeitstag noch übrig ist – und ein kleines Fest, wenn Feierabend ist.",
  category: "work",
  icon: Briefcase,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: WORKDAY_DEFAULTS,
  keywords: "arbeit feierabend arbeitszeit countdown büro job wochenende mittagspause",
  cardWidth: 300,
  Tile: WorkdayTile,
  Card: WorkdayCard,
});

// ===========================================================================
// Geburtstage: who is next, and how old they turn
// ===========================================================================

export interface Person {
  id: string;
  name: string;
  day: number;
  month: number;
  year: number | null;
}
interface BirthdayData {
  people: Person[];
  /** The day the birthday alert was given. */
  alerted?: string;
}

const isLeapYear = (year: number) => (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0;
const daysInMonth = (year: number, month: number) => new Date(year, month, 0).getDate();

/** The birthday in `year`; one on 29 February is on the 28th in other years (as § 188 BGB counts). */
export function birthdayIn(person: Pick<Person, "day" | "month">, year: number): Date {
  const day = person.month === 2 && person.day === 29 && !isLeapYear(year) ? 28 : Math.min(person.day, daysInMonth(year, person.month));
  return new Date(year, person.month - 1, day);
}

export interface NextBirthday {
  person: Person;
  date: Date;
  days: number;
  /** The age they turn then (null without a year). */
  age: number | null;
}

/** The next birthday from `today` (today itself counts). */
export function nextBirthday(person: Person, today: Date): NextBirthday {
  const base = new Date(today.getFullYear(), today.getMonth(), today.getDate());
  let date = birthdayIn(person, base.getFullYear());
  if (date < base) date = birthdayIn(person, base.getFullYear() + 1);
  const age = person.year !== null && person.year <= date.getFullYear() ? date.getFullYear() - person.year : null;
  return { person, date, days: daysBetween(base, date), age };
}

/** Everyone, the next birthday first (the same day: by name). */
export function upcomingBirthdays(people: readonly Person[], today: Date): NextBirthday[] {
  return people.map((p) => nextBirthday(p, today)).sort((a, b) => a.days - b.days || a.person.name.localeCompare(b.person.name, "de"));
}

/** "24.12.", "24.12.1990", "3.1.94" → day, month, year (or null). */
export function parseBirthday(text: string, today = new Date()): { day: number; month: number; year: number | null } | null {
  const match = /^\s*(\d{1,2})\s*\.\s*(\d{1,2})\s*\.?\s*(\d{2}|\d{4})?\s*$/.exec(text);
  if (!match) return null;
  const day = Number(match[1]);
  const month = Number(match[2]);
  let year = match[3] ? Number(match[3]) : null;
  if (year !== null && match[3]!.length === 2) year += year <= today.getFullYear() % 100 ? 2000 : 1900;
  if (month < 1 || month > 12 || day < 1) return null;
  if (year !== null && (year < 1900 || year > today.getFullYear())) return null;
  if (day > daysInMonth(year ?? 2024, month)) return null;
  return { day, month, year };
}

/** "heute!", "morgen", "übermorgen", "in 11 Tagen". */
export function birthdayWhen(days: number): string {
  if (days === 0) return "heute!";
  if (days === 1) return "morgen";
  if (days === 2) return "übermorgen";
  return `in ${days} Tagen`;
}

const SAMPLE_PEOPLE: Person[] = [
  { id: "s1", name: "Mama", day: 24, month: 12, year: null },
  { id: "s2", name: "Lena", day: 3, month: 1, year: 1994 },
  { id: "s3", name: "Opa Karl", day: 29, month: 2, year: 1948 },
];

/** Shown people: in a picture with nobody kept yet, a few examples. */
function usePeople({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<BirthdayData>(widget.id, { people: [] }, !preview);
  const people = Array.isArray(data.people) ? data.people : [];
  return { people: preview && people.length === 0 ? SAMPLE_PEOPLE : people, alerted: data.alerted, setData };
}

/** From this hour on a birthday is said (in the morning, or when the PC starts later). */
const BIRTHDAY_ALERT_FROM = 7;

/** The birthday alert of `today`: who (with the age they turn), once a day from the morning on;
 * null when there is nothing to say. */
export function birthdayAlert(people: readonly Person[], today: Date, alerted: string | undefined): string | null {
  if (today.getHours() < BIRTHDAY_ALERT_FROM || alerted === todayKey(today)) return null;
  const todays = upcomingBirthdays(people, today).filter((b) => b.days === 0);
  if (!todays.length) return null;
  if (todays.length === 1) {
    const b = todays[0]!;
    return `Heute hat ${b.person.name} Geburtstag${b.age !== null ? ` und wird ${b.age}` : ""}! 🎂 Gratulier schön.`;
  }
  return `Heute haben ${todays.map((b) => b.person.name).join(" & ")} Geburtstag! 🎂`;
}

const initials = (name: string) =>
  name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((part) => part[0]!.toUpperCase())
    .join("") || "?";
const hueOf = (name: string) => [...name].reduce((h, ch) => (h * 31 + ch.charCodeAt(0)) % 360, 17);

function BirthdaysTile(props: DockWidgetProps) {
  const { people, alerted, setData } = usePeople(props);
  const now = useNow(60_000);
  const next = upcomingBirthdays(people, new Date(now))[0];
  const today = next?.days === 0;
  // A birthday today: one alert in the morning (a badge and a message), once.
  const message = props.preview ? null : birthdayAlert(people, new Date(now), alerted);
  useEffect(() => {
    if (!message) return;
    alertWidget(props.widget.id, { badge: "🎂", title: "Geburtstag", message });
    setData((was) => ({ ...was, alerted: todayKey() }));
  }, [message, props.widget.id, setData]);
  return (
    <TileBox className="nova-w-birthdays" tone={today ? "today" : undefined}>
      <span className="nova-w-birthdays-glyph" data-today={today || undefined}>
        <Cake size="1.35em" />
        {next && <i>{today ? "!" : next.days > 99 ? "99+" : next.days}</i>}
      </span>
      {props.size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{next ? next.person.name : "Geburtstage"}</b>
          <span className="nova-w-small">{next ? `${birthdayWhen(next.days)}${today ? " 🎉" : ""}${props.size === "l" && next.age !== null ? ` · wird ${next.age}` : ""}` : "noch niemand"}</span>
        </span>
      )}
    </TileBox>
  );
}

function BirthdaysCard(props: DockWidgetProps) {
  const { preview, keyboard } = props;
  const { people, setData } = usePeople(props);
  const now = useNow(60_000);
  const today = new Date(now);
  const list = upcomingBirthdays(people, today);
  const todays = list.filter((b) => b.days === 0);
  const [burst, setBurst] = useState(() => (todays.length > 0 ? 1 : 0));
  const [name, setName] = useState("");
  const [date, setDate] = useState("");
  const [wrong, setWrong] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const add = () => {
    const trimmed = name.trim().slice(0, 32);
    const parsed = parseBirthday(date, today);
    if (!trimmed) return;
    if (!parsed) {
      setWrong(true);
      return;
    }
    setWrong(false);
    if (!preview) setData((now) => ({ ...now, people: [...(now.people ?? []), { id: `p${Date.now().toString(36)}`, name: trimmed, ...parsed }].slice(-40) }));
    setName("");
    setDate("");
    if (daysBetween(today, birthdayIn(parsed, today.getFullYear())) === 0) setBurst((b) => b + 1);
  };
  const remove = (id: string) => {
    if (!preview) setData((now) => ({ ...now, people: (now.people ?? []).filter((p) => p.id !== id) }));
  };
  return (
    <div className="nova-w-card nova-w-birthdays-card">
      <Confetti kind="birthdays" burst={burst} />
      <CardHead icon={Cake} title="Geburtstage">
        {people.length > 0 ? `${people.length} ${people.length === 1 ? "Person" : "Personen"}` : null}
      </CardHead>
      {todays.length > 0 && (
        <button type="button" className="nova-w-birthdays-today" onClick={() => setBurst((b) => b + 1)}>
          <span className="nova-w-birthdays-cake" aria-hidden>
            🎂
          </span>
          <span className="nova-w-stack">
            <b>
              Heute hat {todays.map((b) => b.person.name).join(" & ")} Geburtstag!
            </b>
            <span>{todays.length === 1 && todays[0]!.age !== null ? `${todays[0]!.age} Jahre – gratulier schön!` : "Zeit zum Gratulieren!"}</span>
          </span>
        </button>
      )}
      {list.length === 0 ? (
        <p className="nova-w-empty">Noch niemand eingetragen. Unten Name und Tag eingeben – z. B. 24.12. oder 24.12.1990.</p>
      ) : (
        <ul className="nova-w-birthdays-list">
          {list.map((b) => (
            <li key={b.person.id} data-today={b.days === 0 || undefined} data-soon={(b.days > 0 && b.days <= 7) || undefined}>
              <span className="nova-w-birthdays-face" style={{ "--h": hueOf(b.person.name) } as CSSProperties} aria-hidden>
                {initials(b.person.name)}
              </span>
              <span className="nova-w-stack">
                <b>{b.person.name}</b>
                <span>
                  {b.person.day}. {MONTHS[b.person.month - 1]}
                  {b.age !== null ? ` · wird ${b.age}` : ""}
                </span>
              </span>
              <em>{birthdayWhen(b.days)}</em>
              <button type="button" className="nova-w-x nova-w-x-row nova-w-birthdays-x" aria-label={`${b.person.name} entfernen`} onClick={() => remove(b.person.id)}>
                <Trash2 size={11} />
              </button>
            </li>
          ))}
        </ul>
      )}
      <form
        className="nova-w-birthdays-add"
        onSubmit={(event) => {
          event.preventDefault();
          add();
        }}
      >
        <input value={name} maxLength={32} placeholder="Name" aria-label="Name" onPointerDown={takeKeys} onFocus={takeKeys} onChange={(event) => setName(event.target.value)} />
        <input
          value={date}
          maxLength={10}
          inputMode="numeric"
          placeholder="TT.MM.JJJJ"
          aria-label="Geburtstag"
          aria-invalid={wrong || undefined}
          onPointerDown={takeKeys}
          onFocus={takeKeys}
          onChange={(event) => {
            setDate(event.target.value);
            setWrong(false);
          }}
        />
        <button type="submit" aria-label="Hinzufügen" disabled={!name.trim() || !date.trim()}>
          <Plus size={15} />
        </button>
      </form>
      {wrong && <p className="nova-w-foot nova-w-birthdays-wrong">Das Datum verstehe ich nicht – so geht's: 24.12. oder 24.12.1990.</p>}
    </div>
  );
}

export const birthdaysWidget = defineWidget<Record<string, unknown>>({
  kind: "birthdays",
  name: "Geburtstage",
  description: "Wer als Nächstes Geburtstag hat und wie alt er wird – nie wieder vergessen.",
  category: "info",
  icon: Cake,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "geburtstag erinnerung familie freunde alter feiern jahrestag",
  cardWidth: 300,
  Tile: BirthdaysTile,
  Card: BirthdaysCard,
});

// ===========================================================================
// Aquarium: a little tank that lives in the dock
// ===========================================================================

type FishShape = "round" | "slim" | "tall" | "veil";
const FISH_KINDS: readonly { name: string; body: string; fin: string; mark: string; shape: FishShape; speed: number; size: number }[] = [
  { name: "Goldi", body: "#fb923c", fin: "#fed7aa", mark: "#fff7ed", shape: "round", speed: 24, size: 46 },
  { name: "Blitz", body: "#38bdf8", fin: "#bae6fd", mark: "#f472b6", shape: "slim", speed: 36, size: 46 },
  { name: "Rosalie", body: "#f472b6", fin: "#fbcfe8", mark: "#fdf2f8", shape: "veil", speed: 16, size: 50 },
  { name: "Zitrone", body: "#facc15", fin: "#fef08a", mark: "#334155", shape: "tall", speed: 18, size: 42 },
  { name: "Minze", body: "#34d399", fin: "#a7f3d0", mark: "#065f46", shape: "round", speed: 22, size: 44 },
  { name: "Lilly", body: "#a78bfa", fin: "#ddd6fe", mark: "#fef3c7", shape: "slim", speed: 30, size: 44 },
];
const MAX_FISH = 8;
/** A fish kind's look (any number maps to one). */
const fishLook = (kind: number) => FISH_KINDS[((Math.floor(kind) % FISH_KINDS.length) + FISH_KINDS.length) % FISH_KINDS.length] ?? FISH_KINDS[0]!;

interface AquariumData {
  fish: { id: string; kind: number }[];
  feeds: number;
  fedAt: number;
}
const AQUARIUM_START: AquariumData = {
  fish: [
    { id: "f1", kind: 0 },
    { id: "f2", kind: 1 },
    { id: "f3", kind: 2 },
  ],
  feeds: 0,
  fedAt: 0,
};

const FISH_PARTS: Record<FishShape, { tail: string; body: string; dorsal: string; ventral: string; stripe: string; eye: [number, number, number] }> = {
  round: {
    tail: "M12 14 L3 6.5 Q5.4 14 3 21.5 Z",
    body: "M11 14 C11 7.6 17.6 5 24 5 C31.5 5 37.5 9 37.5 14 C37.5 19 31.5 23 24 23 C17.6 23 11 20.4 11 14 Z",
    dorsal: "M17.5 6.6 Q23 0.8 29.5 5.6 Z",
    ventral: "M20 21.6 Q24 26.2 27.5 21.8 Z",
    stripe: "M28.5 6.4 Q26.2 14 28.5 21.6",
    eye: [31.6, 12.2, 2.3],
  },
  slim: {
    tail: "M10.5 14 L2.5 8 Q4.6 14 2.5 20 Z",
    body: "M9.5 14 C9.5 10 16 8 24 8 C32 8 38.5 10.6 38.5 14 C38.5 17.4 32 20 24 20 C16 20 9.5 18 9.5 14 Z",
    dorsal: "M17 8.8 Q22 4.6 27 8.4 Z",
    ventral: "M19 19.4 Q22 22.6 25 19.6 Z",
    stripe: "M13 13.4 L35 13.4",
    eye: [33, 12.6, 1.9],
  },
  tall: {
    tail: "M14 14 L5.5 8 Q7.6 14 5.5 20 Z",
    body: "M13 14 C13 8 18.5 4.5 25 4.5 C31.5 4.5 36.5 9 36.5 14 C36.5 19 31.5 23.5 25 23.5 C18.5 23.5 13 20 13 14 Z",
    dorsal: "M18 6.4 Q20.5 -3.5 31 5.2 Z",
    ventral: "M18 21.6 Q20.5 31.5 31 22.8 Z",
    stripe: "M22 5.6 Q20.4 14 22 22.4 M28.6 5.4 Q27 14 28.6 22.6",
    eye: [31.4, 12, 2],
  },
  veil: {
    tail: "M15 14 C8 2.5 1.5 5 1 9.5 C3 12.5 3 15.5 1 18.5 C1.5 23 8 25.5 15 14 Z",
    body: "M14 14 C14 9.6 19.4 7.4 26 7.4 C32.6 7.4 38 10.4 38 14 C38 17.6 32.6 20.6 26 20.6 C19.4 20.6 14 18.4 14 14 Z",
    dorsal: "M17 8.8 C20 1.8 28 2.6 31 8.2 Z",
    ventral: "M18 19 C19 26.6 27 27 29 19.4 Z",
    stripe: "M30 8.6 Q28.4 14 30 19.4",
    eye: [33.2, 12.6, 2],
  },
};

/** One fish, facing right (original drawing in four shapes). */
function FishArt({ kind }: { kind: number }) {
  const look = fishLook(kind);
  const parts = FISH_PARTS[look.shape];
  const [ex, ey, er] = parts.eye;
  return (
    <svg className="nova-w-aquarium-fishart" viewBox="0 0 44 28" style={{ "--fb": look.body, "--ff": look.fin, "--fm": look.mark } as CSSProperties} aria-hidden>
      <path className="nova-w-aquarium-tail" d={parts.tail} />
      <path className="nova-w-aquarium-fin" d={parts.dorsal} />
      <path className="nova-w-aquarium-fin" d={parts.ventral} />
      <path className="nova-w-aquarium-body" d={parts.body} />
      <path className="nova-w-aquarium-mark" d={parts.stripe} />
      <ellipse className="nova-w-aquarium-belly" cx="24" cy="17.6" rx="8" ry="2.6" />
      <path className="nova-w-aquarium-pec" d="M23 15 Q20 19.5 25.5 18.4 Z" />
      <circle cx={ex} cy={ey} r={er} fill="#fff" />
      <circle cx={ex + 0.45} cy={ey + 0.1} r={er * 0.55} fill="#0b1020" />
      <circle cx={ex + 0.9} cy={ey - 0.6} r={er * 0.22} fill="#fff" />
    </svg>
  );
}

/** Water, light, sand, plants and bubbles (all CSS). */
function TankBackdrop({ plants, bubbles }: { plants: number; bubbles: number }) {
  return (
    <>
      <span className="nova-w-aquarium-rays" aria-hidden />
      {Array.from({ length: plants }, (_, i) => (
        <svg
          key={i}
          className="nova-w-aquarium-weed"
          viewBox="0 0 12 40"
          style={{ "--x": `${[9, 78, 30, 62][i % 4]}%`, "--h": `${[1, 0.72, 0.58, 0.86][i % 4]}`, "--sway": `${3.6 + i * 0.9}s`, "--hue": `${[140, 160, 120, 150][i % 4]}` } as CSSProperties}
          aria-hidden
        >
          <path d="M6 40 C2 31 9 25 5.5 17 C3 11 7 5 6 0" />
          <path d="M5.8 30 C9.5 28 11 25 10.5 22" />
          <path d="M6.2 20 C2.6 18.5 1.2 15.5 1.6 12.5" />
        </svg>
      ))}
      <svg className="nova-w-aquarium-floor" viewBox="0 0 100 12" preserveAspectRatio="none" aria-hidden>
        <path d="M0 5 Q12 2.5 26 4.2 T54 3.6 T80 4.4 T100 3.4 V12 H0 Z" />
        <ellipse cx="18" cy="8" rx="3" ry="1.6" />
        <ellipse cx="68" cy="7.5" rx="2.4" ry="1.3" />
        <ellipse cx="86" cy="8.6" rx="3.4" ry="1.7" />
      </svg>
      {Array.from({ length: bubbles }, (_, i) => (
        <i key={i} className="nova-w-aquarium-bubble" style={{ "--x": `${[22, 70, 48, 86, 35, 58][i % 6]}%`, "--t": `${3.4 + (i % 3) * 1.1}s`, "--d": `${-i * 1.3}s`, "--s": `${[0.32, 0.22, 0.27, 0.2, 0.3, 0.24][i % 6]}em` } as CSSProperties} />
      ))}
    </>
  );
}

function AquariumTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useWidgetData<AquariumData>(widget.id, AQUARIUM_START, !preview);
  const fish = (Array.isArray(data.fish) && data.fish.length ? data.fish : AQUARIUM_START.fish).slice(0, size === "s" ? 3 : size === "m" ? 5 : MAX_FISH);
  return (
    <TileBox className="nova-w-aquarium">
      <span className="nova-w-aquarium-tank" data-size={size}>
        <TankBackdrop plants={size === "s" ? 2 : 3} bubbles={size === "s" ? 3 : 5} />
        {fish.map((f, i) => {
          const look = fishLook(f.kind);
          const style = {
            "--top": `${12 + ((i * 29 + f.kind * 7) % 50)}%`,
            "--dur": `${(14 - look.speed / 6 + ((i * 5) % 7)).toFixed(1)}s`,
            "--delay": `${-((i * 3.7) % 9).toFixed(1)}s`,
            "--fw": `${((size === "s" ? 1.2 : 1.45) * (look.size / 46)).toFixed(2)}em`,
            "--bob": `${2.4 + (i % 3) * 0.7}s`,
            "--spot": `${((0.15 + i * 0.37) % 1).toFixed(2)}`,
          } as CSSProperties;
          return (
            <span key={f.id} className="nova-w-aquarium-lane" style={style}>
              <span className="nova-w-aquarium-mover">
                <span className="nova-w-aquarium-swimmer">
                  <FishArt kind={f.kind} />
                </span>
              </span>
            </span>
          );
        })}
        <span className="nova-w-aquarium-glass" aria-hidden />
      </span>
    </TileBox>
  );
}

interface Swimmer {
  x: number;
  y: number;
  vx: number;
  vy: number;
  tx: number;
  ty: number;
  face: number;
  dir: number;
  wait: number;
  joy: number;
}
interface Pellet {
  id: number;
  x: number;
  y: number;
  sx: number;
  sy: number;
  rest: number;
  seed: number;
}

const agoText = (at: number, now: number) => {
  const minutes = Math.max(0, Math.round((now - at) / 60_000));
  if (minutes < 1) return "gerade eben";
  if (minutes < 60) return `vor ${minutes} Min.`;
  const hours = Math.round(minutes / 60);
  return hours < 24 ? `vor ${hours} Std.` : `vor ${Math.round(hours / 24)} T.`;
};

function AquariumCard({ widget, preview }: DockWidgetProps) {
  // Feeding is clicked in bursts: kept a moment after the last click.
  const [data, setData] = useWidgetData<AquariumData>(widget.id, AQUARIUM_START, !preview, 800);
  const fish = Array.isArray(data.fish) && data.fish.length ? data.fish : AQUARIUM_START.fish;
  const now = useNow(60_000);
  const tank = useRef<HTMLDivElement>(null);
  const actors = useRef(new Map<string, HTMLElement>());
  const swimmers = useRef(new Map<string, Swimmer>());
  const pellets = useRef<Pellet[]>([]);
  const pelletNodes = useRef(new Map<number, HTMLElement>());
  const nextPellet = useRef(1);
  const [food, setFood] = useState<Pellet[]>([]);
  const fishNow = useRef(fish);
  fishNow.current = fish;

  const sizeOf = () => ({ w: tank.current?.clientWidth || 292, h: tank.current?.clientHeight || 184 });
  /** A fish's place, made the first time it is drawn (somewhere in the water). */
  const swimmerOf = (id: string, index: number) => {
    let s = swimmers.current.get(id);
    if (!s) {
      const { w, h } = sizeOf();
      const x = w * (0.18 + noise(index + 1.5) * 0.64);
      const y = 26 + noise(index * 7 + 3) * (h - 76);
      s = { x, y, vx: 0, vy: 0, tx: x, ty: y, face: index % 2 ? -1 : 1, dir: index % 2 ? -1 : 1, wait: 0, joy: 0 };
      swimmers.current.set(id, s);
    }
    return s;
  };
  const paint = (node: HTMLElement, s: Swimmer, size: number, tilt = 0) => {
    node.style.transform = `translate3d(${(s.x - size / 2).toFixed(1)}px, ${(s.y - size * 0.32).toFixed(1)}px, 0)`;
    const body = node.firstElementChild as HTMLElement | null;
    if (body) body.style.transform = `scaleX(${s.face.toFixed(3)}) rotate(${tilt.toFixed(1)}deg) scale(${(1 + s.joy * 0.14).toFixed(3)})`;
  };

  useEffect(() => {
    const ids = new Set(fish.map((f) => f.id));
    for (const id of swimmers.current.keys()) if (!ids.has(id)) swimmers.current.delete(id);
  }, [fish]);

  useEffect(() => {
    if (typeof requestAnimationFrame !== "function") return;
    const slow = prefersReducedMotion() ? 0.45 : 1;
    let frame = 0;
    let last = performance.now();
    const tick = (t: number) => {
      const dt = Math.min(0.05, Math.max(0, (t - last) / 1000));
      last = t;
      const { w, h } = sizeOf();
      const floor = h - 16;
      let changed = false;
      for (const p of pellets.current) {
        if (p.y < floor) {
          p.y = Math.min(floor, p.y + 24 * dt);
          p.x += Math.sin(t / 420 + p.seed * 6) * 7 * dt;
        } else p.rest += dt;
      }
      const count = pellets.current.length;
      pellets.current = pellets.current.filter((p) => p.rest < 9);
      if (pellets.current.length !== count) changed = true;
      fishNow.current.forEach((f, index) => {
        const look = fishLook(f.kind);
        const s = swimmerOf(f.id, index);
        let speed = look.speed * slow;
        let nearest: Pellet | null = null;
        let best = Infinity;
        for (const p of pellets.current) {
          const d = Math.hypot(p.x - s.x, p.y - s.y);
          if (d < best) {
            best = d;
            nearest = p;
          }
        }
        if (nearest) {
          s.tx = nearest.x;
          s.ty = nearest.y;
          speed *= 2.4;
        } else {
          s.wait -= dt;
          if (s.wait <= 0 || Math.hypot(s.tx - s.x, s.ty - s.y) < 6) {
            s.tx = 26 + Math.random() * (w - 52);
            s.ty = 22 + Math.random() * (floor - 46);
            s.wait = 2.5 + Math.random() * 5;
          }
        }
        const dx = s.tx - s.x;
        const dy = s.ty - s.y;
        const d = Math.hypot(dx, dy) || 1;
        const want = Math.min(speed, d * 1.3);
        const k = Math.min(1, dt * (nearest ? 3.2 : 1.3));
        s.vx += ((dx / d) * want - s.vx) * k;
        s.vy += ((dy / d) * want * 0.65 - s.vy) * k;
        s.x = Math.min(w - 18, Math.max(18, s.x + s.vx * dt));
        s.y = Math.min(floor - 6, Math.max(14, s.y + s.vy * dt));
        if (nearest && best < look.size * 0.42) {
          const eaten = nearest;
          pellets.current = pellets.current.filter((p) => p !== eaten);
          changed = true;
          s.joy = 1;
        }
        s.joy = Math.max(0, s.joy - dt * 1.6);
        if (s.vx > 3) s.dir = 1;
        else if (s.vx < -3) s.dir = -1;
        s.face += (s.dir - s.face) * Math.min(1, dt * 6);
        const node = actors.current.get(f.id);
        if (node) paint(node, s, look.size, Math.max(-16, Math.min(16, (s.vy / Math.max(10, speed)) * 24)));
      });
      for (const p of pellets.current) {
        const node = pelletNodes.current.get(p.id);
        if (node) {
          node.style.transform = `translate3d(${p.x.toFixed(1)}px, ${p.y.toFixed(1)}px, 0)`;
          node.style.opacity = String(clamp01((9 - p.rest) / 2));
        }
      }
      if (changed) setFood([...pellets.current]);
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
    // The loop reads everything through refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const drop = (event: ReactMouseEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const scale = box.width / (event.currentTarget.clientWidth || box.width || 1) || 1;
    const x = (event.clientX - box.left) / scale;
    const y = Math.max(6, (event.clientY - box.top) / scale);
    const added: Pellet[] = [0, 1, 2].map((i) => {
      const px = Math.min(sizeOf().w - 8, Math.max(8, x + (i - 1) * 7 + (Math.random() - 0.5) * 4));
      const py = y + Math.random() * 4;
      return { id: nextPellet.current++, x: px, y: py, sx: px, sy: py, rest: 0, seed: Math.random() };
    });
    pellets.current = [...pellets.current, ...added].slice(-18);
    setFood([...pellets.current]);
    if (!preview) setData((now) => ({ ...AQUARIUM_START, ...now, feeds: (now.feeds ?? 0) + 1, fedAt: Date.now() }));
  };
  const addFish = (kind: number) => {
    if (preview || fish.length >= MAX_FISH) return;
    setData((now) => ({ ...AQUARIUM_START, ...now, fish: [...(now.fish?.length ? now.fish : AQUARIUM_START.fish), { id: `f${Date.now().toString(36)}`, kind }].slice(0, MAX_FISH) }));
  };
  const removeFish = () => {
    if (preview || fish.length <= 1) return;
    setData((now) => ({ ...AQUARIUM_START, ...now, fish: (now.fish?.length ? now.fish : AQUARIUM_START.fish).slice(0, -1) }));
  };
  return (
    <div className="nova-w-card nova-w-aquarium-card">
      <CardHead icon={Fish} title="Aquarium">
        {fish.length} {fish.length === 1 ? "Fisch" : "Fische"}
      </CardHead>
      <div ref={tank} className="nova-w-aquarium-tank nova-w-aquarium-big" onClick={drop} aria-label="Aquarium – klick ins Wasser, um zu füttern">
        <TankBackdrop plants={4} bubbles={6} />
        {food.map((p) => (
          <i
            key={p.id}
            className="nova-w-aquarium-food"
            style={{ transform: `translate3d(${p.sx.toFixed(1)}px, ${p.sy.toFixed(1)}px, 0)` }}
            ref={(node) => {
              if (node) pelletNodes.current.set(p.id, node);
              else pelletNodes.current.delete(p.id);
            }}
          />
        ))}
        {fish.map((f, index) => {
          const look = fishLook(f.kind);
          return (
            <span
              key={f.id}
              className="nova-w-aquarium-actor"
              style={{ width: look.size, height: look.size * 0.64 }}
              ref={(node) => {
                if (node) {
                  actors.current.set(f.id, node);
                  paint(node, swimmerOf(f.id, index), look.size);
                } else actors.current.delete(f.id);
              }}
            >
              <span className="nova-w-aquarium-turner">
                <FishArt kind={f.kind} />
              </span>
            </span>
          );
        })}
        <span className="nova-w-aquarium-glass" aria-hidden />
      </div>
      <div className="nova-w-aquarium-shop">
        <span className="nova-w-aquarium-shop-label">Neuer Fisch</span>
        {FISH_KINDS.map((look, kind) => (
          <button key={look.name} type="button" className="nova-w-aquarium-pick" aria-label={`${look.name} einsetzen`} title={look.name} disabled={fish.length >= MAX_FISH} onClick={() => addFish(kind)}>
            <FishArt kind={kind} />
          </button>
        ))}
        <button type="button" className="nova-w-aquarium-pick nova-w-aquarium-less" aria-label="Einen Fisch zurück ins Meer" title="Einen Fisch zurück ins Meer" disabled={fish.length <= 1} onClick={removeFish}>
          <Minus size={13} />
        </button>
      </div>
      <p className="nova-w-foot">{data.feeds ? `${data.feeds}× gefüttert · zuletzt ${agoText(data.fedAt, now)}` : "Klick ins Wasser – das Futter sinkt, die Fische kommen."}</p>
    </div>
  );
}

export const aquariumWidget = defineWidget<Record<string, unknown>>({
  kind: "aquarium",
  name: "Aquarium",
  description: "Ein kleines Aquarium im Dock: Fische, Blubberblasen, Wasserpflanzen – und Futter auf Klick.",
  category: "fun",
  icon: Fish,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "fische aquarium wasser entspannen deko haustier",
  cardWidth: 320,
  Tile: AquariumTile,
  Card: AquariumCard,
});

// ===========================================================================
// Pflänzchen: water it once a day and watch it grow
// ===========================================================================

interface PlantData {
  /** The day it was first watered (YYYY-MM-DD; "" before). */
  born: string;
  /** Days it was watered. */
  days: string[];
  /** The day its thirst was last shown on the tile. */
  alerted?: string;
}
const PLANT_START: PlantData = { born: "", days: [] };

export const PLANT_STAGES = [
  { name: "Samen", short: "Samen", at: 0, to: "zum Samen" },
  { name: "Keimling", short: "Keimling", at: 1, to: "zum Keimling" },
  { name: "kleine Pflanze", short: "Pflanze", at: 3, to: "zur kleinen Pflanze" },
  { name: "Blüte", short: "Blüte", at: 7, to: "zur Blüte" },
  { name: "in voller Blüte", short: "Blüht!", at: 12, to: "zur vollen Blüte" },
] as const;

export type Thirst = "fresh" | "ok" | "thirsty" | "wilting";
export interface PlantState {
  /** Days it was watered (each one makes it grow). */
  growth: number;
  stage: number;
  /** Waterings to the next stage (null in full bloom). */
  toNext: number | null;
  /** How far into this stage (0–1). */
  into: number;
  /** Days since it was last watered (null: never). */
  since: number | null;
  thirst: Thirst;
  /** How much it lets its leaves hang (0–1): from the third day without water. */
  wilt: number;
  wateredToday: boolean;
  streak: number;
  /** Its day (1 on the first watering; 0 before). */
  age: number;
}

/** How the plant is on `today`. It never dies: water makes it stand up again. */
export function plantState(data: PlantData, today: Date): PlantState {
  const todayStr = todayKey(today);
  const days = [...new Set(Array.isArray(data.days) ? data.days : [])].filter((d) => dateOfKey(d) !== null && d <= todayStr).sort();
  const growth = days.length;
  let stage = 0;
  PLANT_STAGES.forEach((s, i) => {
    if (growth >= s.at) stage = i;
  });
  const nextStage = PLANT_STAGES[stage + 1];
  const here = PLANT_STAGES[stage]!;
  const last = days.length ? dateOfKey(days[days.length - 1]!) : null;
  const since = last ? daysBetween(last, today) : null;
  const thirst: Thirst = since === null ? "thirsty" : since === 0 ? "fresh" : since === 1 ? "ok" : since === 2 ? "thirsty" : "wilting";
  const wilt = since !== null && since >= 3 ? Math.min(1, (since - 2) / 4) : 0;
  const done = new Set(days);
  const cursor = new Date(today.getFullYear(), today.getMonth(), today.getDate());
  if (!done.has(todayKey(cursor))) cursor.setDate(cursor.getDate() - 1);
  let streak = 0;
  while (done.has(todayKey(cursor))) {
    streak++;
    cursor.setDate(cursor.getDate() - 1);
  }
  const born = dateOfKey(data.born || "") ?? (days[0] ? dateOfKey(days[0]) : null);
  return {
    growth,
    stage,
    toNext: nextStage ? nextStage.at - growth : null,
    into: nextStage ? clamp01((growth - here.at) / (nextStage.at - here.at)) : 1,
    since,
    thirst,
    wilt,
    wateredToday: since === 0,
    streak,
    age: born ? Math.max(1, daysBetween(born, today) + 1) : 0,
  };
}

const capitalize = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

const PLANT_MOOD: Record<Thirst, string> = {
  fresh: "Frisch gegossen – danke! 💧",
  ok: "Fühlt sich wohl. Ein Schluck heute wäre schön.",
  thirsty: "Durstig – gieß mich bitte!",
  wilting: "Lässt die Blätter hängen … Wasser hilft sofort.",
};

/** One leaf at the stem: `side` 1 right, −1 left. */
function Leaf({ x, y, side, angle, scale }: { x: number; y: number; side: 1 | -1; angle: number; scale: number }) {
  return (
    <g transform={`translate(${x} ${y}) scale(${side} 1)`}>
      <g className="nova-w-plant-leaf" style={{ "--a": `${angle}deg`, "--s": scale } as CSSProperties}>
        <path className="nova-w-plant-leafbody" d="M0 0 C4 -5.5 12 -6.5 17 -1.2 C12 3.4 5 3.6 0 0 Z" />
        <path className="nova-w-plant-vein" d="M1 -0.2 Q8 -1.6 15.5 -1.2" />
      </g>
    </g>
  );
}

/** The plant in its pot, drawn after how far it has grown and how thirsty it is. */
function PlantArt({ state, wet }: { state: PlantState; wet: boolean }) {
  const { stage, growth } = state;
  const height = [0, 15, 26 + Math.min(8, Math.max(0, growth - 3) * 2), 40, 47][stage] ?? 0;
  const top = 85 - height;
  const leaves: { f: number; side: 1 | -1; angle: number; scale: number }[] =
    stage === 1
      ? [
          { f: 0.96, side: 1, angle: -34, scale: 0.62 },
          { f: 0.96, side: -1, angle: -34, scale: 0.62 },
        ]
      : stage === 2
        ? [
            { f: 0.34, side: 1, angle: -22, scale: 0.8 },
            { f: 0.56, side: -1, angle: -26, scale: 0.78 },
            { f: 0.78, side: 1, angle: -32, scale: 0.66 },
            { f: 0.98, side: -1, angle: -48, scale: 0.5 },
          ]
        : stage >= 3
          ? [
              { f: 0.22, side: 1, angle: -16, scale: 0.95 },
              { f: 0.34, side: -1, angle: -20, scale: 0.92 },
              { f: 0.5, side: 1, angle: -24, scale: 0.84 },
              { f: 0.62, side: -1, angle: -28, scale: 0.8 },
              { f: 0.78, side: 1, angle: -34, scale: 0.62 },
            ]
          : [];
  return (
    <svg className="nova-w-plant-art" viewBox="0 16 100 104" style={{ "--wilt": state.wilt.toFixed(2) } as CSSProperties} data-stage={stage} aria-hidden>
      <ellipse className="nova-w-plant-shadow" cx="50" cy="116.5" rx="22" ry="2.4" />
      {stage > 0 && (
        <g className="nova-w-plant-sway">
          <g className="nova-w-plant-green">
            <path className="nova-w-plant-stem" d={`M50 86 C48.4 ${(85 - height * 0.36).toFixed(1)} 52.2 ${(85 - height * 0.7).toFixed(1)} 50 ${top.toFixed(1)}`} />
            {stage >= 4 && <path className="nova-w-plant-stem nova-w-plant-twig" d={`M50.6 ${(85 - height * 0.62).toFixed(1)} C56 ${(85 - height * 0.7).toFixed(1)} 60 ${(85 - height * 0.78).toFixed(1)} 61 ${(85 - height * 0.86).toFixed(1)}`} />}
            {leaves.map((leaf, i) => (
              <Leaf key={i} x={50 + (leaf.f > 0.9 ? 0 : leaf.side * 0.6)} y={85 - height * leaf.f} side={leaf.side} angle={leaf.angle} scale={leaf.scale} />
            ))}
            {stage >= 3 && (
              <g transform={`translate(50 ${top.toFixed(1)})`}>
                <g className="nova-w-plant-head">
                  {stage === 3 ? (
                    <>
                      <path className="nova-w-plant-sepal" d="M0 1 C-4 -1 -5 -5 -3.6 -7.4 L0 -3 L3.6 -7.4 C5 -5 4 -1 0 1 Z" />
                      <path className="nova-w-plant-bud" d="M0 -1 C-4.6 -4 -4 -11 0 -14 C4 -11 4.6 -4 0 -1 Z" />
                    </>
                  ) : (
                    <>
                      {[0, 60, 120, 180, 240, 300].map((turn) => (
                        <ellipse key={turn} className="nova-w-plant-petal" cx="0" cy="-6.4" rx="4.4" ry="6.6" transform={`rotate(${turn}) translate(0 -0.4)`} />
                      ))}
                      {[30, 90, 150, 210, 270, 330].map((turn) => (
                        <ellipse key={turn} className="nova-w-plant-petal nova-w-plant-petal-in" cx="0" cy="-4.6" rx="2.6" ry="4.4" transform={`rotate(${turn})`} />
                      ))}
                      <circle className="nova-w-plant-heart" r="3.4" />
                      <circle className="nova-w-plant-pollen" cx="-1" cy="-1.1" r="0.7" />
                      <circle className="nova-w-plant-pollen" cx="1.3" cy="0.4" r="0.6" />
                    </>
                  )}
                </g>
              </g>
            )}
            {stage >= 4 && (
              <g transform={`translate(61 ${(85 - height * 0.86).toFixed(1)})`}>
                <g className="nova-w-plant-head nova-w-plant-head-small">
                  <path className="nova-w-plant-bud" d="M0 0 C-3 -2.4 -2.6 -7 0 -9 C2.6 -7 3 -2.4 0 0 Z" />
                </g>
              </g>
            )}
          </g>
        </g>
      )}
      <path className="nova-w-plant-pot" d="M30.5 92 H69.5 L65.4 114.6 Q65 117 62.6 117 H37.4 Q35 117 34.6 114.6 Z" />
      <path className="nova-w-plant-pot-shine" d="M36.4 95.5 L38.8 113" />
      <rect className="nova-w-plant-rim" x="26.5" y="84.5" width="47" height="8.5" rx="2.6" />
      <ellipse className="nova-w-plant-soil" cx="50" cy="86" rx="20.5" ry="2.4" data-wet={wet || undefined} />
      {stage === 0 && (
        <g className="nova-w-plant-seed">
          <ellipse cx="50" cy="84.6" rx="3.8" ry="2.5" />
          <path d="M48.6 83.6 Q50 85.2 51.6 83.4" />
        </g>
      )}
    </svg>
  );
}

function usePlant({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<PlantData>(widget.id, PLANT_START, !preview);
  const now = useNow(60_000);
  return { data, setData, now };
}

/** From this hour on a thirsty plant asks for water (with a badge, once a day). */
const PLANT_ASK_FROM = 8;

/** Whether the plant asks for water now: it was watered before (a new seed waits quietly),
 * it is thirsty, it's day, and it hasn't asked yet today. */
export function plantAsks(state: PlantState, today: Date, alerted: string | undefined): boolean {
  return state.growth > 0 && (state.thirst === "thirsty" || state.thirst === "wilting") && today.getHours() >= PLANT_ASK_FROM && alerted !== todayKey(today);
}

function PlantTile(props: DockWidgetProps) {
  const { data, setData, now } = usePlant(props);
  const state = plantState(data, new Date(now));
  const needs = state.thirst === "thirsty" || state.thirst === "wilting";
  const asks = !props.preview && plantAsks(state, new Date(now), data.alerted);
  useEffect(() => {
    if (!asks) return;
    alertWidget(props.widget.id, { badge: "💧" });
    setData((was) => ({ ...was, alerted: todayKey() }));
  }, [asks, props.widget.id, setData]);
  // Watered (here or in its card): the badge goes.
  useEffect(() => {
    if (!needs && !props.preview) clearWidgetAlert(props.widget.id);
  }, [needs, props.preview, props.widget.id]);
  return (
    <TileBox className="nova-w-plant">
      <span className="nova-w-plant-pot-tile">
        <PlantArt state={state} wet={state.since === 0} />
        {needs && <i className="nova-w-plant-ask" aria-hidden />}
      </span>
      {props.size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{PLANT_STAGES[state.stage]!.short}</b>
          <span className="nova-w-small">{state.wateredToday ? "gegossen ✓" : needs ? "durstig" : state.age ? `Tag ${state.age}` : "neu"}</span>
        </span>
      )}
    </TileBox>
  );
}

function PlantCard(props: DockWidgetProps) {
  const { preview } = props;
  const { data, setData, now } = usePlant(props);
  const today = new Date(now);
  // A picture waters only itself (nothing is kept).
  const [local, setLocal] = useState<PlantData | null>(null);
  const shown = local ?? data;
  const state = plantState(shown, today);
  const [drops, setDrops] = useState(0);
  const [news, setNews] = useState<string | null>(null);
  const water = () => {
    if (state.wateredToday) return;
    const key = todayKey(today);
    const next = (was: PlantData): PlantData => ({ ...was, born: was.born || key, days: [...(Array.isArray(was.days) ? was.days : []).filter((d) => d !== key), key].slice(-400) });
    const after = plantState(next(shown), today);
    if (after.stage > state.stage) setNews(`Neu: ${capitalize(PLANT_STAGES[after.stage]!.name)}! ✨`);
    if (preview) setLocal(next(shown));
    else setData(next);
    setDrops((n) => n + 1);
  };
  const nextStage = PLANT_STAGES[state.stage + 1];
  return (
    <div className="nova-w-card nova-w-plant-card">
      <CardHead icon={Sprout} title="Pflänzchen">
        {state.age ? `Tag ${state.age}` : "neu"}
      </CardHead>
      <div className="nova-w-plant-stage" data-thirst={state.thirst} data-stage={state.stage}>
        <span className="nova-w-plant-glow" aria-hidden />
        <PlantArt state={state} wet={state.since === 0} />
        {drops > 0 && (
          <span key={drops} className="nova-w-plant-rain" aria-hidden>
            <svg className="nova-w-plant-can" viewBox="0 0 40 30">
              <path d="M10 10 H28 V26 Q28 28 26 28 H12 Q10 28 10 26 Z" />
              <path d="M28 13 Q36 9 34 4" className="nova-w-plant-can-handle" />
              <path d="M10 15 L1 9 L2.4 7.4 L11 12 Z" />
              <rect x="13" y="7.6" width="12" height="3" rx="1.5" />
            </svg>
            {[0, 1, 2, 3].map((i) => (
              <i key={i} style={{ "--i": i } as CSSProperties} />
            ))}
            <b className="nova-w-plant-splash" />
          </span>
        )}
        {news && (
          <span key={news} className="nova-w-plant-news">
            {news}
          </span>
        )}
      </div>
      <div className="nova-w-plant-info">
        <b>{capitalize(PLANT_STAGES[state.stage]!.name)}</b>
        <span>{state.growth === 0 ? "Ein Samen in frischer Erde. Gieß ihn, dann keimt er." : PLANT_MOOD[state.thirst]}</span>
      </div>
      {nextStage && state.toNext !== null ? (
        <div className="nova-w-plant-next">
          <span className="nova-w-plant-next-bar">
            <i style={{ width: `${(state.into * 100).toFixed(1)}%` }} />
          </span>
          <span>
            noch {state.toNext}× gießen bis {nextStage.to}
          </span>
        </div>
      ) : (
        <p className="nova-w-foot nova-w-plant-done">{state.thirst === "wilting" ? "Gieß sie, dann strahlt die Blüte wieder." : "Du hast einen grünen Daumen! 🌸"}</p>
      )}
      <div className="nova-w-row nova-w-plant-actions">
        <Btn tone="primary" wide disabled={state.wateredToday} onClick={water}>
          <Droplets size={15} /> {state.wateredToday ? "Heute gegossen" : "Gießen"}
        </Btn>
        <span className="nova-w-plant-facts">
          <span title="Tage in Folge gegossen">🔥 {state.streak}</span>
          <span title="So oft gegossen">💧 {state.growth}</span>
        </span>
      </div>
    </div>
  );
}

export const plantWidget = defineWidget<Record<string, unknown>>({
  kind: "plant",
  name: "Pflänzchen",
  description: "Ein kleines Pflänzchen, das wächst und blüht, wenn du es jeden Tag gießt.",
  category: "fun",
  icon: Sprout,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "pflanze gießen wachsen blume tamagotchi garten grün",
  cardWidth: 280,
  Tile: PlantTile,
  Card: PlantCard,
});

// ===========================================================================
// Schneekugel: a tiny winter night to shake
// ===========================================================================

/** What the globe says: Advent countdown, the holidays, New Year, or just winter; `short` and
 * `shortSub` fit a middle-sized tile. */
export function seasonText(today: Date): { title: string; sub: string; short: string; shortSub: string } {
  const y = today.getFullYear();
  const m = today.getMonth();
  const d = today.getDate();
  const days = (n: number) => `${n} ${n === 1 ? "Tag" : "Tage"}`;
  if (m === 10 || (m === 11 && d < 24)) {
    const n = daysBetween(today, new Date(y, 11, 24));
    return { title: `Noch ${days(n)}`, sub: "bis Heiligabend", short: days(n), shortSub: "bis zum Fest" };
  }
  if (m === 11 && d === 24) return { title: "Frohe Weihnachten!", sub: "Heute ist Heiligabend", short: "Heute!", shortSub: "Heiligabend" };
  if (m === 11 && d <= 26) return { title: "Frohe Weihnachten!", sub: "Schöne Feiertage", short: "Feiertage", shortSub: "Frohes Fest!" };
  if (m === 11 && d === 31) return { title: "Guten Rutsch!", sub: "Heute ist Silvester", short: "Silvester", shortSub: "Guten Rutsch" };
  if (m === 11) return { title: "Guten Rutsch!", sub: `noch ${days(31 - d)} bis Silvester`, short: days(31 - d), shortSub: "bis Silvester" };
  if (m === 0 && d <= 6) return { title: "Frohes neues Jahr!", sub: `Willkommen, ${y}`, short: String(y), shortSub: "Frohes Neues" };
  if (m <= 1) return { title: "Winterzeit", sub: "Schüttel die Kugel", short: "Winter", shortSub: "schüttel mich" };
  return { title: "Ein Stück Winter", sub: "Schüttel die Kugel", short: "Schnee", shortSub: "schüttel mich" };
}

/** Night, moon, a fir tree, two little houses and a snowman (original drawing). */
function WinterScene() {
  return (
    <svg className="nova-w-snowglobe-scene" viewBox="0 0 100 100" aria-hidden>
      <g className="nova-w-snowglobe-stars">
        {[
          [22, 22, 0.9],
          [38, 13, 0.7],
          [56, 19, 0.8],
          [31, 34, 0.6],
          [86, 42, 0.7],
          [14, 45, 0.6],
          [48, 30, 0.5],
        ].map(([x, y, r], i) => (
          <circle key={i} cx={x} cy={y} r={r} style={{ animationDelay: `${-i * 0.7}s` }} />
        ))}
      </g>
      <circle className="nova-w-snowglobe-moonglow" cx="72" cy="26" r="13" />
      <circle cx="72" cy="26" r="7.5" fill="#fef3c7" />
      <circle cx="69.6" cy="24" r="1.6" fill="#fde68a" />
      <circle cx="75" cy="29" r="1.1" fill="#fde68a" />
      <circle cx="74.4" cy="22.4" r="0.8" fill="#fde68a" />
      <path d="M0 66 Q18 56 36 62 T70 58 T100 60 V100 H0 Z" fill="#c7d2fe" opacity="0.26" />
      {/* the fir */}
      <g transform="translate(28 46)">
        <rect x="-1.8" y="23.5" width="3.6" height="4.5" fill="#78350f" />
        <path d="M0 9 L12 24 H-12 Z" fill="#14532d" />
        <path d="M-12 24 Q-9 21.6 -6 23 Q-3 21.2 0 23 Q3 21.2 6 23 Q9 21.6 12 24 Z" fill="#f1f5f9" />
        <path d="M0 3.5 L9.5 16.5 H-9.5 Z" fill="#166534" />
        <path d="M-9.5 16.5 Q-6.5 14.4 -3.2 15.6 Q0 14 3.2 15.6 Q6.5 14.4 9.5 16.5 Z" fill="#f1f5f9" />
        <path d="M0 -2 L7 9 H-7 Z" fill="#15803d" />
        <path d="M-7 9 Q-3.5 7.2 0 8.4 Q3.5 7.2 7 9 Z" fill="#f1f5f9" />
        <path className="nova-w-snowglobe-treestar" d="M0 -6.5 L1.2 -3.6 L4.3 -3.4 L1.9 -1.5 L2.7 1.5 L0 -0.2 L-2.7 1.5 L-1.9 -1.5 L-4.3 -3.4 L-1.2 -3.6 Z" />
        {[
          [-3, 6, "#f87171"],
          [2.6, 4.4, "#60a5fa"],
          [-5, 13, "#fbbf24"],
          [4.4, 12, "#f472b6"],
          [-7, 20.5, "#60a5fa"],
          [0.5, 19, "#fbbf24"],
          [7.4, 20.6, "#f87171"],
        ].map(([x, y, color], i) => (
          <circle key={i} className="nova-w-snowglobe-light" cx={x} cy={y} r="0.95" fill={String(color)} style={{ animationDelay: `${-i * 0.45}s` }} />
        ))}
      </g>
      {/* the big house */}
      <g transform="translate(52 58)">
        <rect x="13" y="-1" width="3" height="6" fill="#7c2d12" />
        <rect x="12.4" y="-2" width="4.2" height="1.8" rx="0.9" fill="#f8fafc" />
        <g className="nova-w-snowglobe-smoke">
          <circle cx="14.5" cy="-4" r="1.4" />
          <circle cx="15.5" cy="-4" r="1.1" />
          <circle cx="14" cy="-4" r="0.9" />
        </g>
        <rect x="0" y="6" width="18" height="14" fill="#a14a2a" />
        <path d="M-2 7.6 L9 -1.2 L20 7.6 Z" fill="#6b2412" />
        <path d="M-2.8 7.4 L9 -2.4 L20.8 7.4 Q15 5.8 9 1.4 Q3 5.8 -2.8 7.4 Z" fill="#f8fafc" />
        <rect className="nova-w-snowglobe-window" x="2.4" y="10" width="4" height="4" rx="0.4" />
        <rect className="nova-w-snowglobe-window" x="11.6" y="10" width="4" height="4" rx="0.4" style={{ animationDelay: "-2.2s" }} />
        <rect x="7.6" y="13" width="2.8" height="7" rx="1.2" fill="#451a03" />
      </g>
      {/* the small house */}
      <g transform="translate(76 65)">
        <rect x="0" y="4" width="13" height="10" fill="#0f766e" />
        <path d="M-1.5 5 L6.5 -1.5 L14.5 5 Z" fill="#134e4a" />
        <path d="M-2.2 4.6 L6.5 -2.4 L15.2 4.6 Q11 3.4 6.5 0.4 Q2 3.4 -2.2 4.6 Z" fill="#f8fafc" />
        <rect className="nova-w-snowglobe-window" x="2" y="7" width="3.4" height="3.4" rx="0.4" style={{ animationDelay: "-1.1s" }} />
        <rect className="nova-w-snowglobe-window" x="7.8" y="7" width="3.4" height="3.4" rx="0.4" style={{ animationDelay: "-3.3s" }} />
      </g>
      <path d="M0 74 Q14 69 30 73 T62 74 T100 72 V100 H0 Z" fill="#f1f5f9" />
      <path d="M0 83 Q25 78 50 82 T100 80 V100 H0 Z" fill="#dbe4f3" />
      {/* the snowman */}
      <g transform="translate(45 75)">
        <circle cx="0" cy="7.2" r="3.6" fill="#f8fafc" />
        <circle cx="0" cy="2.6" r="2.6" fill="#ffffff" />
        <circle cx="0" cy="-1.2" r="1.9" fill="#ffffff" />
        <path d="M0.4 -1 L3 -0.6 L0.4 -0.3 Z" fill="#fb923c" />
        <circle cx="-0.6" cy="-1.7" r="0.3" fill="#1e293b" />
        <circle cx="0.7" cy="-1.7" r="0.3" fill="#1e293b" />
        <path d="M-2 0.4 H2.2 L2.6 1.6 H-2.4 Z" fill="#ef4444" />
      </g>
    </svg>
  );
}

/** Gentle snowfall in CSS (tiles, pictures). */
function CssSnow({ count }: { count: number }) {
  return (
    <span className="nova-w-snowglobe-snow" aria-hidden>
      {Array.from({ length: count }, (_, i) => (
        <i
          key={i}
          style={
            {
              "--x": `${(8 + noise(i + 4) * 84).toFixed(1)}%`,
              "--t": `${(4.5 + noise(i * 2.3) * 4).toFixed(2)}s`,
              "--d": `${(-noise(i * 5.1) * 8).toFixed(2)}s`,
              "--s": `${(0.12 + noise(i * 1.7) * 0.12).toFixed(3)}em`,
              "--sway": `${((noise(i * 3.3) - 0.5) * 0.5).toFixed(2)}em`,
            } as CSSProperties
          }
        />
      ))}
    </span>
  );
}

function Globe({ children, year, globeRef, ...handlers }: { children: ReactNode; year?: number; globeRef?: Ref<HTMLSpanElement> } & HTMLAttributes<HTMLSpanElement>) {
  return (
    <span className="nova-w-snowglobe-globe" ref={globeRef} {...handlers}>
      <span className="nova-w-snowglobe-glass">
        <WinterScene />
        {children}
        <span className="nova-w-snowglobe-shine" aria-hidden />
      </span>
      <span className="nova-w-snowglobe-base" aria-hidden>
        <i>{year ?? ""}</i>
      </span>
    </span>
  );
}

function SnowglobeTile({ size }: DockWidgetProps) {
  const now = useNow(60_000);
  const season = seasonText(new Date(now));
  return (
    <TileBox className="nova-w-snowglobe">
      <Globe>
        <CssSnow count={size === "s" ? 8 : 10} />
      </Globe>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{size === "l" ? season.title : season.short}</b>
          <span className="nova-w-small">{size === "l" ? season.sub : season.shortSub}</span>
        </span>
      )}
    </TileBox>
  );
}

interface Flake {
  x: number;
  y: number;
  vx: number;
  vy: number;
  r: number;
  rest: boolean;
}

function SnowglobeCard({ preview }: DockWidgetProps) {
  const now = useNow(60_000);
  const at = new Date(now);
  const season = seasonText(at);
  const globe = useRef<HTMLSpanElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const flakes = useRef<Flake[]>([]);
  const spin = useRef(0);
  const run = useRef<() => void>(() => {});
  const grab = useRef<{ x: number; y: number; moved: number; id: number } | null>(null);
  const [live, setLive] = useState(false);

  useEffect(() => {
    if (preview) return;
    const el = canvas.current;
    if (!el || typeof requestAnimationFrame !== "function") return;
    let ctx: CanvasRenderingContext2D | null = null;
    try {
      ctx = el.getContext("2d");
    } catch {
      ctx = null;
    }
    if (!ctx) return;
    const pen = ctx;
    setLive(true);
    const size = el.clientWidth || 170;
    const ratio = Math.min(2, window.devicePixelRatio || 1);
    el.width = Math.round(size * ratio);
    el.height = Math.round(size * ratio);
    pen.setTransform(ratio, 0, 0, ratio, 0, 0);
    const radius = size / 2;
    const ground = (x: number) => size * (0.728 + 0.012 * Math.cos((x / size) * Math.PI * 2.2));
    flakes.current = Array.from({ length: 160 }, (_, i) => {
      const a = Math.random() * Math.PI * 2;
      const d = Math.sqrt(Math.random()) * radius * 0.85;
      return { x: radius + Math.cos(a) * d, y: radius + Math.sin(a) * d * 0.8 - radius * 0.15, vx: (Math.random() - 0.5) * 8, vy: Math.random() * 6, r: 0.6 + Math.random() * 1.4 + (i % 11 === 0 ? 0.9 : 0), rest: false };
    });
    let frame = 0;
    let last = 0;
    let running = false;
    let started = 0;
    const draw = () => {
      pen.clearRect(0, 0, size, size);
      pen.fillStyle = "rgba(255, 255, 255, 0.92)";
      pen.beginPath();
      for (const f of flakes.current) {
        pen.moveTo(f.x + f.r, f.y);
        pen.arc(f.x, f.y, f.r, 0, Math.PI * 2);
      }
      pen.fill();
    };
    const step = (t: number) => {
      const dt = last ? Math.min(0.05, (t - last) / 1000) : 0.016;
      last = t;
      if (!started) started = t;
      const swirl = spin.current;
      const calm = Math.abs(swirl) < 0.35;
      let moving = 0;
      for (const f of flakes.current) {
        if (f.rest) continue;
        moving++;
        const dx = f.x - radius;
        const dy = f.y - radius;
        f.vx += (-dy * swirl * 1.3 + (Math.random() - 0.5) * 34 * Math.min(1, Math.abs(swirl))) * dt;
        f.vy += (dx * swirl * 1.3 + 24 * (0.45 + f.r / 3)) * dt;
        const drag = Math.exp(-dt * 2.2);
        f.vx *= drag;
        f.vy *= drag;
        f.x += f.vx * dt;
        f.y += f.vy * dt;
        const ddx = f.x - radius;
        const ddy = f.y - radius;
        const dist = Math.hypot(ddx, ddy) || 1;
        const room = radius - f.r - 1;
        if (dist > room) {
          const nx = ddx / dist;
          const ny = ddy / dist;
          f.x = radius + nx * room;
          f.y = radius + ny * room;
          const dot = f.vx * nx + f.vy * ny;
          if (dot > 0) {
            f.vx -= 1.5 * dot * nx;
            f.vy -= 1.5 * dot * ny;
          }
          // Settled on the glass low down, beside the snowy ground.
          if (calm && f.y > ground(f.x) - 2) f.rest = true;
        }
        if (calm && f.vy > 0 && f.y >= ground(f.x) - f.r) {
          f.y = ground(f.x) - f.r * 0.6 - Math.random() * 1.6;
          f.rest = true;
        }
      }
      spin.current *= Math.exp(-dt * 0.8);
      if (Math.abs(spin.current) < 0.02) spin.current = 0;
      // However it ends: after half a minute all snow lies.
      if (t - started > 30_000) for (const f of flakes.current) f.rest = true;
      draw();
      if (moving > 0) frame = requestAnimationFrame(step);
      else running = false;
    };
    run.current = () => {
      // Every shake gives the snow its half minute anew.
      started = 0;
      if (running) return;
      running = true;
      last = 0;
      frame = requestAnimationFrame(step);
    };
    run.current();
    return () => {
      cancelAnimationFrame(frame);
      running = false;
      run.current = () => {};
    };
  }, [preview]);

  const wobble = (power: number) => {
    if (prefersReducedMotion()) return;
    const turn = 5 + power * 4;
    globe.current?.animate?.(
      [{ transform: "rotate(0deg)" }, { transform: `rotate(${-turn}deg) translateX(-4px)` }, { transform: `rotate(${turn * 0.8}deg) translateX(3px)` }, { transform: `rotate(${-turn * 0.4}deg)` }, { transform: "rotate(0deg)" }],
      { duration: 720, easing: "ease-out" },
    );
  };
  const kick = (mx: number, my: number, power: number) => {
    spin.current = Math.max(-3, Math.min(3, spin.current + (mx >= 0 ? 1 : -1) * 1.4 * power));
    for (const f of flakes.current) {
      f.rest = false;
      f.vx += (Math.random() - 0.5) * 200 * power + mx * 4;
      f.vy -= (30 + Math.random() * 150) * power - my * 4;
    }
    run.current();
  };
  const down = (event: ReactPointerEvent<HTMLSpanElement>) => {
    if (event.button !== 0) return;
    grab.current = { x: event.clientX, y: event.clientY, moved: 0, id: event.pointerId };
    event.currentTarget.setPointerCapture?.(event.pointerId);
  };
  const move = (event: ReactPointerEvent<HTMLSpanElement>) => {
    const g = grab.current;
    if (!g || g.id !== event.pointerId) return;
    const mx = event.clientX - g.x;
    const my = event.clientY - g.y;
    g.x = event.clientX;
    g.y = event.clientY;
    g.moved += Math.abs(mx) + Math.abs(my);
    if (Math.abs(mx) + Math.abs(my) > 3) kick(mx, my, 0.25);
    if (globe.current) globe.current.style.translate = `${Math.max(-8, Math.min(8, mx * 1.4)).toFixed(1)}px ${Math.max(-6, Math.min(6, my * 1.4)).toFixed(1)}px`;
  };
  const up = (event: ReactPointerEvent<HTMLSpanElement>) => {
    const g = grab.current;
    grab.current = null;
    if (globe.current) globe.current.style.translate = "";
    if (!g || g.id !== event.pointerId) return;
    if (g.moved < 8) {
      kick((Math.random() - 0.5) * 2, 0, 1);
      wobble(1);
    }
  };
  return (
    <div className="nova-w-card nova-w-snowglobe-card">
      <CardHead icon={Snowflake} title="Schneekugel" />
      <div className="nova-w-snowglobe-stage">
        <Globe globeRef={globe} year={at.getFullYear()} role="button" aria-label="Schneekugel schütteln" onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
          <canvas ref={canvas} className="nova-w-snowglobe-canvas" data-on={live || undefined} aria-hidden />
          {!live && <CssSnow count={18} />}
        </Globe>
      </div>
      <p className="nova-w-snowglobe-title">
        <b>{season.title}</b>
        <span>{season.sub}</span>
      </p>
      <p className="nova-w-foot nova-w-snowglobe-hint">Klick drauf – oder schüttel sie mit der Maus!</p>
    </div>
  );
}

export const snowglobeWidget = defineWidget<Record<string, unknown>>({
  kind: "snowglobe",
  name: "Schneekugel",
  description: "Eine kleine Winternacht im Glas – schütteln, und der Schnee wirbelt.",
  category: "fun",
  icon: Snowflake,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "winter schnee weihnachten advent deko schneekugel saisonal",
  cardWidth: 290,
  Tile: SnowglobeTile,
  Card: SnowglobeCard,
});

// ===========================================================================
// Umrechner: units, live, the German way
// ===========================================================================

export type UnitKind = "length" | "mass" | "temp" | "area" | "volume" | "speed" | "data" | "time";
interface Unit {
  id: string;
  short: string;
  name: string;
  /** How many of the kind's base unit one is (temperatures: see toKelvin). */
  factor: number;
}

export const UNIT_KINDS: Record<UnitKind, { label: string; pair: [string, string]; units: Unit[] }> = {
  length: {
    label: "Länge",
    pair: ["km", "mi"],
    units: [
      { id: "mm", short: "mm", name: "Millimeter", factor: 0.001 },
      { id: "cm", short: "cm", name: "Zentimeter", factor: 0.01 },
      { id: "m", short: "m", name: "Meter", factor: 1 },
      { id: "km", short: "km", name: "Kilometer", factor: 1000 },
      { id: "in", short: "in", name: "Zoll", factor: 0.0254 },
      { id: "ft", short: "ft", name: "Fuß", factor: 0.3048 },
      { id: "yd", short: "yd", name: "Yard", factor: 0.9144 },
      { id: "mi", short: "mi", name: "Meile", factor: 1609.344 },
      { id: "nmi", short: "sm", name: "Seemeile", factor: 1852 },
    ],
  },
  mass: {
    label: "Gewicht",
    pair: ["kg", "lb"],
    units: [
      { id: "mg", short: "mg", name: "Milligramm", factor: 1e-6 },
      { id: "g", short: "g", name: "Gramm", factor: 0.001 },
      { id: "kg", short: "kg", name: "Kilogramm", factor: 1 },
      { id: "t", short: "t", name: "Tonne", factor: 1000 },
      { id: "ct", short: "ct", name: "Karat", factor: 0.0002 },
      { id: "oz", short: "oz", name: "Unze", factor: 0.028349523125 },
      { id: "lb", short: "lb", name: "Pfund (lb)", factor: 0.45359237 },
      { id: "st", short: "st", name: "Stone", factor: 6.35029318 },
    ],
  },
  temp: {
    label: "Temperatur",
    pair: ["c", "f"],
    units: [
      { id: "c", short: "°C", name: "Grad Celsius", factor: 1 },
      { id: "f", short: "°F", name: "Grad Fahrenheit", factor: 1 },
      { id: "k", short: "K", name: "Kelvin", factor: 1 },
    ],
  },
  area: {
    label: "Fläche",
    pair: ["m2", "ft2"],
    units: [
      { id: "cm2", short: "cm²", name: "Quadratzentimeter", factor: 1e-4 },
      { id: "m2", short: "m²", name: "Quadratmeter", factor: 1 },
      { id: "a", short: "a", name: "Ar", factor: 100 },
      { id: "ha", short: "ha", name: "Hektar", factor: 1e4 },
      { id: "km2", short: "km²", name: "Quadratkilometer", factor: 1e6 },
      { id: "in2", short: "in²", name: "Quadratzoll", factor: 0.00064516 },
      { id: "ft2", short: "ft²", name: "Quadratfuß", factor: 0.09290304 },
      { id: "ac", short: "ac", name: "Acre", factor: 4046.8564224 },
      { id: "pitch", short: "Feld", name: "Fußballfeld (105 × 68 m)", factor: 7140 },
    ],
  },
  volume: {
    label: "Volumen",
    pair: ["l", "galus"],
    units: [
      { id: "ml", short: "ml", name: "Milliliter", factor: 0.001 },
      { id: "cl", short: "cl", name: "Zentiliter", factor: 0.01 },
      { id: "l", short: "l", name: "Liter", factor: 1 },
      { id: "m3", short: "m³", name: "Kubikmeter", factor: 1000 },
      { id: "tsp", short: "TL", name: "Teelöffel", factor: 0.005 },
      { id: "tbsp", short: "EL", name: "Esslöffel", factor: 0.015 },
      { id: "cup", short: "cup", name: "Tasse (US)", factor: 0.2365882365 },
      { id: "floz", short: "fl oz", name: "Flüssigunze (US)", factor: 0.0295735295625 },
      { id: "galus", short: "gal", name: "Gallone (US)", factor: 3.785411784 },
      { id: "galuk", short: "gal UK", name: "Gallone (UK)", factor: 4.54609 },
    ],
  },
  speed: {
    label: "Tempo",
    pair: ["kmh", "mph"],
    units: [
      { id: "ms", short: "m/s", name: "Meter pro Sekunde", factor: 1 },
      { id: "kmh", short: "km/h", name: "Kilometer pro Stunde", factor: 1 / 3.6 },
      { id: "mph", short: "mph", name: "Meilen pro Stunde", factor: 0.44704 },
      { id: "kn", short: "kn", name: "Knoten", factor: 1852 / 3600 },
      { id: "fts", short: "ft/s", name: "Fuß pro Sekunde", factor: 0.3048 },
      { id: "mach", short: "Mach", name: "Mach (bei 20 °C)", factor: 343 },
    ],
  },
  data: {
    label: "Daten",
    pair: ["gb", "gib"],
    units: [
      { id: "bit", short: "bit", name: "Bit", factor: 0.125 },
      { id: "b", short: "B", name: "Byte", factor: 1 },
      { id: "kb", short: "KB", name: "Kilobyte (1000 B)", factor: 1e3 },
      { id: "mb", short: "MB", name: "Megabyte", factor: 1e6 },
      { id: "gb", short: "GB", name: "Gigabyte", factor: 1e9 },
      { id: "tb", short: "TB", name: "Terabyte", factor: 1e12 },
      { id: "kib", short: "KiB", name: "Kibibyte (1024 B)", factor: 1024 },
      { id: "mib", short: "MiB", name: "Mebibyte", factor: 1024 ** 2 },
      { id: "gib", short: "GiB", name: "Gibibyte", factor: 1024 ** 3 },
      { id: "tib", short: "TiB", name: "Tebibyte", factor: 1024 ** 4 },
      { id: "mbit", short: "Mbit", name: "Megabit", factor: 125_000 },
      { id: "gbit", short: "Gbit", name: "Gigabit", factor: 125_000_000 },
    ],
  },
  time: {
    label: "Zeit",
    pair: ["h", "min"],
    units: [
      { id: "ms", short: "ms", name: "Millisekunde", factor: 0.001 },
      { id: "s", short: "s", name: "Sekunde", factor: 1 },
      { id: "min", short: "min", name: "Minute", factor: 60 },
      { id: "h", short: "h", name: "Stunde", factor: 3600 },
      { id: "d", short: "Tag", name: "Tag", factor: 86_400 },
      { id: "wk", short: "Wo.", name: "Woche", factor: 604_800 },
      { id: "mo", short: "Mon.", name: "Monat (Ø)", factor: 2_629_746 },
      { id: "y", short: "Jahr", name: "Jahr (Ø)", factor: 31_556_952 },
    ],
  },
};
const KIND_ORDER = Object.keys(UNIT_KINDS) as UnitKind[];

const unitOf = (kind: UnitKind, id: string) => UNIT_KINDS[kind]?.units.find((u) => u.id === id) ?? null;

const toKelvin = (value: number, unit: string) => (unit === "c" ? value + 273.15 : unit === "f" ? ((value - 32) * 5) / 9 + 273.15 : unit === "k" ? value : null);
const fromKelvin = (kelvin: number, unit: string) => (unit === "c" ? kelvin - 273.15 : unit === "f" ? ((kelvin - 273.15) * 9) / 5 + 32 : unit === "k" ? kelvin : null);

/** `value` in `from` as `to` (null for a unit the kind doesn't have). */
export function convertUnit(value: number, kind: UnitKind, from: string, to: string): number | null {
  if (kind === "temp") {
    const kelvin = toKelvin(value, from);
    return kelvin === null ? null : fromKelvin(kelvin, to);
  }
  const a = unitOf(kind, from);
  const b = unitOf(kind, to);
  if (!a || !b) return null;
  return (value * a.factor) / b.factor;
}

/** A number typed the German way ("1.234,5", "0,25") or the English one ("1234.5"). */
export function parseAmount(text: string): number | null {
  let t = text.trim().replace(/[\s']/g, "").replace(/−/g, "-");
  if (!t) return null;
  if (t.includes(",")) {
    if ((t.match(/,/g) ?? []).length > 1) return null;
    t = t.replace(/\./g, "").replace(",", ".");
  } else if ((t.match(/\./g) ?? []).length > 1 || /^[-+]?[1-9]\d{0,2}\.\d{3}$/.test(t)) {
    // "1.000.000" and "1.500": dots between thousands, as written here.
    t = t.replace(/\./g, "");
  }
  if (!/^[-+]?(\d+\.?\d*|\.\d+)(e[-+]?\d+)?$/i.test(t)) return null;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
}

const SUPERSCRIPT: Record<string, string> = { "-": "⁻", "0": "⁰", "1": "¹", "2": "²", "3": "³", "4": "⁴", "5": "⁵", "6": "⁶", "7": "⁷", "8": "⁸", "9": "⁹" };

/** A result the German way with about `digits` significant digits ("1.609,34", "0,000621371"; "1,5 × 10⁻⁹"). */
export function formatAmount(n: number, digits = 6): string {
  if (!Number.isFinite(n)) return "–";
  if (n === 0) return "0";
  const abs = Math.abs(n);
  if (abs >= 1e15 || abs < 1e-6) {
    const [mantissa, exponent] = n.toExponential(Math.max(0, digits - 3)).split("e");
    const shortMantissa = mantissa!.includes(".") ? mantissa!.replace(/0+$/, "").replace(/\.$/, "") : mantissa!;
    return `${shortMantissa.replace(".", ",")} × 10${[...exponent!.replace("+", "")].map((c) => SUPERSCRIPT[c] ?? c).join("")}`;
  }
  if (abs >= 1) {
    const whole = Math.floor(Math.log10(abs)) + 1;
    return n.toLocaleString("de-DE", { maximumFractionDigits: Math.max(0, digits - whole) });
  }
  return n.toLocaleString("de-DE", { maximumSignificantDigits: digits });
}

/** The rule for a temperature pair ("°F = °C × 1,8 + 32"). */
function temperatureRule(from: string, to: string): string {
  const rules: Record<string, string> = {
    "c-f": "°F = °C × 1,8 + 32",
    "f-c": "°C = (°F − 32) ÷ 1,8",
    "c-k": "K = °C + 273,15",
    "k-c": "°C = K − 273,15",
    "f-k": "K = (°F − 32) ÷ 1,8 + 273,15",
    "k-f": "°F = (K − 273,15) × 1,8 + 32",
  };
  return rules[`${from}-${to}`] ?? "Gleiche Einheit";
}

interface ConvertData {
  kind: UnitKind;
  value: string;
  pairs: Partial<Record<UnitKind, [string, string]>>;
}
const CONVERT_START: ConvertData = { kind: "length", value: "10", pairs: {} };

function useConversion({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<ConvertData>(widget.id, CONVERT_START, !preview, 500);
  const kind: UnitKind = data.kind in UNIT_KINDS ? data.kind : "length";
  const saved = data.pairs?.[kind];
  const fallback = UNIT_KINDS[kind].pair;
  const from = unitOf(kind, saved?.[0] ?? "") ?? unitOf(kind, fallback[0])!;
  const to = unitOf(kind, saved?.[1] ?? "") ?? unitOf(kind, fallback[1])!;
  const value = typeof data.value === "string" ? data.value : CONVERT_START.value;
  const amount = parseAmount(value);
  const result = amount === null ? null : convertUnit(amount, kind, from.id, to.id);
  return { data, setData, kind, from, to, value, amount, result };
}

function ConvertTile(props: DockWidgetProps) {
  const { from, to, amount, result } = useConversion(props);
  if (props.size === "s" || amount === null || result === null) {
    return (
      <TileBox className="nova-w-convert">
        <span className="nova-w-convert-glyph">
          <ArrowLeftRight size="1.3em" />
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox className="nova-w-convert">
      {props.size === "l" && (
        <span className="nova-w-convert-glyph">
          <ArrowLeftRight size="1.3em" />
        </span>
      )}
      <span className="nova-w-stack nova-w-convert-last">
        <span className="nova-w-small">
          {formatAmount(amount, 4)} {from.short} =
        </span>
        <b className="nova-w-big">
          {formatAmount(result, 4)} <small>{to.short}</small>
        </b>
      </span>
    </TileBox>
  );
}

function ConvertCard(props: DockWidgetProps) {
  const { preview, keyboard } = props;
  const { setData, kind, from, to, value, amount, result } = useConversion(props);
  const [picking, setPicking] = useState<"from" | "to" | null>(null);
  const [turns, setTurns] = useState(0);
  const [copied, setCopied] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const setPair = (pair: [string, string]) => setData((now) => ({ ...CONVERT_START, ...now, pairs: { ...now.pairs, [kind]: pair } }));
  const choose = (id: string) => {
    if (picking === "from") setPair(id === to.id ? [id, from.id] : [id, to.id]);
    if (picking === "to") setPair(id === from.id ? [to.id, id] : [from.id, id]);
    setPicking(null);
  };
  const resultText = result === null ? (value.trim() ? "?" : "–") : formatAmount(result);
  const copy = async () => {
    if (preview || result === null) return;
    if (await copyText(formatAmount(result), keyboard)) {
      setCopied(true);
      setTimeout(() => setCopied(false), 1200);
    }
  };
  const one = convertUnit(1, kind, from.id, to.id);
  return (
    <div className="nova-w-card nova-w-convert-card">
      <CardHead icon={ArrowLeftRight} title="Umrechner">
        {picking ? UNIT_KINDS[kind].label : null}
      </CardHead>
      {!picking && (
        <Chips
          label="Größe"
          value={kind}
          options={KIND_ORDER.map((k) => ({ value: k, label: UNIT_KINDS[k].label }))}
          onChange={(next) => setData((now) => ({ ...CONVERT_START, ...now, kind: next }))}
        />
      )}
      <div className="nova-w-convert-box">
        <div className="nova-w-convert-side">
          <span className="nova-w-convert-value">
            <input
              value={value}
              maxLength={24}
              inputMode="decimal"
              aria-label={`Wert in ${from.name}`}
              aria-invalid={(value.trim() !== "" && amount === null) || undefined}
              onPointerDown={takeKeys}
              onFocus={(event) => {
                takeKeys();
                event.target.select();
              }}
              onChange={(event) => setData((now) => ({ ...CONVERT_START, ...now, value: event.target.value }))}
            />
            <small>{from.name}</small>
          </span>
          <button type="button" className="nova-w-convert-unit" aria-expanded={picking === "from"} aria-label={`Von: ${from.name}`} onClick={() => setPicking((p) => (p === "from" ? null : "from"))}>
            {from.short} <ChevronDown size={12} />
          </button>
        </div>
        <button
          type="button"
          className="nova-w-convert-swap"
          aria-label="Einheiten tauschen"
          style={{ "--turn": `${turns * 180}deg` } as CSSProperties}
          onClick={() => {
            setTurns((n) => n + 1);
            setPair([to.id, from.id]);
          }}
        >
          <ArrowUpDown size={14} />
        </button>
        <div className="nova-w-convert-side" data-result>
          <span className="nova-w-convert-value">
            <output aria-live="polite">{resultText}</output>
            <small>{to.name}</small>
          </span>
          <button type="button" className="nova-w-convert-unit" aria-expanded={picking === "to"} aria-label={`Nach: ${to.name}`} onClick={() => setPicking((p) => (p === "to" ? null : "to"))}>
            {to.short} <ChevronDown size={12} />
          </button>
        </div>
      </div>
      {picking && (
        <div className="nova-w-convert-units" role="listbox" aria-label={picking === "from" ? "Von" : "Nach"}>
          {UNIT_KINDS[kind].units.map((unit) => (
            <button key={unit.id} type="button" role="option" aria-selected={(picking === "from" ? from.id : to.id) === unit.id} title={unit.name} onClick={() => choose(unit.id)}>
              <b>{unit.short}</b>
              <span>{unit.name}</span>
            </button>
          ))}
        </div>
      )}
      <div className="nova-w-convert-line">
        <span>{kind === "temp" ? temperatureRule(from.id, to.id) : `1 ${from.short} = ${one === null ? "–" : formatAmount(one)} ${to.short}`}</span>
        <button type="button" className="nova-w-icon-btn" aria-label="Ergebnis kopieren" title="Ergebnis kopieren" disabled={result === null} onClick={() => void copy()}>
          {copied ? <Check size={12} /> : <Copy size={12} />}
        </button>
      </div>
    </div>
  );
}

export const convertWidget = defineWidget<Record<string, unknown>>({
  kind: "convert",
  name: "Umrechner",
  description: "Länge, Gewicht, Temperatur, Fläche, Volumen, Tempo, Daten und Zeit – live umgerechnet.",
  category: "work",
  icon: ArrowLeftRight,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "einheiten umrechnen konverter meter meile celsius fahrenheit kilogramm pfund byte gib",
  cardWidth: 320,
  Tile: ConvertTile,
  Card: ConvertCard,
});

// ===========================================================================
// Passwort: strong passwords and passphrases, made here and kept nowhere
// ===========================================================================

export interface PasswordConfig {
  mode: "chars" | "phrase";
  length: number;
  upper: boolean;
  digits: boolean;
  symbols: boolean;
  /** Leave out characters that look alike (I l 1 | O 0 o). */
  avoidSimilar: boolean;
  words: number;
  separator: string;
  capital: boolean;
  number: boolean;
}
const PASSWORD_DEFAULTS: PasswordConfig = { mode: "chars", length: 20, upper: true, digits: true, symbols: true, avoidSimilar: false, words: 7, separator: "-", capital: true, number: true };

const LOWER = "abcdefghijklmnopqrstuvwxyz";
const UPPER = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS = "0123456789";
const SYMBOLS = "!#$%&*+-=?@^_~.,:;()[]{}<>/|";
export const SIMILAR = "Il1|O0o";

/** Words for passphrases: German, lower case, no umlauts (they type everywhere). */
export const WORDS: readonly string[] = (
  "apfel birne kirsche pflaume traube zitrone melone banane mango ananas karotte tomate gurke zwiebel paprika salat nudel pizza brezel kuchen " +
  "keks honig butter sahne kaffee kakao wasser milch brot waffel torte tiger panda koala zebra giraffe elefant delfin pinguin otter " +
  "biber dachs fuchs hase igel eule adler falke rabe taube schwan ente storch kranich papagei kolibri frosch schnecke libelle biene " +
  "hummel ameise raupe falter wolf luchs hirsch elch krake qualle robbe lama alpaka kamel pony pferd esel ziege schaf katze hund maus " +
  "hamster lachs forelle berg fluss bach meer insel strand wald wiese feld garten hecke park pfad turm burg schloss hafen dorf stadt " +
  "markt platz gasse tunnel kanal quelle wolke regen schnee nebel donner blitz sturm wind sonne mond stern komet planet galaxie himmel " +
  "morgen abend nacht sommer winter herbst tisch stuhl sofa lampe kerze spiegel fenster dach keller treppe teppich kissen decke regal " +
  "schrank koffer tasche rucksack schirm brille kette krone schatz karte kompass anker segel ruder boot schiff rakete ballon drachen " +
  "fahrrad roller auto taxi kutsche schlitten gitarre geige harfe trommel klavier orgel trompete posaune cello banjo melodie lied tanz " +
  "walzer ballett theater kino buch roman gedicht brief feder tinte pinsel farbe skizze statue mosaik puzzle spiel schaukel murmel " +
  "kreisel rose tulpe lilie nelke veilchen lavendel kaktus farn moos efeu eiche buche birke tanne fichte kiefer linde ahorn weide palme " +
  "bambus blatt wurzel zweig knospe samen pilz beere nuss eichel gold silber kupfer eisen kristall diamant rubin saphir smaragd perle " +
  "bernstein marmor granit sand kiesel pirat ritter zauber magier riese zwerg elfe hexe kobold einhorn laterne glocke flagge rahmen " +
  "schaufel hammer zange nagel leiter seil knoten netz korb eimer kanne tasse teller gabel topf pfanne ofen kamin feuer funke flamme " +
  "rauch dampf frost hagel welle ebbe flut reise ausflug picknick urlaub ferien freude traum idee wunder glanz echo rhythmus"
).split(" ");

/** An unbiased whole number below `below` from the system's secure random source. */
export function secureRandom(below: number): number {
  if (!Number.isInteger(below) || below < 1 || below > 0x1_0000_0000) throw new RangeError("below");
  const limit = Math.floor(0x1_0000_0000 / below) * below;
  const cell = new Uint32Array(1);
  for (;;) {
    crypto.getRandomValues(cell);
    // Values past the last whole multiple would favour the small numbers: drawn again.
    if (cell[0]! < limit) return cell[0]! % below;
  }
}

const clampLength = (n: number) => Math.min(64, Math.max(8, Math.round(Number.isFinite(n) ? n : 20)));
const clampWords = (n: number) => Math.min(10, Math.max(3, Math.round(Number.isFinite(n) ? n : 7)));

/** The character groups the options ask for (lower case always). */
export function charGroups(options: Pick<PasswordConfig, "upper" | "digits" | "symbols" | "avoidSimilar">): string[] {
  const groups = [LOWER, options.upper ? UPPER : "", options.digits ? DIGITS : "", options.symbols ? SYMBOLS : ""].filter(Boolean);
  return options.avoidSimilar ? groups.map((g) => [...g].filter((c) => !SIMILAR.includes(c)).join("")) : groups;
}

/** A password: one of each chosen group at least, the rest from all of them, shuffled. */
export function generatePassword(options: Pick<PasswordConfig, "length" | "upper" | "digits" | "symbols" | "avoidSimilar">, random: (below: number) => number = secureRandom): string {
  const groups = charGroups(options);
  const all = groups.join("");
  const length = clampLength(options.length);
  const chars = groups.map((g) => g[random(g.length)]!);
  while (chars.length < length) chars.push(all[random(all.length)]!);
  for (let i = chars.length - 1; i > 0; i--) {
    const j = random(i + 1);
    [chars[i], chars[j]] = [chars[j]!, chars[i]!];
  }
  return chars.join("");
}

/** A passphrase of random words, perhaps capitalised, perhaps with a digit on one of them. */
export function generatePassphrase(options: Pick<PasswordConfig, "words" | "separator" | "capital" | "number">, random: (below: number) => number = secureRandom): string {
  const count = clampWords(options.words);
  const words = Array.from({ length: count }, () => {
    const word = WORDS[random(WORDS.length)]!;
    return options.capital ? word[0]!.toUpperCase() + word.slice(1) : word;
  });
  if (options.number) {
    const at = random(count);
    words[at] = `${words[at]}${random(10)}`;
  }
  return words.join(options.separator);
}

/** How many bits of chance the options give (what an attacker who knows them must guess). */
export function passwordBits(options: PasswordConfig): number {
  if (options.mode === "phrase") {
    const count = clampWords(options.words);
    return count * Math.log2(WORDS.length) + (options.number ? Math.log2(10 * count) : 0);
  }
  return clampLength(options.length) * Math.log2(charGroups(options).join("").length);
}

export function strengthOf(bits: number): { label: string; color: string } {
  if (bits < 40) return { label: "Schwach", color: "#f87171" };
  if (bits < 60) return { label: "Mittel", color: "#fbbf24" };
  if (bits < 80) return { label: "Stark", color: "#4ade80" };
  return { label: "Sehr stark", color: "#5eead4" };
}

/** How long trying half of all possibilities takes at ten billion guesses a second. */
export function crackTime(bits: number): string {
  const seconds = 2 ** Math.max(0, bits - 1) / 1e10;
  const year = 365.25 * 86_400;
  const whole = (n: number) => Math.max(1, Math.round(n)).toLocaleString("de-DE");
  if (seconds < 1) return "sofort";
  if (seconds < 60) return "Sekunden";
  if (seconds < 3600) return `≈ ${whole(seconds / 60)} Min.`;
  if (seconds < 86_400) return `≈ ${whole(seconds / 3600)} Std.`;
  if (seconds < year) return `≈ ${whole(seconds / 86_400)} Tage`;
  const years = seconds / year;
  if (years < 1000) return `≈ ${whole(years)} Jahre`;
  if (years < 1e6) return `≈ ${whole(years / 1e3)} Tsd. Jahre`;
  if (years < 1e9) return `≈ ${whole(years / 1e6)} Mio. Jahre`;
  if (years < 1.38e10) return `≈ ${whole(years / 1e9)} Mrd. Jahre`;
  return "länger, als das Universum alt ist";
}

function PasswordTile({ size }: DockWidgetProps<PasswordConfig>) {
  return (
    <TileBox className="nova-w-password">
      <span className="nova-w-password-glyph">
        <LockKeyhole size="1.3em" />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Passwort</b>
          <span className="nova-w-small">sicher erzeugen</span>
        </span>
      )}
    </TileBox>
  );
}

function PasswordCard({ config, setConfig, keyboard, preview }: DockWidgetProps<PasswordConfig>) {
  const options: PasswordConfig = { ...PASSWORD_DEFAULTS, ...config };
  // The length follows the slider at once; it is kept a moment after it stops.
  const [length, setLength] = useState(clampLength(options.length));
  const keep = useRef(setConfig);
  keep.current = setConfig;
  /** The length last kept (or last come from the settings). */
  const kept = useRef(length);
  useEffect(() => {
    const incoming = clampLength(config.length);
    if (incoming === kept.current) return;
    kept.current = incoming;
    setLength(incoming);
  }, [config.length]);
  useEffect(() => {
    if (length === kept.current) return;
    const timer = setTimeout(() => {
      kept.current = length;
      keep.current({ length });
    }, 350);
    return () => clearTimeout(timer);
  }, [length]);
  // Closed mid-drag: the last length is kept too.
  const latest = useRef(length);
  latest.current = length;
  useEffect(
    () => () => {
      if (latest.current !== kept.current) keep.current({ length: latest.current });
    },
    [],
  );
  const [round, setRound] = useState(0);
  const [copied, setCopied] = useState(false);
  const shown = { ...options, length };
  // Made here, shown here, never kept (only the options are).
  const secret = useMemo(
    () => (shown.mode === "phrase" ? generatePassphrase(shown) : generatePassword(shown)),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [round, shown.mode, shown.length, shown.upper, shown.digits, shown.symbols, shown.avoidSimilar, shown.words, shown.separator, shown.capital, shown.number],
  );
  const bits = passwordBits(shown);
  const strength = strengthOf(bits);
  const copy = async () => {
    if (preview) return;
    if (await copyText(secret, keyboard)) {
      setCopied(true);
      setTimeout(() => setCopied(false), 1400);
    }
  };
  const toggle = (key: "upper" | "digits" | "symbols" | "avoidSimilar" | "capital" | "number", label: string) => (
    <button type="button" className="nova-w-password-opt" aria-pressed={Boolean(options[key])} onClick={() => setConfig({ [key]: !options[key] } as Partial<PasswordConfig>)}>
      <i>
        <Check size={10} strokeWidth={3.4} />
      </i>
      {label}
    </button>
  );
  return (
    <div className="nova-w-card nova-w-password-card">
      <CardHead icon={KeyRound} title="Passwort">
        <span className="nova-w-password-local" title="Entsteht nur hier auf deinem PC und wird nirgends gespeichert.">
          <LockKeyhole size={11} /> nie gespeichert
        </span>
      </CardHead>
      <Chips
        label="Art"
        value={options.mode}
        options={[
          { value: "chars", label: "Zeichen" },
          { value: "phrase", label: "Passphrase" },
        ]}
        onChange={(mode) => setConfig({ mode })}
      />
      <div className="nova-w-password-out">
        <code key={secret} className="nova-w-password-text" data-long={secret.length > 28 || undefined} aria-label="Erzeugtes Passwort">
          {[...secret].map((ch, i) => (
            <span key={i} data-k={/\d/.test(ch) ? "d" : /[A-Za-z]/.test(ch) ? undefined : "s"} style={{ "--i": i } as CSSProperties}>
              {ch}
            </span>
          ))}
        </code>
        <span className="nova-w-password-actions">
          <button type="button" className="nova-w-password-act nova-w-password-spin" aria-label="Neu erzeugen" title="Neu erzeugen" style={{ "--turn": `${round * 360}deg` } as CSSProperties} onClick={() => setRound((n) => n + 1)}>
            <RefreshCw size={14} />
          </button>
          <button type="button" className="nova-w-password-act" data-primary aria-label={copied ? "Kopiert" : "Kopieren"} title={copied ? "Kopiert" : "Kopieren"} onClick={() => void copy()}>
            {copied ? <Check size={14} strokeWidth={3} /> : <Copy size={14} />}
          </button>
        </span>
      </div>
      <div className="nova-w-password-meter" style={{ "--c": strength.color, "--p": `${Math.min(100, (bits / 128) * 100).toFixed(1)}%` } as CSSProperties}>
        <span className="nova-w-password-meter-bar">
          <i />
        </span>
        <span className="nova-w-password-meter-text">
          <b>{strength.label}</b> · {Math.round(bits)} Bit
          <span title="So lange bräuchte ein Angreifer im Schnitt bei zehn Milliarden Versuchen pro Sekunde">Knacken: {crackTime(bits)}</span>
        </span>
      </div>
      {options.mode === "chars" ? (
        <>
          <label className="nova-w-password-length">
            <span>Länge</span>
            <input type="range" min={8} max={64} value={length} aria-label="Länge" style={{ "--p": `${(((length - 8) / 56) * 100).toFixed(1)}%` } as CSSProperties} onChange={(event) => setLength(clampLength(Number(event.target.value)))} />
            <b>{length}</b>
          </label>
          <div className="nova-w-password-opts">
            {toggle("upper", "Großbuchstaben")}
            {toggle("digits", "Ziffern")}
            {toggle("symbols", "Sonderzeichen")}
            {toggle("avoidSimilar", "Ähnliche vermeiden")}
          </div>
        </>
      ) : (
        <>
          <Stepper label="Wörter" value={clampWords(options.words)} min={3} max={10} onChange={(words) => setConfig({ words })} />
          <div className="nova-w-password-sep">
            <span>Trenner</span>
            <Chips
              label="Trenner"
              value={options.separator}
              options={[
                { value: "-", label: "-" },
                { value: ".", label: "." },
                { value: "_", label: "_" },
                { value: " ", label: "␣" },
              ]}
              onChange={(separator) => setConfig({ separator })}
            />
          </div>
          <div className="nova-w-password-opts">
            {toggle("capital", "Großschreiben")}
            {toggle("number", "Mit Zahl")}
          </div>
        </>
      )}
    </div>
  );
}

export const passwordWidget = defineWidget<PasswordConfig>({
  kind: "password",
  name: "Passwort",
  description: "Starke Passwörter und Passphrasen auf Knopfdruck – sicher erzeugt, nirgends gespeichert.",
  category: "work",
  icon: KeyRound,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: PASSWORD_DEFAULTS,
  keywords: "passwort generator passphrase sicherheit zufall kennwort",
  cardWidth: 320,
  Tile: PasswordTile,
  Card: PasswordCard,
});
