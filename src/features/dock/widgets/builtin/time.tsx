import { CalendarDays, ChevronLeft, ChevronRight, Flag, Globe2, Hourglass, Moon, Pause, Play, Plus, RotateCcw, SkipForward, Sun, Target, Timer, X } from "lucide-react";
import { useEffect, useRef, useState, type WheelEvent, type CSSProperties } from "react";
import { Btn, CardHead, Chips, Ring, Stepper, TileBox } from "../kit";
import { alertWidget, chime, formatSpan, todayKey, useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import { type NovaAgendaItem, openNovaPage, useNovaAgenda } from "./nova";
import "./time.css";

const MINUTE = 60_000;
const DAY = 86_400_000;

// ---------------------------------------------------------------------------
// Fokus: rounds of focus and pause
// ---------------------------------------------------------------------------

type Phase = "focus" | "pause" | "long";
interface FocusConfig {
  focus: number;
  pause: number;
  long: number;
  rounds: number;
}
interface FocusData {
  phase: Phase;
  /** Running: when this phase ends. */
  endsAt: number | null;
  /** Paused: what is left of it. */
  left: number | null;
  /** The round of focus (1 to `rounds`). */
  round: number;
  /** A phase just ended: the tile glows until it is looked at. */
  ringing: boolean;
  /** Focused time per day (YYYY-MM-DD), the last five weeks. */
  log?: Record<string, FocusDay>;
}
interface FocusDay {
  /** Focus phases run to their end. */
  rounds: number;
  /** Time focused, ended phases and the part of ones left early. */
  ms: number;
}

const PHASES: Record<Phase, { label: string; color: string }> = {
  focus: { label: "Fokus", color: "#ff8a65" },
  pause: { label: "Pause", color: "#5eead4" },
  long: { label: "Lange Pause", color: "#a78bfa" },
};
const FOCUS_START: FocusData = { phase: "focus", endsAt: null, left: null, round: 1, ringing: false };

const lengthOf = (config: FocusConfig, phase: Phase) => (phase === "focus" ? config.focus : phase === "pause" ? config.pause : config.long) * MINUTE;
const leftOf = (data: FocusData, config: FocusConfig, now: number) => (data.endsAt !== null ? Math.max(0, data.endsAt - now) : (data.left ?? lengthOf(config, data.phase)));

/** After a phase: focus → (short or, after the last round, long) pause → focus of the next round. */
export function nextFocusPhase(data: FocusData, config: FocusConfig): FocusData {
  if (data.phase === "focus") return { ...data, phase: data.round >= config.rounds ? "long" : "pause", endsAt: null, left: null };
  return { ...data, phase: "focus", round: data.phase === "long" ? 1 : data.round + 1, endsAt: null, left: null };
}

const LOG_DAYS = 35;

/** `ms` of focus (and a round, when one ran to its end) counted on `day`; days older than five
 * weeks go. */
export function creditFocus(log: Record<string, FocusDay> | undefined, day: string, ms: number, round: boolean): Record<string, FocusDay> {
  const next = { ...log };
  const focused = Math.max(0, Math.round(Number.isFinite(ms) ? ms : 0));
  if (!focused && !round) return next;
  const was = next[day] ?? { rounds: 0, ms: 0 };
  next[day] = { rounds: was.rounds + (round ? 1 : 0), ms: was.ms + focused };
  const days = Object.keys(next).sort();
  for (const old of days.slice(0, Math.max(0, days.length - LOG_DAYS))) delete next[old];
  return next;
}

/** Today and this week (from Monday): rounds and time; the week's days for its bars. */
export function focusStats(log: Record<string, FocusDay> | undefined, today: Date) {
  const empty: FocusDay = { rounds: 0, ms: 0 };
  const monday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - ((today.getDay() + 6) % 7));
  const now = todayKey(today);
  const days = Array.from({ length: 7 }, (_, i) => {
    const key = todayKey(new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + i));
    return { key, label: WEEKDAYS[i]!, ms: log?.[key]?.ms ?? 0, today: key === now };
  });
  const week = days.reduce((sum, day) => ({ rounds: sum.rounds + (log?.[day.key]?.rounds ?? 0), ms: sum.ms + day.ms }), empty);
  return { today: log?.[now] ?? empty, week, days };
}

/** "0 Min.", "25 Min.", "1 Std. 15 Min.", "2 Std." */
export function focusTime(ms: number): string {
  const minutes = Math.floor(Math.max(0, ms) / MINUTE);
  if (minutes < 60) return `${minutes} Min.`;
  const rest = minutes % 60;
  return `${Math.floor(minutes / 60)} Std.${rest ? ` ${rest} Min.` : ""}`;
}

/** What the notification says when a phase is over (`round`: the round it was in). */
export function focusMessage(ended: Phase, round: number, config: FocusConfig): string {
  if (ended === "focus") return round >= config.rounds ? `Alle ${config.rounds} Runden geschafft! Gönn dir ${config.long} Minuten lange Pause.` : `Runde ${round} geschafft – jetzt ${config.pause} ${config.pause === 1 ? "Minute" : "Minuten"} Pause.`;
  if (ended === "pause") return `Pause vorbei – auf in Runde ${round + 1}.`;
  return "Lange Pause vorbei – bereit für die nächste Runde?";
}

function useFocus({ widget, config, preview }: DockWidgetProps<FocusConfig>) {
  const [data, setData] = useWidgetData<FocusData>(widget.id, FOCUS_START, !preview);
  const running = data.endsAt !== null;
  const now = useNow(1000, running);
  const left = leftOf(data, config, now);
  return { data, setData, running, left, total: lengthOf(config, data.phase) };
}

