import { Moon, PersonStanding, Play, SkipBack, SkipForward, Square } from "lucide-react";
import { useEffect } from "react";
import { Btn, CardHead, Chips, Ring, Stepper, TileBox } from "../../kit";
import { chime, todayKey, useNow, useWidgetData, useWidgetDataRead } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./sleepcalc-stretch.css";

// ---------------------------------------------------------------------------
// Schlafrechner: when to get up or go to bed, in cycles of 90 minutes
// ---------------------------------------------------------------------------

type SleepMode = "wake" | "bed";
interface SleepConfig {
  mode: SleepMode;
  /** Minutes since midnight. */
  at: number;
  /** Minutes it takes to fall asleep. */
  fall: number;
}

const CYCLE = 90;
const pad = (n: number) => String(n).padStart(2, "0");
function clock(minutes: number): string {
  const m = ((Math.round(minutes) % 1440) + 1440) % 1440;
  return `${pad(Math.floor(m / 60))}:${pad(m % 60)}`;
}
function hours(cycles: number): string {
  return `${String((cycles * CYCLE) / 60).replace(".", ",")} Std`;
}

/** The times that fit: in "wake" mode when to be in bed for each number of cycles, else when to wake. */
function sleepTimes(config: SleepConfig): { cycles: number; time: string }[] {
  const order = config.mode === "wake" ? [6, 5, 4, 3] : [3, 4, 5, 6];
  return order.map((cycles) => ({
    cycles,
    time: clock(config.mode === "wake" ? config.at - config.fall - cycles * CYCLE : config.at + config.fall + cycles * CYCLE),
  }));
}

function bestTime(config: SleepConfig): string {
  return sleepTimes(config).find((t) => t.cycles === 5)?.time ?? "--:--";
}

