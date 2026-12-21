import { Check, Droplet, Flame, GlassWater, Leaf, Minus, Plus, Trash2, Wind } from "lucide-react";
import { type CSSProperties, useEffect, useRef, useState } from "react";
import { Btn, CardHead, Chips, Ring, Stepper, TileBox } from "../kit";
import { todayKey, useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";

// ---------------------------------------------------------------------------
// Atmen: a circle to breathe with
// ---------------------------------------------------------------------------

type Rhythm = "box" | "478" | "calm";
const RHYTHMS: Record<Rhythm, { label: string; steps: { name: string; seconds: number; size: "in" | "hold-in" | "out" | "hold-out" }[] }> = {
  box: {
    label: "Box 4-4-4-4",
    steps: [
      { name: "Einatmen", seconds: 4, size: "in" },
      { name: "Halten", seconds: 4, size: "hold-in" },
      { name: "Ausatmen", seconds: 4, size: "out" },
      { name: "Halten", seconds: 4, size: "hold-out" },
    ],
  },
  "478": {
    label: "4-7-8",
    steps: [
      { name: "Einatmen", seconds: 4, size: "in" },
      { name: "Halten", seconds: 7, size: "hold-in" },
      { name: "Ausatmen", seconds: 8, size: "out" },
    ],
  },
  calm: {
    label: "Ruhig 5-5",
    steps: [
      { name: "Einatmen", seconds: 5, size: "in" },
      { name: "Ausatmen", seconds: 5, size: "out" },
    ],
  },
};

/** Where a rhythm is after `ms`: the step, how far into it (0–1), the circle's size (0–1), the round. */
export function breathAt(rhythm: Rhythm, ms: number): { step: string; into: number; size: number; left: number; round: number } {
  const steps = RHYTHMS[rhythm].steps;
  const cycle = steps.reduce((sum, s) => sum + s.seconds, 0) * 1000;
  const round = Math.floor(ms / cycle);
  let t = ms % cycle;
  for (const step of steps) {
    const length = step.seconds * 1000;
    if (t < length) {
      const into = t / length;
      const eased = 0.5 - Math.cos(into * Math.PI) / 2;
      const size = step.size === "in" ? eased : step.size === "out" ? 1 - eased : step.size === "hold-in" ? 1 : 0;
      return { step: step.name, into, size, left: Math.ceil((length - t) / 1000), round };
    }
    t -= length;
  }
  return { step: steps[0]!.name, into: 0, size: 0, left: steps[0]!.seconds, round };
}

interface BreathConfig {
  rhythm: Rhythm;
}

function BreathTile({ size }: DockWidgetProps<BreathConfig>) {
  return (
    <TileBox className="nova-w-breath">
      <span className="nova-w-breath-orb" aria-hidden />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Atmen</b>
          <span className="nova-w-small">eine Minute Ruhe</span>
        </span>
      )}
    </TileBox>
  );
}

function BreathCard({ config, setConfig }: DockWidgetProps<BreathConfig>) {
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const now = useNow(50, startedAt !== null);
  const at = startedAt !== null ? breathAt(config.rhythm, now - startedAt) : null;
  return (
    <div className="nova-w-card nova-w-breath-card">
      <CardHead icon={Wind} title="Atmen">
        {at ? `Runde ${at.round + 1}` : null}
      </CardHead>
      <Chips label="Rhythmus" value={config.rhythm} options={(Object.keys(RHYTHMS) as Rhythm[]).map((value) => ({ value, label: RHYTHMS[value].label }))} onChange={(rhythm) => setConfig({ rhythm })} />
      <div className="nova-w-breath-stage">
        <span className="nova-w-breath-ring" style={{ "--s": (at ? 0.45 + at.size * 0.55 : 0.6).toFixed(3) } as CSSProperties} />
        <span className="nova-w-stack nova-w-center-text">
          <b className="nova-w-breath-step">{at ? at.step : "Bereit"}</b>
          <span className="nova-w-small">{at ? `${at.left} s` : "Folge dem Kreis"}</span>
        </span>
      </div>
      <Btn tone="primary" wide onClick={() => setStartedAt((s) => (s === null ? Date.now() : null))}>
        {startedAt === null ? "Beginnen" : "Aufhören"}
      </Btn>
    </div>
  );
}

export const breathWidget = defineWidget<BreathConfig>({
  kind: "breath",
  name: "Atmen",
  description: "Ein ruhiger Kreis zum Mitatmen: Box-Atmung, 4-7-8 oder einfach ruhig.",
  category: "well",
  icon: Wind,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { rhythm: "box" },
  keywords: "atmung entspannen stress ruhe meditation",
  cardWidth: 280,
  Tile: BreathTile,
  Card: BreathCard,
});

