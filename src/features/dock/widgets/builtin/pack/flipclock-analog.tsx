import { Clock3, Clock9 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { CardHead, Chips, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./flipclock-analog.css";

// ---------------------------------------------------------------------------
// Shared: the time, the date, and a tick that lands on the second or the minute
// ---------------------------------------------------------------------------

/** What a picture (gallery, studio) shows: nothing ticks there. */
const SAMPLE = new Date(2026, 11, 17, 10, 9, 36);

/** The time now. It ticks exactly on the second or on the minute, and not at all when `live` is off. */
function useTick(everySecond: boolean, live: boolean): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    if (!live) return;
    setNow(new Date());
    let timer: ReturnType<typeof setTimeout> | undefined;
    const arm = () => {
      const at = new Date();
      const wait = everySecond ? 1000 - at.getMilliseconds() : 60_000 - (at.getSeconds() * 1000 + at.getMilliseconds());
      timer = setTimeout(() => {
        setNow(new Date());
        arm();
      }, wait + 15);
    };
    arm();
    return () => clearTimeout(timer);
  }, [everySecond, live]);
  return live ? now : SAMPLE;
}

const pad = (n: number) => String(n).padStart(2, "0");

function hourOf(at: Date, hour12: boolean): number {
  return hour12 ? at.getHours() % 12 || 12 : at.getHours();
}

const weekday = (at: Date) => at.toLocaleDateString("de-DE", { weekday: "short" });
const dayMonth = (at: Date) => at.toLocaleDateString("de-DE", { day: "numeric", month: "short" });
const longDate = (at: Date) => at.toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long" });

/** The calendar week (ISO). */
function isoWeek(at: Date): number {
  const t = new Date(Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()));
  t.setUTCDate(t.getUTCDate() + 4 - (t.getUTCDay() || 7));
  const first = Date.UTC(t.getUTCFullYear(), 0, 1);
  return Math.ceil(((t.getTime() - first) / 86_400_000 + 1) / 7);
}

const ON_OFF = [
  { value: "on", label: "An" },
  { value: "off", label: "Aus" },
] as const;

// ---------------------------------------------------------------------------
// Klappuhr
// ---------------------------------------------------------------------------

/** One flip card: the new number folds down over the old one, once, when it changes. */
function FlipDigit({ value, animate }: { value: string; animate: boolean }) {
  const last = useRef(value);
  const [old, setOld] = useState<string | null>(null);
  useEffect(() => {
    if (last.current === value) return;
    const before = last.current;
    last.current = value;
    if (!animate) {
      setOld(null);
      return;
    }
    setOld(before);
    const timer = setTimeout(() => setOld(null), 560);
    return () => clearTimeout(timer);
  }, [value, animate]);
  const folding = old !== null && old !== value;
  return (
    <span className="pk-flipclock-analog-card">
      <span className="pk-flipclock-analog-half pk-flipclock-analog-top">
        <i>{value}</i>
      </span>
      <span className="pk-flipclock-analog-half pk-flipclock-analog-bottom">
        <i>{folding ? old : value}</i>
      </span>
      {folding && (
        <>
          <span key={`t${old}${value}`} className="pk-flipclock-analog-half pk-flipclock-analog-top pk-flipclock-analog-fold-top">
            <i>{old}</i>
          </span>
          <span key={`b${old}${value}`} className="pk-flipclock-analog-half pk-flipclock-analog-bottom pk-flipclock-analog-fold-bottom">
            <i>{value}</i>
          </span>
        </>
      )}
    </span>
  );
}

function Pair({ text, animate }: { text: string; animate: boolean }) {
  return (
    <span className="pk-flipclock-analog-pair">
      <FlipDigit value={text[0] ?? "0"} animate={animate} />
      <FlipDigit value={text[1] ?? "0"} animate={animate} />
    </span>
  );
}

function Colon() {
  return (
    <span className="pk-flipclock-analog-colon" aria-hidden>
      <i />
      <i />
    </span>
  );
}

interface FlipConfig {
  hour12: boolean;
  seconds: boolean;
}

