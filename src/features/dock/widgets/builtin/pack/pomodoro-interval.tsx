import { Brain, Check, Dumbbell, Pause, Play, RotateCcw, SkipForward } from "lucide-react";
import { useEffect, useMemo, useRef, type CSSProperties } from "react";
import { Btn, CardHead, Chips, Ring, Stepper, TileBox } from "../../kit";
import { alertWidget, chime, formatSpan, todayKey, useNow, useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { TileButton } from "../extra";
import "./pomodoro-interval.css";

// Two timers for working and training: Pomodoro (rounds of work and pause, counted per day) and
// the Intervall-Timer (effort and rest in turns). Both keep their state as time stamps (`endsAt`),
// so a tile that sleeps a while still knows where it is. Only the tile moves a phase on and rings
// (one place, so nothing rings twice); the card just shows and steers. A picture (`preview`)
// shows sample data and keeps nothing.

const MINUTE = 60_000;
const SECOND = 1000;
const WEEKDAY_LETTERS = ["S", "M", "D", "M", "D", "F", "S"] as const;
const KEEP_DAYS = 14;

/** A day's tally goes up by one; days older than two weeks go. */
function credit(log: Record<string, number> | undefined, day: string): Record<string, number> {
  const next = { ...log };
  next[day] = (next[day] ?? 0) + 1;
  const days = Object.keys(next).sort();
  for (const old of days.slice(0, Math.max(0, days.length - KEEP_DAYS))) delete next[old];
  return next;
}

/** The last seven days (today last) with what was done on each. */
function lastWeek(log: Record<string, number> | undefined, at: Date) {
  const days = Array.from({ length: 7 }, (_, i) => {
    const day = new Date(at.getFullYear(), at.getMonth(), at.getDate() - (6 - i));
    const key = todayKey(day);
    return { key, label: WEEKDAY_LETTERS[day.getDay()] ?? "", count: log?.[key] ?? 0, today: i === 6 };
  });
  return { days, total: days.reduce((sum, day) => sum + day.count, 0), today: days[6]?.count ?? 0 };
}

/** "25 Min.", "1 Std. 5 Min." */
function minutesText(minutes: number): string {
  const safe = Math.max(0, Math.round(minutes));
  if (safe < 60) return `${safe} Min.`;
  const rest = safe % 60;
  return `${Math.floor(safe / 60)} Std.${rest ? ` ${rest} Min.` : ""}`;
}

function WeekBars({ days, color }: { days: readonly { key: string; label: string; count: number; today: boolean }[]; color: string }) {
  const most = Math.max(...days.map((day) => day.count), 1);
  return (
    <span className="pk-pomodoro-interval-week" role="img" aria-label={`Diese Woche: ${days.map((day) => `${day.label} ${day.count}`).join(", ")}`} style={{ "--w-color": color } as CSSProperties}>
      {days.map((day) => (
        <span key={day.key} data-today={day.today || undefined} title={String(day.count)}>
          <i style={{ height: `${day.count ? Math.max(10, (day.count / most) * 100) : 0}%` }} />
          <em>{day.label}</em>
        </span>
      ))}
    </span>
  );
}

// ---------------------------------------------------------------------------
// Pomodoro
// ---------------------------------------------------------------------------

type PomodoroPhase = "work" | "short" | "long";

interface PomodoroConfig {
  /** Minutes of work. */
  work: number;
  /** Minutes of the short pause. */
  short: number;
  /** Minutes of the long pause. */
  long: number;
  /** Rounds of work before the long pause. */
  every: number;
  /** The next phase starts by itself. */
  auto: boolean;
}

interface PomodoroData {
  phase: PomodoroPhase;
  /** Running: when this phase ends. */
  endsAt: number | null;
  /** Paused: what is left of it. */
  left: number | null;
  /** Rounds of work finished since the last long pause. */
  cycle: number;
  /** A phase ended and waits: the tile glows until it is looked at. */
  ringing: boolean;
  /** Finished rounds of work per day (YYYY-MM-DD). */
  log?: Record<string, number>;
}

const POMODORO_PHASES: Record<PomodoroPhase, { label: string; color: string }> = {
  work: { label: "Arbeit", color: "#ff7a59" },
  short: { label: "Pause", color: "#5eead4" },
  long: { label: "Lange Pause", color: "#a78bfa" },
};
const POMODORO_START: PomodoroData = { phase: "work", endsAt: null, left: null, cycle: 0, ringing: false };

const pomodoroLength = (config: PomodoroConfig, phase: PomodoroPhase) => (phase === "work" ? config.work : phase === "short" ? config.short : config.long) * MINUTE;
const pomodoroLeft = (data: PomodoroData, config: PomodoroConfig, now: number) => (data.endsAt !== null ? Math.max(0, data.endsAt - now) : (data.left ?? pomodoroLength(config, data.phase)));

/** The phase `data` was in ended at `endedAt`: what comes next (a round of work counts). */
function pomodoroAdvance(data: PomodoroData, config: PomodoroConfig, endedAt: number): PomodoroData {
  let phase: PomodoroPhase = "work";
  let cycle = data.cycle;
  let log = data.log;
  if (data.phase === "work") {
    cycle += 1;
    log = credit(log, todayKey(new Date(endedAt)));
    if (cycle >= config.every) {
      phase = "long";
      cycle = 0;
    } else {
      phase = "short";
    }
  }
  const base = { phase, cycle, log, left: null };
  return config.auto ? { ...base, endsAt: endedAt + pomodoroLength(config, phase), ringing: false } : { ...base, endsAt: null, ringing: true };
}

/** What the notification says when a phase is over. */
function pomodoroMessage(ended: PomodoroPhase, next: PomodoroData, config: PomodoroConfig): string {
  if (ended !== "work") return "Pause vorbei – auf in die nächste Runde.";
  return next.phase === "long" ? `Runde geschafft! Gönn dir ${config.long} Minuten lange Pause.` : `Runde geschafft – jetzt ${config.short} ${config.short === 1 ? "Minute" : "Minuten"} Pause.`;
}

/** A picture's data: halfway through the third round, a good day. */
function pomodoroSample(config: PomodoroConfig): PomodoroData {
  const today = new Date();
  const log: Record<string, number> = {};
  [5, 4, 6, 3, 4, 2].forEach((count, i) => {
    log[todayKey(new Date(today.getFullYear(), today.getMonth(), today.getDate() - i))] = count;
  });
  return { phase: "work", endsAt: null, left: Math.round(config.work * MINUTE * 0.7), cycle: 2, ringing: false, log };
}

function usePomodoro({ widget, config, preview }: DockWidgetProps<PomodoroConfig>) {
  const fallback = useMemo(() => (preview ? pomodoroSample(config) : POMODORO_START), [preview, config]);
  const [data, setData] = useWidgetData<PomodoroData>(widget.id, fallback, !preview);
  const running = data.endsAt !== null;
  const now = useNow(1000, running);
  const left = pomodoroLeft(data, config, now);
  const toggle = () => setData((was) => (was.endsAt !== null ? { ...was, endsAt: null, left: Math.max(0, was.endsAt - Date.now()) } : { ...was, ringing: false, endsAt: Date.now() + pomodoroLeft(was, config, Date.now()), left: null }));
  return { data, setData, running, left, total: pomodoroLength(config, data.phase), toggle };
}

function PomodoroTile(props: DockWidgetProps<PomodoroConfig>) {
  const { data, setData, running, left, total, toggle } = usePomodoro(props);
  const { size, preview, config, widget } = props;
  // The phase ran out: the next one starts or waits, the tile glows and chimes, NOVA says so
  // (once per end: it is remembered against a second run of the effect).
  const announced = useRef<number | null>(null);
  useEffect(() => {
    if (preview || !running || left > 0 || data.endsAt === null || announced.current === data.endsAt) return;
    const endedAt = data.endsAt;
    announced.current = endedAt;
    const next = pomodoroAdvance(data, config, endedAt);
    setData((was) => (was.endsAt === endedAt ? next : was));
    // A tile that slept through several ends doesn't ring for old ones.
    if (Date.now() - endedAt > 15_000) return;
    chime(2);
    alertWidget(widget.id, { badge: true, title: data.phase === "work" ? "Runde geschafft" : "Pause vorbei", message: pomodoroMessage(data.phase, next, config), preview });
  }, [preview, running, left, config, setData, data, widget.id]);
  const phase = POMODORO_PHASES[data.phase];
  const today = lastWeek(data.log, new Date()).today;
  const full = data.phase === "long" ? config.every : data.cycle;
  const status = running ? phase.label : left < total ? "Pausiert" : "Bereit";
  return (
    <TileBox className="pk-pomodoro-interval-tile" style={{ "--w-color": phase.color } as CSSProperties}>
      <span className="pk-pomodoro-interval-glow" data-on={data.ringing || undefined} aria-hidden />
      <Ring value={1 - left / total} color={phase.color} size={size === "s" ? 3 : 2.9}>
        {size === "s" ? (
          <b className="nova-w-num">{Math.ceil(left / MINUTE)}</b>
        ) : (
          <TileButton preview={preview} label={running ? "Anhalten" : "Starten"} className="pk-pomodoro-interval-go" onClick={toggle}>
            {running ? <Pause size="1em" fill="currentColor" /> : <Play size="1em" fill="currentColor" />}
          </TileButton>
        )}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{formatSpan(left)}</b>
          <span className="nova-w-small">
            {status} · {today} heute
          </span>
        </span>
      )}
      {size === "l" && (
        <span className="nova-w-dots" aria-hidden>
          {Array.from({ length: config.every }, (_, i) => (
            <i key={i} data-on={i < full || undefined} />
          ))}
        </span>
      )}
    </TileBox>
  );
}