// ---------------------------------------------------------------------------
// Wasser: glasses today
// ---------------------------------------------------------------------------

interface WaterConfig {
  goal: number;
}
interface WaterData {
  day: string;
  glasses: number;
}

function useWater({ widget, preview }: DockWidgetProps<WaterConfig>) {
  const [data, setData] = useWidgetData<WaterData>(widget.id, { day: todayKey(), glasses: 0 }, !preview);
  useNow(60_000);
  const today = todayKey();
  const glasses = data.day === today ? data.glasses : 0;
  const change = (by: number) => setData((now) => ({ day: today, glasses: Math.max(0, Math.min(30, (now.day === today ? now.glasses : 0) + by)) }));
  return { glasses, change };
}

function Glass({ fill, size }: { fill: number; size: string }) {
  const level = 28 - Math.min(1, fill) * 22;
  return (
    <svg className="nova-w-glass" viewBox="0 0 24 32" style={{ width: size, height: `calc(${size} * 1.33)` }} aria-hidden>
      <defs>
        <clipPath id="nova-w-glass-clip">
          <path d="M4 3h16l-2 26H6z" />
        </clipPath>
      </defs>
      <g clipPath="url(#nova-w-glass-clip)">
        <rect x="0" y={level} width="24" height="32" className="nova-w-glass-water" />
        <path className="nova-w-glass-wave" d={`M0 ${level} q3 -1.6 6 0 t6 0 t6 0 t6 0 v4 h-24z`} />
      </g>
      <path d="M4 3h16l-2 26H6z" className="nova-w-glass-rim" />
    </svg>
  );
}

function WaterTile(props: DockWidgetProps<WaterConfig>) {
  const { glasses } = useWater(props);
  const { size, config } = props;
  return (
    <TileBox className="nova-w-water">
      <Glass fill={glasses / config.goal} size="1.9em" />
      {size === "s" ? (
        <b className="nova-w-water-count">{glasses}</b>
      ) : (
        <span className="nova-w-stack">
          <b className="nova-w-big">
            {glasses}/{config.goal}
          </b>
          <span className="nova-w-small">{glasses >= config.goal ? "geschafft!" : "Gläser heute"}</span>
        </span>
      )}
    </TileBox>
  );
}

function WaterCard(props: DockWidgetProps<WaterConfig>) {
  const { glasses, change } = useWater(props);
  const { config, setConfig } = props;
  const done = glasses >= config.goal;
  return (
    <div className="nova-w-card">
      <CardHead icon={GlassWater} title="Wasser" />
      <div className="nova-w-water-hero">
        <Glass fill={glasses / config.goal} size="64px" />
        <span className="nova-w-stack">
          <b className="nova-w-huge">
            {glasses}
            <span className="nova-w-water-of"> / {config.goal}</span>
          </b>
          <span className="nova-w-small">{done ? "Ziel erreicht – gut gemacht!" : `noch ${config.goal - glasses} ${config.goal - glasses === 1 ? "Glas" : "Gläser"}`}</span>
        </span>
      </div>
      <div className="nova-w-glasses" aria-hidden>
        {Array.from({ length: config.goal }, (_, i) => (
          <Droplet key={i} size={16} data-on={i < glasses || undefined} fill={i < glasses ? "currentColor" : "none"} />
        ))}
      </div>
      <div className="nova-w-row nova-w-row-center">
        <Btn label="Ein Glas weniger" round disabled={glasses === 0} onClick={() => change(-1)}>
          <Minus size={16} />
        </Btn>
        <Btn tone="primary" wide onClick={() => change(1)}>
          <Plus size={15} /> Ein Glas
        </Btn>
      </div>
      <Stepper label="Ziel am Tag" value={config.goal} min={4} max={16} format={(v) => `${v} Gläser`} onChange={(goal) => setConfig({ goal })} />
    </div>
  );
}

export const waterWidget = defineWidget<WaterConfig>({
  kind: "water",
  name: "Wasser",
  description: "Gläser zählen bis zum Tagesziel – das Glas füllt sich mit.",
  category: "well",
  icon: GlassWater,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { goal: 8 },
  keywords: "trinken wasser gesundheit glas",
  cardWidth: 270,
  Tile: WaterTile,
  Card: WaterCard,
});

// ---------------------------------------------------------------------------
// Gewohnheiten: a tick a day, and how long the streak is
// ---------------------------------------------------------------------------

interface HabitsData {
  habits: { id: string; name: string; days: string[] }[];
}
const HABITS_START: HabitsData = {
  habits: [
    { id: "h1", name: "Bewegung", days: [] },
    { id: "h2", name: "Lesen", days: [] },
    { id: "h3", name: "Früh schlafen", days: [] },
  ],
};