function FlipTile({ config, size, preview }: DockWidgetProps<FlipConfig>) {
  const at = useTick(false, !preview);
  const hours = pad(hourOf(at, config.hour12));
  const minutes = pad(at.getMinutes());
  return (
    <TileBox className="pk-flipclock-analog-tile">
      <span className="pk-flipclock-analog-flip" data-size={size} role="img" aria-label={`${hours}:${minutes} Uhr`}>
        <Pair text={hours} animate={!preview} />
        {size !== "s" && <Colon />}
        <Pair text={minutes} animate={!preview} />
      </span>
      {size === "l" && (
        <span className="pk-flipclock-analog-date">
          <b>{weekday(at)}</b>
          <span>{dayMonth(at)}</span>
        </span>
      )}
    </TileBox>
  );
}

function FlipCard({ config, setConfig, preview }: DockWidgetProps<FlipConfig>) {
  const at = useTick(config.seconds, !preview);
  const hours = pad(hourOf(at, config.hour12));
  return (
    <div className="nova-w-card">
      <CardHead icon={Clock9} title="Klappuhr">
        {config.hour12 ? (at.getHours() < 12 ? "AM" : "PM") : `KW ${isoWeek(at)}`}
      </CardHead>
      <div className="pk-flipclock-analog-stage">
        <span className="pk-flipclock-analog-flip" data-size="card" role="img" aria-label={`${hours}:${pad(at.getMinutes())} Uhr`}>
          <Pair text={hours} animate={!preview} />
          <Colon />
          <Pair text={pad(at.getMinutes())} animate={!preview} />
          {config.seconds && (
            <>
              <Colon />
              <Pair text={pad(at.getSeconds())} animate={!preview} />
            </>
          )}
        </span>
        <span className="pk-flipclock-analog-stage-text">
          <b>{longDate(at)}</b>
          <span className="nova-w-small">Kalenderwoche {isoWeek(at)}</span>
        </span>
      </div>
      <div className="pk-flipclock-analog-options">
        <div className="pk-flipclock-analog-option">
          <span>Format</span>
          <Chips
            label="Stundenformat"
            value={config.hour12 ? "12" : "24"}
            options={[
              { value: "24", label: "24 Std." },
              { value: "12", label: "12 Std." },
            ]}
            onChange={(v) => setConfig({ hour12: v === "12" })}
          />
        </div>
        <div className="pk-flipclock-analog-option">
          <span>Sekunden</span>
          <Chips label="Sekunden zeigen" value={config.seconds ? "on" : "off"} options={ON_OFF} onChange={(v) => setConfig({ seconds: v === "on" })} />
        </div>
      </div>
    </div>
  );
}

export const flipclockWidget = defineWidget<FlipConfig>({
  kind: "flipclock",
  name: "Klappuhr",
  description: "Die Uhrzeit im Fallblatt-Stil: Die Blätter klappen nur, wenn die Minute wechselt.",
  category: "time",
  icon: Clock9,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { hour12: false, seconds: false },
  keywords: "uhr klappuhr fallblatt flip klappzahlen zeit uhrzeit retro digital minute datum",
  cardWidth: 300,
  Tile: FlipTile,
  Card: FlipCard,
});

// ---------------------------------------------------------------------------
// Analoguhr
// ---------------------------------------------------------------------------

const MARKS = Array.from({ length: 60 }, (_, i) => i);
const NUMBERS = Array.from({ length: 12 }, (_, i) => i + 1);