function SleepTile({ config, size }: DockWidgetProps<SleepConfig>) {
  const label = config.mode === "wake" ? "Ins Bett um" : "Aufstehen um";
  if (size === "s") {
    return (
      <TileBox className="pk-sleepcalc-stretch-tile-s">
        <Moon size={15} strokeWidth={2.2} aria-hidden />
        <b className="nova-w-mid">{bestTime(config)}</b>
      </TileBox>
    );
  }
  if (size === "m") {
    return (
      <TileBox>
        <Moon size={20} strokeWidth={2.2} color="var(--dock-accent)" aria-hidden />
        <span className="nova-w-stack">
          <span className="nova-w-small">{label}</span>
          <b className="nova-w-big">{bestTime(config)}</b>
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox>
      <span className="pk-sleepcalc-stretch-times">
        {sleepTimes(config).map((t) => (
          <span key={t.cycles}>
            <b>{t.time}</b>
            <small>{t.cycles}×</small>
          </span>
        ))}
      </span>
    </TileBox>
  );
}

function SleepCard({ config, setConfig, preview }: DockWidgetProps<SleepConfig>) {
  const hour = Math.floor(config.at / 60);
  const minute = config.at % 60;
  const wake = config.mode === "wake";
  const now = () => {
    const d = new Date();
    return Math.min(1435, Math.ceil((d.getHours() * 60 + d.getMinutes()) / 5) * 5);
  };
  return (
    <div className="nova-w-card">
      <CardHead icon={Moon} title="Schlafrechner">
        {hours(5)} ideal
      </CardHead>
      <ModeChips value={config.mode} onChange={(mode) => setConfig({ mode })} />
      <div className="pk-sleepcalc-stretch-steppers">
        <Stepper label={wake ? "Aufstehen Std" : "Bett Std"} value={hour} min={0} max={23} format={pad} onChange={(h) => setConfig({ at: h * 60 + minute })} />
        <Stepper label="Minuten" value={minute} min={0} max={55} step={5} format={pad} onChange={(m) => setConfig({ at: hour * 60 + m })} />
      </div>
      <div className="pk-sleepcalc-stretch-results">
        {sleepTimes(config).map((t) => (
          <div key={t.cycles} className="pk-sleepcalc-stretch-row" data-best={t.cycles === 5 || undefined}>
            <b>{t.time}</b>
            <span>
              {t.cycles} Zyklen · {hours(t.cycles)}
            </span>
            {t.cycles === 5 ? <em>ideal</em> : t.cycles === 6 ? <em>erholt</em> : null}
          </div>
        ))}
      </div>
      <Stepper label="Einschlafen" value={config.fall} min={0} max={45} step={5} format={(v) => `${v} Min`} onChange={(fall) => setConfig({ fall })} />
      <div className="nova-w-row">
        <Btn wide onClick={() => setConfig({ mode: "bed", at: preview ? 23 * 60 : now() })}>
          Ich gehe jetzt ins Bett
        </Btn>
      </div>
      <p className="pk-sleepcalc-stretch-note">Ein Schlafzyklus dauert etwa 90 Minuten. Wer mitten in einem Zyklus geweckt wird, fühlt sich gerädert.</p>
    </div>
  );
}

function ModeChips({ value, onChange }: { value: SleepMode; onChange: (mode: SleepMode) => void }) {
  return (
    <Chips
      label="Modus"
      value={value}
      options={[
        { value: "wake", label: "Aufstehen um" },
        { value: "bed", label: "Ins Bett um" },
      ]}
      onChange={onChange}
    />
  );
}

export const sleepcalcWidget = defineWidget<SleepConfig>({
  kind: "sleepcalc",
  name: "Schlafrechner",
  description: "Wann du ins Bett oder aufstehen solltest, in 90-Minuten-Schlafzyklen.",
  category: "well",
  icon: Moon,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { mode: "wake", at: 7 * 60, fall: 15 },
  keywords: "schlaf schlafen zyklus zyklen aufstehen bett wecker einschlafen nacht müde ausgeschlafen rechner",
  cardWidth: 320,
  Tile: SleepTile,
  Card: SleepCard,
});

// ---------------------------------------------------------------------------
// Dehnpause: short exercises one after another with a timer
// ---------------------------------------------------------------------------

type Focus = "all" | "neck" | "back" | "hands";
interface StretchConfig {
  focus: Focus;
  /** Seconds per exercise. */
  seconds: number;
}
interface StretchData {
  startedAt: number | null;
  day: string;
  count: number;
}
interface Exercise {
  name: string;
  hint: string;
  area: Exclude<Focus, "all">;
}

const EXERCISES: readonly Exercise[] = [
  { name: "Nacken kippen", hint: "Ohr langsam zur Schulter, nach der Hälfte der Zeit die Seite wechseln.", area: "neck" },
  { name: "Schultern kreisen", hint: "Beide Schultern groß nach hinten kreisen, die Arme hängen locker.", area: "neck" },
  { name: "Arm überkreuzen", hint: "Einen Arm quer vor die Brust ziehen, nach der Hälfte wechseln.", area: "neck" },
  { name: "Brust öffnen", hint: "Hände hinter dem Rücken verschränken und die Arme sanft heben.", area: "neck" },
  { name: "Strecken", hint: "Aufstehen, Hände über den Kopf und dich so lang machen wie möglich.", area: "back" },
  { name: "Sitzende Drehung", hint: "Oberkörper zur Seite drehen, Blick über die Schulter, dann wechseln.", area: "back" },
  { name: "Katzenbuckel", hint: "Im Sitzen den Rücken rund machen, dann wieder aufrichten.", area: "back" },
  { name: "Auf die Zehen", hint: "Aufstehen und langsam auf die Zehenspitzen und zurück. Das weckt die Waden.", area: "back" },
  { name: "Handgelenke kreisen", hint: "Fäuste machen und die Handgelenke in beide Richtungen kreisen.", area: "hands" },
  { name: "Finger spreizen", hint: "Finger weit spreizen, kurz halten, dann zur Faust schließen.", area: "hands" },
  { name: "Handgelenk dehnen", hint: "Arm gerade vor dir, Finger mit der anderen Hand sanft zurückziehen.", area: "hands" },
  { name: "Augen ausruhen", hint: "Schau 20 Sekunden aus dem Fenster in die Ferne und blinzle dabei.", area: "hands" },
];

function exercisesFor(focus: Focus): readonly Exercise[] {
  return focus === "all" ? EXERCISES : EXERCISES.filter((e) => e.area === focus);
}

const FOCUS_OPTIONS: readonly { value: Focus; label: string }[] = [
  { value: "all", label: "Alles" },
  { value: "neck", label: "Nacken" },
  { value: "back", label: "Rücken" },
  { value: "hands", label: "Hände" },
];
const SECONDS_OPTIONS: readonly { value: number; label: string }[] = [
  { value: 20, label: "20 s" },
  { value: 30, label: "30 s" },
  { value: 45, label: "45 s" },
  { value: 60, label: "60 s" },
];

/** A finished session is chimed once, however many drawings of the widget see it. */
const chimed = new Set<number>();

function useStretch({ widget, config, preview }: DockWidgetProps<StretchConfig>) {
  const [data, setData] = useWidgetData<StretchData>(widget.id, { startedAt: null, day: todayKey(), count: 0 }, !preview);
  const read = useWidgetDataRead(widget.id);
  const list = exercisesFor(config.focus);
  const slot = config.seconds * 1000;
  const total = list.length * slot;
  const startedAt = preview ? null : data.startedAt;
  const running = preview || startedAt !== null;
  const now = useNow(1000, startedAt !== null);
  const today = todayKey();
  const count = preview ? 3 : data.day === today ? data.count : 0;

  // A picture shows a session a little way in; otherwise: where the clock is.
  const elapsed = preview ? slot + slot * 0.4 : startedAt !== null ? Math.max(0, Math.min(now - startedAt, total - 1)) : 0;
  const index = Math.min(list.length - 1, Math.floor(elapsed / slot));
  const left = Math.max(1, Math.ceil((slot - (elapsed % slot)) / 1000));
  const exercise = list[index] ?? EXERCISES[0]!;

  useEffect(() => {
    if (preview || !read || startedAt === null || now - startedAt < total) return;
    const fresh = now - startedAt < total + 60_000;
    if (fresh && !chimed.has(startedAt)) {
      chimed.add(startedAt);
      chime(2);
    }
    setData((cur) => (cur.startedAt === startedAt ? { startedAt: null, day: today, count: fresh ? (cur.day === today ? cur.count : 0) + 1 : cur.day === today ? cur.count : 0 } : cur));
  }, [preview, read, startedAt, now, total, today, setData]);

  const jump = (slotIndex: number) => setData((cur) => ({ ...cur, startedAt: Date.now() - Math.max(0, slotIndex) * slot }));
  return {
    running,
    list,
    index,
    left,
    exercise,
    count,
    progress: running ? Math.min(1, (slot - left * 1000 + 1000) / slot) : 0,
    start: () => jump(0),
    stop: () => setData((cur) => ({ ...cur, startedAt: null })),
    next: () => jump(index + 1),
    back: () => jump(index - 1),
  };
}

function StretchTile(props: DockWidgetProps<StretchConfig>) {
  const s = useStretch(props);
  const { size } = props;
  if (!s.running) {
    return (
      <TileBox className={size === "s" ? "pk-sleepcalc-stretch-tile-s" : undefined}>
        <PersonStanding size={size === "s" ? 18 : 22} strokeWidth={2.2} color="var(--dock-accent)" aria-hidden />
        {size === "s" ? (
          s.count > 0 ? <b className="nova-w-small">{s.count}×</b> : null
        ) : (
          <span className="nova-w-stack">
            <b className="nova-w-mid">Dehnpause</b>
            <span className="nova-w-small">{s.count > 0 ? `heute ${s.count}×` : "kurz bewegen"}</span>
          </span>
        )}
      </TileBox>
    );
  }
  return (
    <TileBox>
      <Ring value={s.progress} size={size === "s" ? 2.9 : 2.7}>
        <b className="nova-w-num">{s.left}</b>
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{s.exercise.name}</b>
          <span className="nova-w-small">
            {s.index + 1} von {s.list.length}
          </span>
        </span>
      )}
    </TileBox>
  );
}