function PomodoroCard(props: DockWidgetProps<PomodoroConfig>) {
  const { data, setData, running, left, total, toggle } = usePomodoro(props);
  const { config, setConfig } = props;
  const clock = useNow(60_000);
  useEffect(() => {
    if (data.ringing) setData((was) => ({ ...was, ringing: false }));
  }, [data.ringing, setData]);
  const phase = POMODORO_PHASES[data.phase];
  const week = lastWeek(data.log, new Date(clock));
  const full = data.phase === "long" ? config.every : data.cycle;
  const inRound = data.phase === "work" ? full + 1 : full;
  const stop = (was: PomodoroData, next: Partial<PomodoroData>): PomodoroData => ({ ...was, endsAt: null, left: null, ringing: false, ...next });
  const skip = () => setData((was) => stop(was, { phase: was.phase === "work" ? "short" : "work" }));
  return (
    // While a phase runs, the arrow keys only go to the chips, Enter chooses one.
    <div className="nova-w-card pk-pomodoro-interval-card" data-arrows={running || left < total ? "focus" : undefined} style={{ "--w-color": phase.color } as CSSProperties}>
      <CardHead icon={Brain} title="Pomodoro">
        {week.today} heute
      </CardHead>
      <Chips label="Phase" value={data.phase} options={(Object.keys(POMODORO_PHASES) as PomodoroPhase[]).map((value) => ({ value, label: POMODORO_PHASES[value].label }))} onChange={(value) => setData((was) => stop(was, { phase: value }))} />
      <div className="nova-w-center">
        <Ring value={1 - left / total} color={phase.color} size={10} width={2.4}>
          <span className="nova-w-stack nova-w-center-text">
            <b className="nova-w-huge">{formatSpan(left)}</b>
            <span className="nova-w-small">{running ? phase.label : left < total ? "Angehalten" : "Bereit"}</span>
          </span>
        </Ring>
      </div>
      <div className="pk-pomodoro-interval-cycle" role="img" aria-label={`Runde ${Math.min(inRound, config.every)} von ${config.every}`}>
        {Array.from({ length: config.every }, (_, i) => (
          <i key={i} data-on={i < full || undefined} data-now={(data.phase === "work" && i === full) || undefined} />
        ))}
      </div>
      <div className="nova-w-row nova-w-row-center">
        <Btn label="Zurücksetzen" round onClick={() => setData((was) => stop(was, {}))}>
          <RotateCcw size={15} />
        </Btn>
        <Btn tone="primary" wide onClick={toggle}>
          {running ? <Pause size={15} fill="currentColor" /> : <Play size={15} fill="currentColor" />}
          {running ? "Pause" : left < total ? "Weiter" : "Start"}
        </Btn>
        <Btn label="Überspringen" round onClick={skip}>
          <SkipForward size={15} />
        </Btn>
      </div>
      <div className="pk-pomodoro-interval-steppers">
        <Stepper label="Arbeit" value={config.work} min={5} max={90} step={5} format={(v) => `${v} min`} onChange={(work) => setConfig({ work })} />
        <Stepper label="Pause" value={config.short} min={1} max={30} format={(v) => `${v} min`} onChange={(short) => setConfig({ short })} />
        <Stepper label="Lang" value={config.long} min={5} max={60} step={5} format={(v) => `${v} min`} onChange={(long) => setConfig({ long })} />
        <Stepper label="Runden" value={config.every} min={2} max={8} format={(v) => `${v}×`} onChange={(every) => setConfig({ every })} />
      </div>
      <Chips
        label="Nächste Phase"
        value={config.auto ? "auto" : "hand"}
        options={[
          { value: "auto", label: "Startet automatisch" },
          { value: "hand", label: "Starte ich selbst" },
        ]}
        onChange={(value) => setConfig({ auto: value === "auto" })}
      />
      <div className="pk-pomodoro-interval-stats" style={{ "--w-color": phase.color } as CSSProperties}>
        <span className="pk-pomodoro-interval-stat">
          <span>Heute</span>
          <b>
            {week.today} {week.today === 1 ? "Runde" : "Runden"}
          </b>
          <span>{minutesText(week.today * config.work)}</span>
        </span>
        <span className="pk-pomodoro-interval-stat">
          <span>7 Tage</span>
          <b>
            {week.total} {week.total === 1 ? "Runde" : "Runden"}
          </b>
          <span>{minutesText(week.total * config.work)}</span>
        </span>
        <WeekBars days={week.days} color={phase.color} />
      </div>
    </div>
  );
}