function FocusTile(props: DockWidgetProps<FocusConfig>) {
  const { data, setData, running, left, total } = useFocus(props);
  const { size, preview, config, widget } = props;
  // The phase ran out: the next one waits, the tile glows and chimes, a finished round of focus
  // is counted and NOVA says so (once, in the dock itself: the phase moves on, and this end is
  // remembered against a second run of the effect).
  const announced = useRef<number | null>(null);
  useEffect(() => {
    if (preview || !running || left > 0 || data.endsAt === null || announced.current === data.endsAt) return;
    const endedAt = data.endsAt;
    announced.current = endedAt;
    const { phase: ended, round } = data;
    setData((now) => {
      if (now.endsAt !== endedAt) return now;
      const next = { ...nextFocusPhase(now, config), ringing: true };
      return now.phase === "focus" ? { ...next, log: creditFocus(now.log, todayKey(new Date(endedAt)), lengthOf(config, "focus"), true) } : next;
    });
    chime(2);
    alertWidget(widget.id, { badge: true, title: ended === "focus" ? "Fokus geschafft" : "Pause vorbei", message: focusMessage(ended, round, config), preview });
  }, [preview, running, left, config, setData, data, widget.id]);
  const phase = PHASES[data.phase];
  return (
    <TileBox className="nova-w-focus" style={{ "--w-color": phase.color } as CSSProperties}>
      <span className="nova-w-glow" data-on={data.ringing || undefined} aria-hidden />
      <Ring value={1 - left / total} color={phase.color} size={size === "s" ? 3 : 2.9}>
        {size === "s" ? <b className="nova-w-num">{Math.ceil(left / MINUTE)}</b> : running ? <Pause size="1em" fill="currentColor" /> : <Play size="1em" fill="currentColor" />}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{formatSpan(left)}</b>
          <span className="nova-w-small">{phase.label}</span>
        </span>
      )}
      {size === "l" && (
        <span className="nova-w-dots" aria-hidden>
          {Array.from({ length: config.rounds }, (_, i) => (
            <i key={i} data-on={i < data.round - (data.phase === "focus" ? 1 : 0) || undefined} />
          ))}
        </span>
      )}
    </TileBox>
  );
}

function FocusCard(props: DockWidgetProps<FocusConfig>) {
  const { data, setData, running, left, total } = useFocus(props);
  const { config, setConfig, preview } = props;
  useEffect(() => {
    if (data.ringing) setData((now) => ({ ...now, ringing: false }));
  }, [data.ringing, setData]);
  const phase = PHASES[data.phase];
  // Leaving a focus phase early (skipped, reset, another phase chosen): the time focused counts.
  const leave = (now: FocusData, then: FocusData): FocusData => {
    if (now.phase !== "focus") return then;
    const focused = lengthOf(config, "focus") - leftOf(now, config, Date.now());
    return focused >= 1000 ? { ...then, log: creditFocus(now.log, todayKey(), focused, false) } : then;
  };
  const stats = focusStats(preview && !data.log ? SAMPLE_FOCUS_LOG() : data.log, new Date(useNow(60_000)));
  const most = Math.max(...stats.days.map((day) => day.ms), 1);
  const toggle = () => setData((now) => (now.endsAt !== null ? { ...now, endsAt: null, left: Math.max(0, now.endsAt - Date.now()) } : { ...now, endsAt: Date.now() + leftOf(now, config, Date.now()), left: null }));
  return (
    // Another phase ends the one under way: then the arrow keys only go to it, Enter chooses it.
    <div className="nova-w-card nova-w-focus-card" data-arrows={running || left < total ? "focus" : undefined} style={{ "--w-color": phase.color } as CSSProperties}>
      <CardHead icon={Target} title="Fokus">
        Runde {data.round} von {config.rounds}
      </CardHead>
      <Chips label="Phase" value={data.phase} options={(Object.keys(PHASES) as Phase[]).map((value) => ({ value, label: PHASES[value].label }))} onChange={(value) => setData((now) => leave(now, { ...now, phase: value, endsAt: null, left: null }))} />
      <div className="nova-w-center">
        <Ring value={1 - left / total} color={phase.color} size={10} width={2.4}>
          <span className="nova-w-stack nova-w-center-text">
            <b className="nova-w-huge">{formatSpan(left)}</b>
            <span className="nova-w-small">{running ? phase.label : left < total ? "Angehalten" : "Bereit"}</span>
          </span>
        </Ring>
      </div>
      <div className="nova-w-row nova-w-row-center">
        <Btn label="Zurücksetzen" round onClick={() => setData((now) => leave(now, { ...now, endsAt: null, left: null }))}>
          <RotateCcw size={15} />
        </Btn>
        <Btn tone="primary" wide onClick={toggle}>
          {running ? <Pause size={15} fill="currentColor" /> : <Play size={15} fill="currentColor" />}
          {running ? "Pause" : left < total ? "Weiter" : "Start"}
        </Btn>
        <Btn label="Überspringen" round onClick={() => setData((now) => leave(now, nextFocusPhase(now, config)))}>
          <SkipForward size={15} />
        </Btn>
      </div>
      <div className="nova-w-split">
        <Stepper label="Fokus" value={config.focus} min={5} max={90} step={5} format={(v) => `${v} min`} onChange={(focus) => setConfig({ focus })} />
        <Stepper label="Pause" value={config.pause} min={1} max={30} format={(v) => `${v} min`} onChange={(pause) => setConfig({ pause })} />
      </div>
      <div className="nova-w-focus-stats">
        <span className="nova-w-focus-stat">
          <span>Heute</span>
          <b>
            {stats.today.rounds} {stats.today.rounds === 1 ? "Runde" : "Runden"}
          </b>
          <span>{focusTime(stats.today.ms)}</span>
        </span>
        <span className="nova-w-focus-stat">
          <span>Diese Woche</span>
          <b>
            {stats.week.rounds} {stats.week.rounds === 1 ? "Runde" : "Runden"}
          </b>
          <span>{focusTime(stats.week.ms)}</span>
        </span>
        <span className="nova-w-focus-week" role="img" aria-label={`Fokus diese Woche: ${stats.days.map((day) => `${day.label} ${focusTime(day.ms)}`).join(", ")}`}>
          {stats.days.map((day) => (
            <span key={day.key} data-today={day.today || undefined} title={`${day.label}: ${focusTime(day.ms)}`}>
              <i style={{ height: `${day.ms ? Math.max(8, (day.ms / most) * 100) : 0}%` }} />
              <em>{day.label.charAt(0)}</em>
            </span>
          ))}
        </span>
      </div>
    </div>
  );
}

/** For the gallery's picture of the card: a good week so far. */
const SAMPLE_FOCUS_LOG = (): Record<string, FocusDay> => {
  const log: Record<string, FocusDay> = {};
  const today = new Date();
  [4, 2, 5, 3, 1].forEach((rounds, i) => {
    const day = new Date(today.getFullYear(), today.getMonth(), today.getDate() - i);
    log[todayKey(day)] = { rounds, ms: rounds * 25 * MINUTE };
  });
  return log;
};