/** Days in a row up to today (or yesterday, while today is still open). */
export function streakOf(days: readonly string[], today = new Date()): number {
  const done = new Set(days);
  const cursor = new Date(today.getFullYear(), today.getMonth(), today.getDate());
  if (!done.has(todayKey(cursor))) cursor.setDate(cursor.getDate() - 1);
  let streak = 0;
  while (done.has(todayKey(cursor))) {
    streak++;
    cursor.setDate(cursor.getDate() - 1);
  }
  return streak;
}

const lastDays = (count: number) => {
  const now = new Date();
  return Array.from({ length: count }, (_, i) => todayKey(new Date(now.getFullYear(), now.getMonth(), now.getDate() - (count - 1 - i))));
};

function HabitsTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useWidgetData<HabitsData>(widget.id, HABITS_START, !preview);
  useNow(60_000);
  const today = todayKey();
  const done = data.habits.filter((h) => h.days.includes(today)).length;
  const total = data.habits.length || 1;
  return (
    <TileBox className="nova-w-habits">
      <Ring value={done / total} color="#4ade80" size={size === "s" ? 3 : 2.9}>
        {done === data.habits.length && data.habits.length > 0 ? <Check size="1.1em" strokeWidth={3} /> : <b className="nova-w-num nova-w-num-small">{done}</b>}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">
            {done} von {data.habits.length}
          </b>
          <span className="nova-w-small">Gewohnheiten heute</span>
        </span>
      )}
    </TileBox>
  );
}

function HabitsCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useWidgetData<HabitsData>(widget.id, HABITS_START, !preview);
  const [name, setName] = useState("");
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => () => keyboard(false), [keyboard]);
  useNow(60_000);
  const today = todayKey();
  const week = lastDays(7);
  const toggle = (id: string, day: string) =>
    setData((now) => ({ habits: now.habits.map((h) => (h.id !== id ? h : { ...h, days: h.days.includes(day) ? h.days.filter((d) => d !== day) : [...h.days, day].slice(-400) })) }));
  const add = () => {
    const trimmed = name.trim().slice(0, 40);
    if (!trimmed) return;
    setData((now) => ({ habits: [...now.habits, { id: `h${Date.now().toString(36)}`, name: trimmed, days: [] }].slice(0, 8) }));
    setName("");
  };
  return (
    <div className="nova-w-card">
      <CardHead icon={Leaf} title="Gewohnheiten" />
      <ul className="nova-w-habit-list">
        {data.habits.map((habit) => {
          const streak = streakOf(habit.days);
          return (
            <li key={habit.id}>
              <button type="button" className="nova-w-check" aria-pressed={habit.days.includes(today)} aria-label={`${habit.name} heute`} onClick={() => toggle(habit.id, today)}>
                <Check size={13} strokeWidth={3.2} />
              </button>
              <span className="nova-w-stack">
                <b>{habit.name}</b>
                <span className="nova-w-habit-week" aria-hidden>
                  {week.map((day) => (
                    <i key={day} data-on={habit.days.includes(day) || undefined} data-today={day === today || undefined} />
                  ))}
                </span>
              </span>
              {streak > 0 && (
                <span className="nova-w-streak" title={`${streak} Tage in Folge`}>
                  <Flame size={12} /> {streak}
                </span>
              )}
              <button type="button" className="nova-w-x nova-w-x-row" aria-label={`${habit.name} entfernen`} onClick={() => setData((now) => ({ habits: now.habits.filter((h) => h.id !== habit.id) }))}>
                <Trash2 size={11} />
              </button>
            </li>
          );
        })}
      </ul>
      {data.habits.length < 8 && (
        <form
          className="nova-w-add"
          onSubmit={(event) => {
            event.preventDefault();
            add();
          }}
        >
          <input ref={field} value={name} maxLength={40} placeholder="Neue Gewohnheit …" onPointerDown={() => keyboard(true)} onFocus={() => keyboard(true)} onChange={(event) => setName(event.target.value)} />
          <button type="submit" aria-label="Hinzufügen" disabled={!name.trim()}>
            <Plus size={15} />
          </button>
        </form>
      )}
    </div>
  );
}

export const habitsWidget = defineWidget<Record<string, unknown>>({
  kind: "habits",
  name: "Gewohnheiten",
  description: "Ein Haken am Tag für das, was dir wichtig ist – mit Serie und Wochenblick.",
  category: "well",
  icon: Leaf,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "habit tracker routine serie streak ziele",
  cardWidth: 290,
  Tile: HabitsTile,
  Card: HabitsCard,
});