export const pomodoroWidget = defineWidget<PomodoroConfig>({
  kind: "pomodoro",
  name: "Pomodoro",
  description: "25 Minuten arbeiten, 5 Minuten Pause: Runden mit Zähler, langer Pause und deiner Woche.",
  category: "time",
  icon: Brain,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { work: 25, short: 5, long: 15, every: 4, auto: false },
  keywords: "pomodoro tomate arbeit pause fokus konzentration lernen runde zähler timer 25 5 produktiv",
  cardWidth: 312,
  Tile: PomodoroTile,
  Card: PomodoroCard,
});

// ---------------------------------------------------------------------------
// Intervall-Timer
// ---------------------------------------------------------------------------

type IntervalPhase = "idle" | "prep" | "work" | "rest" | "done";

interface IntervalConfig {
  /** Seconds of effort. */
  work: number;
  /** Seconds of rest between two efforts. */
  rest: number;
  /** How many efforts. */
  rounds: number;
  /** Seconds to get ready before the first one. */
  prep: number;
}

interface IntervalData {
  phase: IntervalPhase;
  /** The effort (1 to `rounds`) the training is in. */
  round: number;
  /** Running: when this phase ends. */
  endsAt: number | null;
  /** Paused: what is left of it. */
  left: number | null;
  /** The training is over: the tile glows until it is looked at. */
  ringing: boolean;
  /** Trainings finished per day (YYYY-MM-DD). */
  log?: Record<string, number>;
}