/** A classic dial. The hands sit where the time is and jump; nothing glides. */
function Dial({ at, look, seconds, numbers, big }: { at: Date; look: Look; seconds: boolean; numbers: boolean; big?: boolean }) {
  const s = at.getSeconds();
  const m = at.getMinutes();
  const hourTurn = ((at.getHours() % 12) + m / 60) * 30;
  const minuteTurn = (m + s / 60) * 6;
  return (
    <span className="pk-flipclock-analog-clock" data-look={look} data-big={big || undefined} role="img" aria-label={`${pad(at.getHours())}:${pad(m)} Uhr`}>
      <svg viewBox="0 0 100 100" aria-hidden>
        <circle cx="50" cy="50" r="47.5" className="pk-flipclock-analog-plate" />
        {MARKS.filter((i) => big || i % 5 === 0).map((i) => (
          <line key={i} x1="50" y1={i % 5 === 0 ? 6.5 : 6} x2="50" y2={i % 5 === 0 ? 13 : 9} className={i % 5 === 0 ? "pk-flipclock-analog-major" : "pk-flipclock-analog-minor"} transform={`rotate(${i * 6} 50 50)`} />
        ))}
        {big &&
          numbers &&
          NUMBERS.map((n) => {
            const a = (n * Math.PI) / 6;
            return (
              <text key={n} x={50 + 33 * Math.sin(a)} y={50 - 33 * Math.cos(a)} textAnchor="middle" dominantBaseline="central" className="pk-flipclock-analog-num">
                {n}
              </text>
            );
          })}
        <line x1="50" y1="57" x2="50" y2="27" className="pk-flipclock-analog-h" transform={`rotate(${hourTurn} 50 50)`} />
        <line x1="50" y1="60" x2="50" y2="14" className="pk-flipclock-analog-m" transform={`rotate(${minuteTurn} 50 50)`} />
        {seconds && <line x1="50" y1="64" x2="50" y2="9" className="pk-flipclock-analog-s" transform={`rotate(${s * 6} 50 50)`} />}
        <circle cx="50" cy="50" r="3" className="pk-flipclock-analog-pin" />
        <circle cx="50" cy="50" r="1.1" className="pk-flipclock-analog-pin-hole" />
      </svg>
    </span>
  );
}

type Look = "light" | "dark";

interface AnalogConfig {
  look: Look;
  seconds: boolean;
  numbers: boolean;
}

function AnalogTile({ config, size, preview }: DockWidgetProps<AnalogConfig>) {
  const at = useTick(config.seconds, !preview);
  return (
    <TileBox className="pk-flipclock-analog-tile">
      <Dial at={at} look={config.look} seconds={config.seconds} numbers={false} />
      {size !== "s" && (
        <span className="pk-flipclock-analog-date">
          <span className="pk-flipclock-analog-time">{`${pad(at.getHours())}:${pad(at.getMinutes())}`}</span>
          {size === "l" && <b>{weekday(at)}</b>}
          {size === "l" && <span>{dayMonth(at)}</span>}
        </span>
      )}
    </TileBox>
  );
}

function AnalogCard({ config, setConfig, preview }: DockWidgetProps<AnalogConfig>) {
  const at = useTick(config.seconds, !preview);
  return (
    <div className="nova-w-card">
      <CardHead icon={Clock3} title="Analoguhr">
        KW {isoWeek(at)}
      </CardHead>
      <div className="pk-flipclock-analog-stage">
        <Dial at={at} look={config.look} seconds={config.seconds} numbers={config.numbers} big />
        <span className="pk-flipclock-analog-stage-text">
          <span className="pk-flipclock-analog-time">
            {`${pad(at.getHours())}:${pad(at.getMinutes())}`}
            {config.seconds && <small>{pad(at.getSeconds())}</small>}
          </span>
          <span className="nova-w-small">{longDate(at)}</span>
        </span>
      </div>
      <div className="pk-flipclock-analog-options">
        <div className="pk-flipclock-analog-option">
          <span>Zifferblatt</span>
          <Chips
            label="Zifferblatt"
            value={config.look}
            options={[
              { value: "light", label: "Hell" },
              { value: "dark", label: "Dunkel" },
            ]}
            onChange={(look) => setConfig({ look })}
          />
        </div>
        <div className="pk-flipclock-analog-option">
          <span>Sekundenzeiger</span>
          <Chips label="Sekundenzeiger" value={config.seconds ? "on" : "off"} options={ON_OFF} onChange={(v) => setConfig({ seconds: v === "on" })} />
        </div>
        <div className="pk-flipclock-analog-option">
          <span>Zahlen</span>
          <Chips label="Zahlen zeigen" value={config.numbers ? "on" : "off"} options={ON_OFF} onChange={(v) => setConfig({ numbers: v === "on" })} />
        </div>
      </div>
    </div>
  );
}

export const analogWidget = defineWidget<AnalogConfig>({
  kind: "analog",
  name: "Analoguhr",
  description: "Ein klassisches Zifferblatt mit Stunden-, Minuten- und Sekundenzeiger, hell oder dunkel.",
  category: "time",
  icon: Clock3,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { look: "light", seconds: true, numbers: true },
  keywords: "uhr analog analoguhr zeiger zifferblatt zeit uhrzeit klassisch sekunden",
  cardWidth: 280,
  Tile: AnalogTile,
  Card: AnalogCard,
});