export const focusWidget = defineWidget<FocusConfig>({
  kind: "focus",
  name: "Fokus",
  description: "Arbeiten in Runden: 25 Minuten Fokus, dann Pause. Mit Gong und deiner Woche.",
  category: "time",
  icon: Target,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { focus: 25, pause: 5, long: 15, rounds: 4 },
  keywords: "pomodoro konzentration lernen arbeit runde",
  cardWidth: 312,
  Tile: FocusTile,
  Card: FocusCard,
});

// ---------------------------------------------------------------------------
// Timer
// ---------------------------------------------------------------------------

interface TimerConfig {
  minutes: number;
}
interface TimerData {
  endsAt: number | null;
  left: number | null;
  /** How long this run is (ms). */
  total: number | null;
  ringing: boolean;
}
const TIMER_START: TimerData = { endsAt: null, left: null, total: null, ringing: false };

function useTimer({ widget, config, preview }: DockWidgetProps<TimerConfig>) {
  const [data, setData] = useWidgetData<TimerData>(widget.id, TIMER_START, !preview);
  const running = data.endsAt !== null;
  const now = useNow(250, running);
  const total = data.total ?? config.minutes * MINUTE;
  const left = running ? Math.max(0, data.endsAt! - now) : (data.left ?? total);
  return { data, setData, running, left, total };
}

/** "45 Sekunden", "1 Minute", "5 Minuten", "1 Std. 30 Min." */
export function timerSpan(ms: number): string {
  const seconds = Math.max(1, Math.round(ms / 1000));
  if (seconds < 60) return `${seconds} ${seconds === 1 ? "Sekunde" : "Sekunden"}`;
  if (seconds % 60) return formatSpan(seconds * 1000);
  const minutes = seconds / 60;
  if (minutes < 60) return `${minutes} ${minutes === 1 ? "Minute" : "Minuten"}`;
  return focusTime(minutes * MINUTE);
}

function TimerTile(props: DockWidgetProps<TimerConfig>) {
  const { data, setData, running, left, total } = useTimer(props);
  const { size, preview, setConfig, config, widget } = props;
  // Done: the tile glows and chimes, and NOVA says so (once: the timer stops, and this end is
  // remembered against a second run of the effect).
  const announced = useRef<number | null>(null);
  useEffect(() => {
    if (preview || !running || left > 0 || data.endsAt === null || announced.current === data.endsAt) return;
    announced.current = data.endsAt;
    setData({ ...TIMER_START, ringing: true });
    chime(3);
    alertWidget(widget.id, { badge: true, title: "Timer abgelaufen", message: `Dein Timer über ${timerSpan(total)} ist abgelaufen.`, preview });
  }, [preview, running, left, setData, data.endsAt, total, widget.id]);
  // The wheel sets the minutes while it is not running.
  const onWheel = (event: WheelEvent) => {
    if (running || preview) return;
    event.stopPropagation();
    const minutes = Math.min(180, Math.max(1, config.minutes + (event.deltaY < 0 ? 1 : -1)));
    setConfig({ minutes });
    setData(TIMER_START);
  };
  const idle = !running && data.left === null;
  return (
    <TileBox className="nova-w-timer">
      <span className="nova-w-glow" data-on={data.ringing || undefined} aria-hidden />
      <span onWheel={onWheel} className="nova-w-fill">
        <Ring value={idle ? 0 : 1 - left / total} color="#fbbf24" size={size === "s" ? 3 : 2.9}>
          {size === "s" ? idle ? <Hourglass size="1.2em" /> : <b className="nova-w-num">{left >= MINUTE ? Math.ceil(left / MINUTE) : Math.ceil(left / 1000)}</b> : <Hourglass size="1.1em" />}
        </Ring>
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-big">{data.ringing ? "Fertig" : formatSpan(left)}</b>
            <span className="nova-w-small">{running ? "läuft" : idle ? "Timer" : "angehalten"}</span>
          </span>
        )}
      </span>
    </TileBox>
  );
}

const TIMER_PRESETS = [1, 3, 5, 10, 15, 30, 60] as const;

function TimerCard(props: DockWidgetProps<TimerConfig>) {
  const { data, setData, running, left, total } = useTimer(props);
  const { config, setConfig } = props;
  useEffect(() => {
    if (data.ringing) setData((now) => ({ ...now, ringing: false }));
  }, [data.ringing, setData]);
  const start = () => setData((now) => ({ ...now, endsAt: Date.now() + (now.left ?? config.minutes * MINUTE), total: now.total ?? config.minutes * MINUTE, left: null, ringing: false }));
  const pause = () => setData((now) => ({ ...now, endsAt: null, left: Math.max(0, (now.endsAt ?? Date.now()) - Date.now()) }));
  const add = (ms: number) =>
    setData((now) => {
      if (now.endsAt !== null) return { ...now, endsAt: Math.max(Date.now() + 1000, now.endsAt + ms), total: Math.max(1000, (now.total ?? 0) + ms) };
      const base = now.left ?? config.minutes * MINUTE;
      const next = Math.min(180 * MINUTE, Math.max(10_000, base + ms));
      return { ...now, left: next, total: next };
    });
  return (
    // Another length throws away the one under way: then the arrow keys only go to it, Enter chooses it.
    <div className="nova-w-card" data-arrows={running || data.left !== null ? "focus" : undefined}>
      <CardHead icon={Hourglass} title="Timer" />
      <div className="nova-w-center">
        <Ring value={data.left === null && !running ? 0 : 1 - left / total} color="#fbbf24" size={10} width={2.4}>
          <span className="nova-w-stack nova-w-center-text">
            <b className="nova-w-huge">{formatSpan(left)}</b>
            <span className="nova-w-small">{running ? "läuft" : data.left !== null ? "angehalten" : "bereit"}</span>
          </span>
        </Ring>
      </div>
      <Chips
        label="Dauer"
        value={data.left === null && !running ? config.minutes : null}
        options={TIMER_PRESETS.map((value) => ({ value, label: value === 60 ? "1 Std." : `${value} min` }))}
        onChange={(minutes) => {
          setConfig({ minutes });
          setData(TIMER_START);
        }}
      />
      <div className="nova-w-row nova-w-row-center">
        <Btn label="Eine Minute weniger" round onClick={() => add(-MINUTE)}>
          −1
        </Btn>
        {running ? (
          <Btn tone="primary" wide onClick={pause}>
            <Pause size={15} fill="currentColor" /> Pause
          </Btn>
        ) : (
          <Btn tone="primary" wide onClick={start}>
            <Play size={15} fill="currentColor" /> {data.left !== null ? "Weiter" : "Start"}
          </Btn>
        )}
        <Btn label="Eine Minute mehr" round onClick={() => add(MINUTE)}>
          +1
        </Btn>
        <Btn label="Zurücksetzen" round onClick={() => setData(TIMER_START)}>
          <RotateCcw size={15} />
        </Btn>
      </div>
    </div>
  );
}