const INTERVAL_PHASES: Record<IntervalPhase, { label: string; color: string }> = {
  idle: { label: "Bereit", color: "#ff6b81" },
  prep: { label: "Mach dich bereit", color: "#fbbf24" },
  work: { label: "Belastung", color: "#ff6b81" },
  rest: { label: "Pause", color: "#5eead4" },
  done: { label: "Geschafft", color: "#a3e635" },
};
const INTERVAL_START: IntervalData = { phase: "idle", round: 1, endsAt: null, left: null, ringing: false };

const INTERVAL_PRESETS = [
  { value: "tabata", label: "Tabata", work: 20, rest: 10, rounds: 8 },
  { value: "30-30", label: "30/30", work: 30, rest: 30, rounds: 10 },
  { value: "40-20", label: "40/20", work: 40, rest: 20, rounds: 8 },
  { value: "45-15", label: "45/15", work: 45, rest: 15, rounds: 6 },
  { value: "60-30", label: "60/30", work: 60, rest: 30, rounds: 5 },
] as const;

const intervalLength = (config: IntervalConfig, phase: IntervalPhase) => (phase === "prep" ? config.prep : phase === "rest" ? config.rest : config.work) * SECOND;
const intervalLeft = (data: IntervalData, config: IntervalConfig, now: number) => (data.endsAt !== null ? Math.max(0, data.endsAt - now) : (data.left ?? intervalLength(config, data.phase)));