function StretchCard(props: DockWidgetProps<StretchConfig>) {
  const s = useStretch(props);
  const { config, setConfig } = props;
  if (s.running) {
    return (
      <div className="nova-w-card">
        <CardHead icon={PersonStanding} title="Dehnpause">
          {s.index + 1} / {s.list.length}
        </CardHead>
        <div className="pk-sleepcalc-stretch-stage">
          <Ring value={s.progress} size={6.4} width={3}>
            <span className="pk-sleepcalc-stretch-secs">{s.left}</span>
          </Ring>
          <b className="pk-sleepcalc-stretch-name">{s.exercise.name}</b>
          <span className="pk-sleepcalc-stretch-hint">{s.exercise.hint}</span>
        </div>
        <div className="pk-sleepcalc-stretch-dots" aria-hidden>
          {s.list.map((e, i) => (
            <i key={e.name} data-done={i < s.index || undefined} data-now={i === s.index || undefined} />
          ))}
        </div>
        <div className="nova-w-row nova-w-row-center">
          <Btn round label="Zurück" onClick={s.back}>
            <SkipBack size={16} />
          </Btn>
          <Btn wide tone="danger" onClick={s.stop}>
            <Square size={14} /> Beenden
          </Btn>
          <Btn round label="Weiter" onClick={s.next}>
            <SkipForward size={16} />
          </Btn>
        </div>
      </div>
    );
  }
  const minutes = Math.max(1, Math.round((s.list.length * config.seconds) / 60));
  return (
    <div className="nova-w-card">
      <CardHead icon={PersonStanding} title="Dehnpause">
        {s.count > 0 ? `heute ${s.count}×` : null}
      </CardHead>
      <Chips label="Bereich" value={config.focus} options={FOCUS_OPTIONS} onChange={(focus) => setConfig({ focus })} />
      <Chips label="Dauer pro Übung" value={config.seconds} options={SECONDS_OPTIONS} onChange={(seconds) => setConfig({ seconds })} />
      <ul className="pk-sleepcalc-stretch-list">
        {s.list.map((e) => (
          <li key={e.name}>
            {e.name}
            <span>{config.seconds} s</span>
          </li>
        ))}
      </ul>
      <Btn tone="primary" wide onClick={s.start}>
        <Play size={15} /> Start · ca. {minutes} Min
      </Btn>
    </div>
  );
}

export const stretchWidget = defineWidget<StretchConfig>({
  kind: "stretch",
  name: "Dehnpause",
  description: "Kurze Dehnübungen nacheinander mit Timer: Nacken, Rücken und Hände.",
  category: "well",
  icon: PersonStanding,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { focus: "all", seconds: 30 },
  keywords: "dehnen dehnung stretching übung übungen pause bewegung nacken rücken schultern augen handgelenk sitzen gesund",
  cardWidth: 300,
  Tile: StretchTile,
  Card: StretchCard,
});