export const timerWidget = defineWidget<TimerConfig>({
  kind: "timer",
  name: "Timer",
  description: "Eieruhr mit Gong und Nachricht. Mausrad auf der Kachel stellt die Minuten.",
  category: "time",
  icon: Hourglass,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { minutes: 5 },
  keywords: "eieruhr countdown kurzzeitwecker wecker",
  cardWidth: 290,
  Tile: TimerTile,
  Card: TimerCard,
});

// ---------------------------------------------------------------------------
// Stoppuhr
// ---------------------------------------------------------------------------

interface WatchData {
  startedAt: number | null;
  /** Time measured before the current run. */
  before: number;
  /** Each lap's end, as time measured. */
  laps: number[];
}
const WATCH_START: WatchData = { startedAt: null, before: 0, laps: [] };

function useWatch({ widget, preview }: DockWidgetProps, tick: number) {
  const [data, setData] = useWidgetData<WatchData>(widget.id, WATCH_START, !preview);
  const running = data.startedAt !== null;
  const now = useNow(tick, running);
  const elapsed = data.before + (running ? now - data.startedAt! : 0);
  return { data, setData, running, elapsed };
}

function WatchTile(props: DockWidgetProps) {
  const { running, elapsed } = useWatch(props, 1000);
  return (
    <TileBox className="nova-w-watch">
      <Ring value={(elapsed % MINUTE) / MINUTE} color="#38bdf8" size={props.size === "s" ? 3 : 2.9} width={2.6}>
        {props.size === "s" ? <b className="nova-w-num nova-w-num-small">{elapsed >= MINUTE ? `${Math.floor(elapsed / MINUTE)}′` : Math.floor(elapsed / 1000)}</b> : <Timer size="1.1em" />}
      </Ring>
      {props.size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{formatSpan(elapsed)}</b>
          <span className="nova-w-small">{running ? "läuft" : elapsed ? "gestoppt" : "Stoppuhr"}</span>
        </span>
      )}
    </TileBox>
  );
}