/** "20 s", "1:30 min" */
function secondsText(seconds: number): string {
  if (seconds < 60) return `${seconds} s`;
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")} min`;
}

/** The whole training: getting ready, every effort, the rests between. */
const intervalTotal = (config: IntervalConfig) => config.prep + config.rounds * config.work + Math.max(0, config.rounds - 1) * config.rest;

/** The phase `data` was in ended at `endedAt` (running on from there). */
function intervalAdvance(data: IntervalData, config: IntervalConfig, endedAt: number): IntervalData {
  let phase: IntervalPhase = "work";
  let round = data.round;
  if (data.phase === "work") {
    if (data.round >= config.rounds) {
      return { phase: "done", round: config.rounds, endsAt: null, left: null, ringing: true, log: credit(data.log, todayKey(new Date(endedAt))) };
    }
    if (config.rest > 0) phase = "rest";
    else round += 1;
  } else if (data.phase === "rest") {
    round += 1;
  } else {
    round = 1;
  }
  return { phase, round, endsAt: endedAt + intervalLength(config, phase), left: null, ringing: false, log: data.log };
}

/** Efforts behind the training right now. */
const intervalFinished = (data: IntervalData, config: IntervalConfig) => (data.phase === "done" ? config.rounds : data.phase === "work" ? data.round - 1 : data.phase === "rest" ? data.round : 0);

/** A picture's data: the third effort, half way. */
function intervalSample(config: IntervalConfig): IntervalData {
  const today = new Date();
  const log: Record<string, number> = {};
  [1, 1, 0, 2, 1].forEach((count, i) => {
    if (count) log[todayKey(new Date(today.getFullYear(), today.getMonth(), today.getDate() - i))] = count;
  });
  return { phase: "work", round: 3, endsAt: null, left: Math.round(config.work * SECOND * 0.6), ringing: false, log };
}

function useInterval({ widget, config, preview }: DockWidgetProps<IntervalConfig>) {
  const fallback = useMemo(() => (preview ? intervalSample(config) : INTERVAL_START), [preview, config]);
  const [data, setData] = useWidgetData<IntervalData>(widget.id, fallback, !preview);
  const running = data.endsAt !== null;
  const now = useNow(1000, running);
  const left = intervalLeft(data, config, now);
  const over = data.phase === "idle" || data.phase === "done";
  const total = intervalLength(config, data.phase);
  const toggle = () =>
    setData((was) => {
      if (was.endsAt !== null) return { ...was, endsAt: null, left: Math.max(0, was.endsAt - Date.now()) };
      const at = Date.now();
      if (was.phase === "idle" || was.phase === "done") {
        const first: IntervalPhase = config.prep > 0 ? "prep" : "work";
        return { ...was, phase: first, round: 1, ringing: false, endsAt: at + intervalLength(config, first), left: null };
      }
      return { ...was, ringing: false, endsAt: at + intervalLeft(was, config, at), left: null };
    });
  return { data, setData, running, left, total, over, toggle };
}