function WatchCard(props: DockWidgetProps) {
  const { data, setData, running, elapsed } = useWatch(props, 47);
  const laps = data.laps.map((end, i) => ({ n: i + 1, time: end - (data.laps[i - 1] ?? 0), end }));
  const times = laps.map((lap) => lap.time);
  const best = times.length > 1 ? Math.min(...times) : null;
  const worst = times.length > 1 ? Math.max(...times) : null;
  return (
    <div className="nova-w-card">
      <CardHead icon={Timer} title="Stoppuhr" />
      <b className="nova-w-display">{formatSpan(elapsed, 2)}</b>
      <div className="nova-w-row nova-w-row-center">
        {running ? (
          <Btn label="Runde" round onClick={() => setData((now) => ({ ...now, laps: now.laps.length >= 99 ? now.laps : [...now.laps, now.before + (Date.now() - (now.startedAt ?? Date.now()))] }))}>
            <Flag size={15} />
          </Btn>
        ) : (
          <Btn label="Zurücksetzen" round disabled={elapsed === 0} onClick={() => setData(WATCH_START)}>
            <RotateCcw size={15} />
          </Btn>
        )}
        <Btn tone={running ? "danger" : "primary"} wide onClick={() => setData((now) => (now.startedAt !== null ? { ...now, startedAt: null, before: now.before + Date.now() - now.startedAt } : { ...now, startedAt: Date.now() }))}>
          {running ? <Pause size={15} fill="currentColor" /> : <Play size={15} fill="currentColor" />}
          {running ? "Stopp" : elapsed ? "Weiter" : "Start"}
        </Btn>
      </div>
      {laps.length > 0 && (
        <ol className="nova-w-laps">
          {[...laps].reverse().map((lap) => (
            <li key={lap.n} data-best={lap.time === best || undefined} data-worst={lap.time === worst || undefined}>
              <span>Runde {lap.n}</span>
              <b>{formatSpan(lap.time, 2)}</b>
              <span>{formatSpan(lap.end, 2)}</span>
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}

export const stopwatchWidget = defineWidget<Record<string, unknown>>({
  kind: "stopwatch",
  name: "Stoppuhr",
  description: "Auf die Hundertstel, mit Runden – die schnellste grün, die langsamste rot.",
  category: "time",
  icon: Timer,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "zeit messen runden lap",
  cardWidth: 280,
  Tile: WatchTile,
  Card: WatchCard,
});

// ---------------------------------------------------------------------------
// Weltuhr
// ---------------------------------------------------------------------------

export const CITIES: readonly { zone: string; name: string; short: string }[] = [
  { zone: "Pacific/Honolulu", name: "Honolulu", short: "HNL" },
  { zone: "America/Los_Angeles", name: "Los Angeles", short: "LA" },
  { zone: "America/Denver", name: "Denver", short: "DEN" },
  { zone: "America/Mexico_City", name: "Mexiko-Stadt", short: "MEX" },
  { zone: "America/Chicago", name: "Chicago", short: "CHI" },
  { zone: "America/New_York", name: "New York", short: "NYC" },
  { zone: "America/Toronto", name: "Toronto", short: "YYZ" },
  { zone: "America/Sao_Paulo", name: "São Paulo", short: "SAO" },
  { zone: "Atlantic/Reykjavik", name: "Reykjavík", short: "REK" },
  { zone: "Europe/London", name: "London", short: "LDN" },
  { zone: "Europe/Lisbon", name: "Lissabon", short: "LIS" },
  { zone: "Europe/Berlin", name: "Berlin", short: "BER" },
  { zone: "Europe/Paris", name: "Paris", short: "PAR" },
  { zone: "Europe/Madrid", name: "Madrid", short: "MAD" },
  { zone: "Europe/Rome", name: "Rom", short: "ROM" },
  { zone: "Europe/Vienna", name: "Wien", short: "VIE" },
  { zone: "Europe/Zurich", name: "Zürich", short: "ZRH" },
  { zone: "Europe/Athens", name: "Athen", short: "ATH" },
  { zone: "Europe/Istanbul", name: "Istanbul", short: "IST" },
  { zone: "Africa/Cairo", name: "Kairo", short: "CAI" },
  { zone: "Africa/Johannesburg", name: "Johannesburg", short: "JNB" },
  { zone: "Europe/Moscow", name: "Moskau", short: "MOW" },
  { zone: "Asia/Dubai", name: "Dubai", short: "DXB" },
  { zone: "Asia/Kolkata", name: "Mumbai", short: "BOM" },
  { zone: "Asia/Bangkok", name: "Bangkok", short: "BKK" },
  { zone: "Asia/Singapore", name: "Singapur", short: "SIN" },
  { zone: "Asia/Hong_Kong", name: "Hongkong", short: "HKG" },
  { zone: "Asia/Shanghai", name: "Peking", short: "PEK" },
  { zone: "Asia/Seoul", name: "Seoul", short: "SEL" },
  { zone: "Asia/Tokyo", name: "Tokio", short: "TYO" },
  { zone: "Australia/Sydney", name: "Sydney", short: "SYD" },
  { zone: "Pacific/Auckland", name: "Auckland", short: "AKL" },
];

const cityOf = (zone: string) => CITIES.find((city) => city.zone === zone) ?? { zone, name: zone.split("/").pop()!.replace(/_/g, " "), short: zone.split("/").pop()!.slice(0, 3).toUpperCase() };

/** The wall time in a zone: hours, minutes, how many minutes it is ahead of here, and the day there against here (−1, 0, 1). */
export function zoneTime(zone: string, at: number): { hours: number; minutes: number; ahead: number; day: number } {
  let parts: Intl.DateTimeFormatPart[];
  try {
    parts = new Intl.DateTimeFormat("en-US", { timeZone: zone, year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).formatToParts(at);
  } catch {
    const here = new Date(at);
    return { hours: here.getHours(), minutes: here.getMinutes(), ahead: 0, day: 0 };
  }
  const part = (type: string) => Number(parts.find((p) => p.type === type)?.value ?? 0);
  const there = Date.UTC(part("year"), part("month") - 1, part("day"), part("hour") % 24, part("minute"));
  const local = new Date(at);
  const here = Date.UTC(local.getFullYear(), local.getMonth(), local.getDate(), local.getHours(), local.getMinutes());
  const dayThere = Date.UTC(part("year"), part("month") - 1, part("day"));
  const dayHere = Date.UTC(local.getFullYear(), local.getMonth(), local.getDate());
  return { hours: part("hour") % 24, minutes: part("minute"), ahead: Math.round((there - here) / MINUTE), day: Math.round((dayThere - dayHere) / DAY) };
}

function Face({ hours, minutes, size }: { hours: number; minutes: number; size: number }) {
  const night = hours < 6 || hours >= 20;
  const hand = (turn: number, length: number, width: number) => {
    const a = turn * 2 * Math.PI;
    return <line x1="12" y1="12" x2={12 + Math.sin(a) * length} y2={12 - Math.cos(a) * length} strokeWidth={width} strokeLinecap="round" />;
  };
  return (
    <svg className="nova-w-face" data-night={night || undefined} viewBox="0 0 24 24" style={{ width: `${size}em`, height: `${size}em` }} aria-hidden>
      <circle cx="12" cy="12" r="11" />
      {[0, 3, 6, 9].map((h) => (
        <circle key={h} className="nova-w-face-tick" cx={12 + Math.sin((h / 12) * 2 * Math.PI) * 8.6} cy={12 - Math.cos((h / 12) * 2 * Math.PI) * 8.6} r="0.8" />
      ))}
      <g className="nova-w-face-hands">
        {hand(((hours % 12) + minutes / 60) / 12, 5.4, 2)}
        {hand(minutes / 60, 8, 1.4)}
      </g>
      <circle className="nova-w-face-pin" cx="12" cy="12" r="1.2" />
    </svg>
  );
}

const two = (n: number) => String(n).padStart(2, "0");
const aheadText = (minutes: number) => {
  if (minutes === 0) return "wie hier";
  const h = Math.abs(minutes) / 60;
  const value = Number.isInteger(h) ? String(h) : h.toFixed(1).replace(".", ",");
  return `${minutes > 0 ? "+" : "−"}${value} Std.`;
};
const dayText = (day: number) => (day > 0 ? "morgen" : day < 0 ? "gestern" : "heute");

interface WorldConfig {
  zones: string[];
}

function WorldTile({ config, size }: DockWidgetProps<WorldConfig>) {
  const now = useNow(15_000);
  const zones = config.zones.length ? config.zones : ["America/New_York"];
  if (size === "s") {
    const first = zoneTime(zones[0]!, now);
    return (
      <TileBox className="nova-w-world">
        <Face hours={first.hours} minutes={first.minutes} size={2.5} />
        <span className="nova-w-tag">{cityOf(zones[0]!).short}</span>
      </TileBox>
    );
  }
  const shown = zones.slice(0, size === "l" ? 3 : 2);
  return (
    <TileBox className="nova-w-world" data-many={shown.length}>
      {shown.map((zone) => {
        const t = zoneTime(zone, now);
        return (
          <span key={zone} className="nova-w-world-city">
            <span className="nova-w-small">{cityOf(zone).short}</span>
            <b>
              {two(t.hours)}:{two(t.minutes)}
            </b>
          </span>
        );
      })}
    </TileBox>
  );
}

function WorldCard({ config, setConfig }: DockWidgetProps<WorldConfig>) {
  const now = useNow(10_000);
  const [adding, setAdding] = useState(false);
  const zones = config.zones;
  return (
    <div className="nova-w-card">
      <CardHead icon={Globe2} title="Weltuhr">
        {zones.length < 4 && (
          <button type="button" className="nova-w-link" onClick={() => setAdding((on) => !on)}>
            {adding ? "Fertig" : "Stadt hinzufügen"}
          </button>
        )}
      </CardHead>
      {adding ? (
        <div className="nova-w-cities">
          {CITIES.filter((city) => !zones.includes(city.zone)).map((city) => (
            <button
              key={city.zone}
              type="button"
              onClick={() => {
                const next = [...zones, city.zone].slice(0, 4);
                setConfig({ zones: next });
                if (next.length >= 4) setAdding(false);
              }}
            >
              <Plus size={11} /> {city.name}
            </button>
          ))}
        </div>
      ) : (
        <ul className="nova-w-world-list">
          {zones.map((zone) => {
            const t = zoneTime(zone, now);
            const night = t.hours < 6 || t.hours >= 20;
            return (
              <li key={zone}>
                <Face hours={t.hours} minutes={t.minutes} size={3.4} />
                <span className="nova-w-stack">
                  <b>{cityOf(zone).name}</b>
                  <span className="nova-w-small">
                    {dayText(t.day)}, {aheadText(t.ahead)}
                  </span>
                </span>
                <span className="nova-w-world-time">
                  {night ? <Moon size={12} aria-label="Nacht" /> : <Sun size={12} aria-label="Tag" />}
                  {two(t.hours)}:{two(t.minutes)}
                </span>
                {zones.length > 1 && (
                  <button type="button" className="nova-w-x" aria-label={`${cityOf(zone).name} entfernen`} onClick={() => setConfig({ zones: zones.filter((z) => z !== zone) })}>
                    <X size={12} />
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

export const worldClockWidget = defineWidget<WorldConfig>({
  kind: "worldclock",
  name: "Weltuhr",
  description: "Bis zu vier Städte mit Zifferblatt, Tag und Nacht und dem Abstand zu hier.",
  category: "time",
  icon: Globe2,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { zones: ["America/New_York", "Asia/Tokyo"] },
  keywords: "zeitzone uhr städte reise international",
  cardWidth: 300,
  Tile: WorldTile,
  Card: WorldCard,
});

// ---------------------------------------------------------------------------
// Kalender, mit den bundesweiten Feiertagen
// ---------------------------------------------------------------------------

const dayKey = (date: Date) => `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;

/** Easter Sunday (Gregorian, after Gauss/Meeus). */
export function easter(year: number): Date {
  const a = year % 19;
  const b = Math.floor(year / 100);
  const c = year % 100;
  const d = Math.floor(b / 4);
  const e = b % 4;
  const f = Math.floor((b + 8) / 25);
  const g = Math.floor((b - f + 1) / 3);
  const h = (19 * a + b - d - g + 15) % 30;
  const i = Math.floor(c / 4);
  const k = c % 4;
  const l = (32 + 2 * e + 2 * i - h - k) % 7;
  const m = Math.floor((a + 11 * h + 22 * l) / 451);
  const month = Math.floor((h + l - 7 * m + 114) / 31);
  const day = ((h + l - 7 * m + 114) % 31) + 1;
  return new Date(year, month - 1, day);
}

/** Germany's nationwide public holidays of a year (and Christmas Eve and New Year's Eve). */
export function germanHolidays(year: number): Map<string, string> {
  const days = new Map<string, string>();
  const add = (date: Date, name: string) => days.set(dayKey(date), name);
  const fromEaster = (offset: number) => {
    const date = easter(year);
    date.setDate(date.getDate() + offset);
    return date;
  };
  add(new Date(year, 0, 1), "Neujahr");
  add(fromEaster(-2), "Karfreitag");
  add(fromEaster(0), "Ostersonntag");
  add(fromEaster(1), "Ostermontag");
  add(new Date(year, 4, 1), "Tag der Arbeit");
  add(fromEaster(39), "Christi Himmelfahrt");
  add(fromEaster(49), "Pfingstsonntag");
  add(fromEaster(50), "Pfingstmontag");
  add(new Date(year, 9, 3), "Tag der Deutschen Einheit");
  add(new Date(year, 11, 24), "Heiligabend");
  add(new Date(year, 11, 25), "1. Weihnachtstag");
  add(new Date(year, 11, 26), "2. Weihnachtstag");
  add(new Date(year, 11, 31), "Silvester");
  return days;
}

/** ISO week number. */
export function isoWeek(date: Date): number {
  const day = new Date(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()));
  const weekday = day.getUTCDay() || 7;
  day.setUTCDate(day.getUTCDate() + 4 - weekday);
  const yearStart = new Date(Date.UTC(day.getUTCFullYear(), 0, 1));
  return Math.ceil(((day.getTime() - yearStart.getTime()) / DAY + 1) / 7);
}

/** The next holiday from `today` on (within a year): its name and in how many days. */
export function nextHoliday(today: Date): { name: string; days: number } | null {
  const start = new Date(today.getFullYear(), today.getMonth(), today.getDate());
  for (let i = 0; i < 370; i++) {
    const date = new Date(start);
    date.setDate(start.getDate() + i);
    const name = germanHolidays(date.getFullYear()).get(dayKey(date));
    if (name) return { name, days: i };
  }
  return null;
}

const MONTHS = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const WEEKDAYS = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];

/** Open tasks NOVA has due today (and ones already overdue). */
const dueCount = (agenda: { today: readonly NovaAgendaItem[]; overdue: readonly NovaAgendaItem[] }) => agenda.today.filter((i) => !i.done).length + agenda.overdue.length;

function CalendarTile({ size, preview }: DockWidgetProps) {
  const now = new Date(useNow(60_000));
  const agenda = useNovaAgenda({ preview, horizonDays: 1 });
  const due = dueCount(agenda);
  const weekday = now.toLocaleDateString("de-DE", { weekday: "short" }).replace(".", "");
  const next = size === "l" ? nextHoliday(now) : null;
  return (
    <TileBox className="nova-w-calendar">
      <span className="nova-w-page">
        <span className="nova-w-page-top">{weekday}</span>
        <b>{now.getDate()}</b>
        {size === "s" && due > 0 && <i className="nova-w-cal-due" aria-label={`${due} ${due === 1 ? "Aufgabe" : "Aufgaben"} heute`} />}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{MONTHS[now.getMonth()]}</b>
          <span className="nova-w-small" data-due={due > 0 || undefined}>
            {due > 0 ? (size === "l" ? `${due} ${due === 1 ? "Aufgabe" : "Aufgaben"} heute` : `${due} fällig`) : next ? (next.days === 0 ? next.name : `${next.name} in ${next.days} T.`) : `KW ${isoWeek(now)}`}
          </span>
        </span>
      )}
    </TileBox>
  );
}

const WEEKDAY_LONG = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];
const dateOfKey = (key: string) => new Date(Number(key.slice(0, 4)), Number(key.slice(5, 7)) - 1, Number(key.slice(8, 10)));
/** "Mi 17." for a day in the list, "Heute"/"Morgen" for the next two. */
function shortDay(key: string, today: Date): string {
  const date = dateOfKey(key);
  const days = Math.round((date.getTime() - new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime()) / 86_400_000);
  if (days === 0) return "Heute";
  if (days === 1) return "Morgen";
  return `${WEEKDAYS[(date.getDay() + 6) % 7]} ${date.getDate()}.`;
}

/** NOVA's tasks of a day (or what is next) under the month. */
function AgendaList({ items, today, withDay, empty }: { items: readonly NovaAgendaItem[]; today: Date; withDay?: boolean; empty: string }) {
  const MOST = 4;
  if (items.length === 0) return <p className="nova-w-cal-none">{empty}</p>;
  return (
    <ul className="nova-w-cal-agenda">
      {items.slice(0, MOST).map((item) => (
        <li key={item.id} data-done={item.done || undefined} data-overdue={(item.overdue && !item.done) || undefined}>
          <i style={item.color ? ({ "--dot": item.color } as CSSProperties) : undefined} aria-hidden />
          <span className="nova-w-cal-agenda-title">{item.title}</span>
          <span className="nova-w-cal-agenda-when">{[withDay ? shortDay(item.date, today) : null, item.time].filter(Boolean).join(" · ") || (item.overdue && !item.done ? "überfällig" : "")}</span>
        </li>
      ))}
      {items.length > MOST && <li className="nova-w-cal-more">+ {items.length - MOST} weitere</li>}
    </ul>
  );
}

function CalendarCard({ preview }: DockWidgetProps) {
  const today = new Date(useNow(60_000));
  const agenda = useNovaAgenda({ preview, horizonDays: 14 });
  const [picked, setPicked] = useState<string | null>(null);
  const [shown, setShown] = useState(() => new Date(today.getFullYear(), today.getMonth(), 1));
  const year = shown.getFullYear();
  const month = shown.getMonth();
  const holidays = germanHolidays(year);
  const first = new Date(year, month, 1);
  const lead = (first.getDay() + 6) % 7;
  const daysIn = new Date(year, month + 1, 0).getDate();
  const weeks: (Date | null)[][] = [];
  let week: (Date | null)[] = Array.from({ length: lead }, () => null);
  for (let day = 1; day <= daysIn; day++) {
    week.push(new Date(year, month, day));
    if (week.length === 7) {
      weeks.push(week);
      week = [];
    }
  }
  if (week.length) weeks.push([...week, ...Array.from({ length: 7 - week.length }, () => null)]);
  const inMonth = [...holidays].filter(([key]) => key.startsWith(`${year}-${two(month + 1)}`));
  const move = (by: number) => setShown(new Date(year, month + by, 1));
  const isToday = (date: Date) => dayKey(date) === dayKey(today);
  return (
    <div className="nova-w-card nova-w-cal">
      <CardHead icon={CalendarDays} title={`${MONTHS[month]} ${year}`}>
        <button type="button" className="nova-w-icon-btn" aria-label="Voriger Monat" onClick={() => move(-1)}>
          <ChevronLeft size={14} />
        </button>
        <button type="button" className="nova-w-link" onClick={() => setShown(new Date(today.getFullYear(), today.getMonth(), 1))}>
          Heute
        </button>
        <button type="button" className="nova-w-icon-btn" aria-label="Nächster Monat" onClick={() => move(1)}>
          <ChevronRight size={14} />
        </button>
      </CardHead>
      <div className="nova-w-cal-grid" role="grid" aria-label={`${MONTHS[month]} ${year}`}>
        <span className="nova-w-cal-kw">KW</span>
        {WEEKDAYS.map((d) => (
          <span key={d} className="nova-w-cal-wd">
            {d}
          </span>
        ))}
        {weeks.map((days, row) => {
          const anyDay = days.find((d): d is Date => d !== null)!;
          return [
            <span key={`kw${row}`} className="nova-w-cal-kw">
              {isoWeek(anyDay)}
            </span>,
            ...days.map((date, col) =>
              date ? (
                (() => {
                  const key = dayKey(date);
                  const tasks = agenda.days.get(key) ?? [];
                  const open = tasks.filter((i) => !i.done);
                  const label = [holidays.get(key), tasks.length ? `${tasks.length} ${tasks.length === 1 ? "Aufgabe" : "Aufgaben"}` : null].filter(Boolean).join(" · ");
                  return (
                    <button
                      key={key}
                      type="button"
                      className="nova-w-cal-day"
                      data-today={isToday(date) || undefined}
                      data-weekend={col >= 5 || undefined}
                      data-holiday={holidays.has(key) || undefined}
                      data-picked={picked === key || undefined}
                      aria-pressed={picked === key}
                      aria-label={`${date.getDate()}. ${MONTHS[month]}${label ? `, ${label}` : ""}`}
                      title={label || undefined}
                      onClick={() => setPicked((now) => (now === key ? null : key))}
                    >
                      {date.getDate()}
                      {tasks.length > 0 && <i className="nova-w-cal-dot" data-open={open.length > 0 || undefined} style={(open[0] ?? tasks[0])!.color ? ({ "--dot": (open[0] ?? tasks[0])!.color } as CSSProperties) : undefined} aria-hidden />}
                    </button>
                  );
                })()
              ) : (
                <span key={`e${row}-${col}`} />
              ),
            ),
          ];
        })}
      </div>
      <div className="nova-w-cal-below">
        {picked ? (
          <>
            <p className="nova-w-cal-label">
              {(() => {
                const date = dateOfKey(picked);
                return `${WEEKDAY_LONG[date.getDay()]}, ${date.getDate()}. ${MONTHS[date.getMonth()]}`;
              })()}
              {holidays.get(picked) && <span className="nova-w-cal-label-holiday"> · {holidays.get(picked)}</span>}
            </p>
            <AgendaList items={agenda.days.get(picked) ?? []} today={today} empty="Nichts geplant." />
          </>
        ) : (
          <>
            <p className="nova-w-cal-label nova-w-cal-label-row">
              <span>
                Heute
                {agenda.overdue.length > 0 && <span className="nova-w-cal-label-late"> · {agenda.overdue.length} überfällig</span>}
              </span>
              <button type="button" className="nova-w-link nova-w-cal-open" onClick={() => void openNovaPage("productivity", preview)}>
                In NOVA planen ↗
              </button>
            </p>
            <AgendaList items={[...agenda.overdue, ...agenda.today]} today={today} withDay={agenda.overdue.length > 0} empty={agenda.ready ? "Keine Aufgaben für heute." : "Lädt …"} />
            {agenda.upcoming.length > 0 && (
              <>
                <p className="nova-w-cal-label">Demnächst</p>
                <AgendaList items={agenda.upcoming.slice(0, 3)} today={today} withDay empty="" />
              </>
            )}
            {inMonth.length > 0 && (
              <ul className="nova-w-cal-holidays">
                {(agenda.today.length + agenda.overdue.length + agenda.upcoming.length > 0 ? [inMonth.find(([key]) => key >= dayKey(today)) ?? inMonth[0]!] : inMonth.slice(0, 3)).map(([key, name]) => (
                  <li key={key}>
                    <b>{Number(key.slice(8))}.</b> {name}
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </div>
    </div>
  );
}

export const calendarWidget = defineWidget<Record<string, unknown>>({
  kind: "calendar",
  name: "Kalender",
  description: "Das Kalenderblatt von heute mit deinen NOVA-Aufgaben; ein Klick zeigt den Monat, Feiertage und was ansteht.",
  category: "time",
  icon: CalendarDays,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "datum monat feiertag woche kw termine aufgaben agenda",
  cardWidth: 300,
  Tile: CalendarTile,
  Card: CalendarCard,
});

// ---------------------------------------------------------------------------
// Countdown
// ---------------------------------------------------------------------------

interface CountdownConfig {
  title: string;
  date: string;
}

/** Whole days from today to `date` (YYYY-MM-DD): negative once it has passed. */
export function daysUntil(date: string, today: Date): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (!match) return null;
  const target = Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  const now = Date.UTC(today.getFullYear(), today.getMonth(), today.getDate());
  return Math.round((target - now) / DAY);
}

const christmas = () => {
  const now = new Date();
  const year = now.getMonth() === 11 && now.getDate() > 24 ? now.getFullYear() + 1 : now.getFullYear();
  return `${year}-12-24`;
};

function CountdownTile({ config, size }: DockWidgetProps<CountdownConfig>) {
  const today = new Date(useNow(60_000));
  const days = daysUntil(config.date || christmas(), today);
  return (
    <TileBox className="nova-w-countdown">
      <span className="nova-w-stack nova-w-countdown-num">
        <b>{days === null ? "?" : Math.abs(days)}</b>
        <span className="nova-w-small">{days === 1 || days === -1 ? "Tag" : "Tage"}</span>
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{config.title || "Countdown"}</b>
          <span className="nova-w-small">{days === null ? "Datum wählen" : days === 0 ? "heute!" : days > 0 ? "noch" : "her"}</span>
        </span>
      )}
    </TileBox>
  );
}

function CountdownCard({ config, setConfig, keyboard }: DockWidgetProps<CountdownConfig>) {
  const today = new Date(useNow(60_000));
  const date = config.date || christmas();
  const days = daysUntil(date, today);
  const [title, setTitle] = useState(config.title);
  const saved = useRef(config.title);
  useEffect(() => {
    if (config.title !== saved.current) {
      saved.current = config.title;
      setTitle(config.title);
    }
  }, [config.title]);
  // The title is kept a moment after typing stops, and when the card closes mid-word.
  const typed = useRef(title);
  typed.current = title;
  const keep = useRef(setConfig);
  keep.current = setConfig;
  useEffect(() => {
    if (title.trim() === saved.current) return;
    const timer = setTimeout(() => {
      saved.current = title.trim();
      keep.current({ title: title.trim() });
    }, 500);
    return () => clearTimeout(timer);
  }, [title]);
  useEffect(
    () => () => {
      keyboard(false);
      if (typed.current.trim() !== saved.current) keep.current({ title: typed.current.trim() });
    },
    [keyboard],
  );
  return (
    <div className="nova-w-card nova-w-countdown-card">
      <CardHead icon={Flag} title="Countdown" />
      <div className="nova-w-countdown-hero">
        <b>{days === null ? "–" : Math.abs(days)}</b>
        <span>{days === null ? "Wähle ein Datum." : days === 0 ? `${config.title || "Es"} ist heute!` : days > 0 ? `${days === 1 ? "Tag" : "Tage"} bis ${config.title || "zum Tag"}` : `${days === -1 ? "Tag" : "Tage"} seit ${config.title || "dem Tag"}`}</span>
      </div>
      <label className="nova-w-field">
        <span>Was</span>
        <input
          value={title}
          maxLength={40}
          onPointerDown={() => keyboard(true)}
          onFocus={() => keyboard(true)}
          onChange={(event) => setTitle(event.target.value)}
          onBlur={() => {
            saved.current = title.trim();
            setConfig({ title: title.trim() });
          }}
          onKeyDown={(event) => event.key === "Enter" && (event.target as HTMLInputElement).blur()}
        />
      </label>
      <label className="nova-w-field">
        <span>Wann</span>
        <input type="date" value={date} onPointerDown={() => keyboard(true)} onChange={(event) => event.target.value && setConfig({ date: event.target.value })} />
      </label>
    </div>
  );
}

export const countdownWidget = defineWidget<CountdownConfig>({
  kind: "countdown",
  name: "Countdown",
  description: "Wie viele Tage noch bis zum Urlaub, zum Geburtstag, zu Heiligabend.",
  category: "time",
  icon: Flag,
  sizes: ["s", "m"],
  defaultSize: "m",
  defaults: { title: "Heiligabend", date: "" },
  keywords: "tage bis urlaub geburtstag termin",
  cardWidth: 270,
  Tile: CountdownTile,
  Card: CountdownCard,
});