function IntervalTile(props: DockWidgetProps<IntervalConfig>) {
  const { data, setData, running, left, total, over, toggle } = useInterval(props);
  const { size, preview, config, widget } = props;
  // The phase ran out: the next one starts, the tile chimes (once per end); the end of the whole
  // training also glows and NOVA says so.
  const announced = useRef<number | null>(null);
  useEffect(() => {
    if (preview || !running || left > 0 || data.endsAt === null || announced.current === data.endsAt) return;
    const endedAt = data.endsAt;
    announced.current = endedAt;
    const next = intervalAdvance(data, config, endedAt);
    setData((was) => (was.endsAt === endedAt ? next : was));
    if (Date.now() - endedAt > 15_000) return;
    if (next.phase === "done") {
      chime(3);
      alertWidget(widget.id, { badge: true, title: "Training geschafft", message: `Alle ${config.rounds} Runden durch – stark!`, preview });
    } else {
      chime(next.phase === "work" ? 2 : 1);
    }
  }, [preview, running, left, config, setData, data, widget.id]);
  const phase = INTERVAL_PHASES[data.phase];
  const finished = intervalFinished(data, config);
  const fill = data.phase === "done" ? 1 : over ? 0 : 1 - left / total;
  const status = data.phase === "idle" ? `${config.rounds}× ${secondsText(config.work)}` : data.phase === "done" ? phase.label : data.phase === "prep" ? phase.label : `${phase.label} · ${data.round}/${config.rounds}`;
  return (
    <TileBox className="pk-pomodoro-interval-tile" style={{ "--w-color": phase.color } as CSSProperties}>
      <span className="pk-pomodoro-interval-glow" data-on={data.ringing || undefined} aria-hidden />
      <Ring value={fill} color={phase.color} size={size === "s" ? 3 : 2.9}>
        {size === "s" ? (
          data.phase === "idle" ? (
            <Dumbbell size="1.1em" />
          ) : data.phase === "done" ? (
            <Check size="1.1em" />
          ) : (
            <b className="nova-w-num">{left < MINUTE ? Math.ceil(left / SECOND) : `${Math.ceil(left / MINUTE)}′`}</b>
          )
        ) : (
          <TileButton preview={preview} label={running ? "Anhalten" : data.phase === "done" ? "Nochmal" : "Starten"} className="pk-pomodoro-interval-go" onClick={toggle}>
            {running ? <Pause size="1em" fill="currentColor" /> : <Play size="1em" fill="currentColor" />}
          </TileButton>
        )}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{formatSpan(over ? config.work * SECOND : left)}</b>
          <span className="nova-w-small">{status}</span>
        </span>
      )}
      {size === "l" && config.rounds <= 12 && (
        <span className="nova-w-dots" aria-hidden>
          {Array.from({ length: config.rounds }, (_, i) => (
            <i key={i} data-on={i < finished || undefined} />
          ))}
        </span>
      )}
    </TileBox>
  );
}

function IntervalCard(props: DockWidgetProps<IntervalConfig>) {
  const { data, setData, running, left, total, over, toggle } = useInterval(props);
  const { config, setConfig } = props;
  const clock = useNow(60_000);
  useEffect(() => {
    if (data.ringing) setData((was) => ({ ...was, ringing: false }));
  }, [data.ringing, setData]);
  const phase = INTERVAL_PHASES[data.phase];
  const finished = intervalFinished(data, config);
  const week = lastWeek(data.log, new Date(clock));
  const locked = !over;
  const fill = data.phase === "done" ? 1 : over ? 0 : 1 - left / total;
  const preset = INTERVAL_PRESETS.find((p) => p.work === config.work && p.rest === config.rest && p.rounds === config.rounds)?.value ?? null;
  const skip = () => setData((was) => (was.endsAt !== null ? intervalAdvance(was, config, Date.now()) : { ...intervalAdvance(was, config, Date.now()), endsAt: null, left: null, ringing: false }));
  const caption = data.phase === "idle" ? "Bereit" : data.phase === "done" ? "Geschafft" : running ? phase.label : "Angehalten";
  return (
    // While a training runs, the arrow keys only go to the chips, Enter chooses one.
    <div className="nova-w-card pk-pomodoro-interval-card" data-arrows={!over ? "focus" : undefined} style={{ "--w-color": phase.color } as CSSProperties}>
      <CardHead icon={Dumbbell} title="Intervall-Timer">
        {over ? `${config.rounds} Runden` : `Runde ${data.round} von ${config.rounds}`}
      </CardHead>
      <div className="pk-pomodoro-interval-lock" data-locked={locked || undefined} inert={locked || undefined}>
        <Chips
          label="Vorlage"
          value={preset}
          options={INTERVAL_PRESETS.map((p) => ({ value: p.value, label: p.label }))}
          onChange={(value) => {
            const chosen = INTERVAL_PRESETS.find((p) => p.value === value);
            if (chosen) setConfig({ work: chosen.work, rest: chosen.rest, rounds: chosen.rounds });
          }}
        />
      </div>
      <div className="nova-w-center">
        <Ring value={fill} color={phase.color} size={10} width={2.4}>
          <span className="nova-w-stack nova-w-center-text">
            <b className="nova-w-huge">{formatSpan(over && data.phase !== "done" ? config.work * SECOND : data.phase === "done" ? 0 : left)}</b>
            <span className="nova-w-small">{caption}</span>
          </span>
        </Ring>
      </div>
      <div className="pk-pomodoro-interval-cycle" data-many={config.rounds > 12 || undefined} role="img" aria-label={`${finished} von ${config.rounds} Runden geschafft`}>
        {Array.from({ length: config.rounds }, (_, i) => (
          <i key={i} data-on={i < finished || undefined} data-now={(data.phase === "work" && i === data.round - 1) || undefined} />
        ))}
      </div>
      <div className="nova-w-row nova-w-row-center">
        <Btn label="Zurücksetzen" round onClick={() => setData((was) => ({ ...INTERVAL_START, log: was.log }))}>
          <RotateCcw size={15} />
        </Btn>
        <Btn tone="primary" wide onClick={toggle}>
          {running ? <Pause size={15} fill="currentColor" /> : <Play size={15} fill="currentColor" />}
          {running ? "Pause" : data.phase === "done" ? "Nochmal" : over ? "Start" : "Weiter"}
        </Btn>
        <Btn label="Überspringen" round disabled={over} onClick={skip}>
          <SkipForward size={15} />
        </Btn>
      </div>
      <div className="pk-pomodoro-interval-steppers" data-locked={locked || undefined} inert={locked || undefined}>
        <Stepper label="Belastung" value={config.work} min={5} max={300} step={5} format={secondsText} onChange={(work) => setConfig({ work })} />
        <Stepper label="Pause" value={config.rest} min={0} max={180} step={5} format={secondsText} onChange={(rest) => setConfig({ rest })} />
        <Stepper label="Runden" value={config.rounds} min={1} max={30} format={(v) => `${v}×`} onChange={(rounds) => setConfig({ rounds })} />
        <Stepper label="Start in" value={config.prep} min={0} max={30} step={5} format={secondsText} onChange={(prep) => setConfig({ prep })} />
      </div>
      <div className="pk-pomodoro-interval-stats" data-two style={{ "--w-color": phase.color } as CSSProperties}>
        <span className="pk-pomodoro-interval-stat">
          <span>Dauer</span>
          <b>{formatSpan(intervalTotal(config) * SECOND)}</b>
          <span>
            {config.rounds}× {secondsText(config.work)}
          </span>
        </span>
        <span className="pk-pomodoro-interval-stat">
          <span>Heute geschafft</span>
          <b>
            {week.today} {week.today === 1 ? "Training" : "Trainings"}
          </b>
          <span>{week.total} in 7 Tagen</span>
        </span>
      </div>
    </div>
  );
}

export const intervalWidget = defineWidget<IntervalConfig>({
  kind: "interval",
  name: "Intervall-Timer",
  description: "Training im Wechsel: Belastung und Pause, Runden mit Signal. Mit Vorlagen wie Tabata.",
  category: "well",
  icon: Dumbbell,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { work: 40, rest: 20, rounds: 8, prep: 5 },
  keywords: "intervall training tabata hiit sport workout fitness belastung pause runden timer zirkel hiit",
  cardWidth: 312,
  Tile: IntervalTile,
  Card: IntervalCard,
});
