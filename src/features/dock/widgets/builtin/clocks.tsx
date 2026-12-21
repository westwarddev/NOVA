import { Clock4 } from "lucide-react";
import { type CSSProperties, useEffect, useRef, useState } from "react";
import { CardHead, Chips, TileBox } from "../kit";
import { useNow } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./clocks.css";

type Face = "words" | "binary" | "flip" | "analog";
const FACES: Record<Face, string> = { words: "Wortuhr", binary: "Binär", flip: "Klappzahlen", analog: "Zeiger" };

// ---------------------------------------------------------------------------
// Wortuhr: the time in German words, as one says it
// ---------------------------------------------------------------------------

const HOURS = ["ZWÖLF", "EINS", "ZWEI", "DREI", "VIER", "FÜNF", "SECHS", "SIEBEN", "ACHT", "NEUN", "ZEHN", "ELF"] as const;

/** The words that are lit at a time (rounded down to five minutes), in the order they are said. */
export function timeWords(hours: number, minutes: number): string[] {
  const five = Math.floor(minutes / 5);
  const next = (hours + 1) % 12;
  const hour = (h: number, exact: boolean) => (h % 12 === 1 && exact ? "EIN" : HOURS[h % 12]!);
  const at = hours % 12;
  switch (five) {
    case 0:
      return ["ES", "IST", hour(at, true), "UHR"];
    case 1:
      return ["ES", "IST", "FÜNF·", "NACH", hour(at, false)];
    case 2:
      return ["ES", "IST", "ZEHN·", "NACH", hour(at, false)];
    case 3:
      return ["ES", "IST", "VIERTEL", "NACH", hour(at, false)];
    case 4:
      return ["ES", "IST", "ZWANZIG", "NACH", hour(at, false)];
    case 5:
      return ["ES", "IST", "FÜNF·", "VOR", "HALB", hour(next, false)];
    case 6:
      return ["ES", "IST", "HALB", hour(next, false)];
    case 7:
      return ["ES", "IST", "FÜNF·", "NACH", "HALB", hour(next, false)];
    case 8:
      return ["ES", "IST", "ZWANZIG", "VOR", hour(next, false)];
    case 9:
      return ["ES", "IST", "VIERTEL", "VOR", hour(next, false)];
    case 10:
      return ["ES", "IST", "ZEHN·", "VOR", hour(next, false)];
    default:
      return ["ES", "IST", "FÜNF·", "VOR", hour(next, false)];
  }
}

/** Every word of the face, in reading order ("FÜNF·"/"ZEHN·" are the minutes, the others hours). */
const BOARD = ["ES", "IST", "FÜNF·", "ZEHN·", "ZWANZIG", "VIERTEL", "VOR", "NACH", "HALB", "EIN", "EINS", "ZWEI", "DREI", "VIER", "FÜNF", "SECHS", "SIEBEN", "ACHT", "NEUN", "ZEHN", "ELF", "ZWÖLF", "UHR"];

function Words({ hours, minutes, dense }: { hours: number; minutes: number; dense?: boolean }) {
  const lit = timeWords(hours, minutes);
  const rest = minutes % 5;
  return (
    <span className="nova-w-wordclock" data-dense={dense || undefined}>
      <span className="nova-w-wordclock-board">
        {BOARD.map((word) => {
          // "EIN" and "EINS" share their letters on a real board; here each lights on its own.
          const on = lit.includes(word);
          return (
            <i key={word} data-on={on || undefined}>
              {word.replace("·", "")}
            </i>
          );
        })}
      </span>
      <span className="nova-w-wordclock-dots" aria-hidden>
        {[0, 1, 2, 3].map((i) => (
          <b key={i} data-on={i < rest || undefined} />
        ))}
      </span>
    </span>
  );
}

/** The lit words alone, for a tile: "VIERTEL NACH DREI". */
const spoken = (hours: number, minutes: number) =>
  timeWords(hours, minutes)
    .filter((w) => w !== "ES" && w !== "IST")
    .map((w) => w.replace("·", ""))
    .join(" ");

// ---------------------------------------------------------------------------
// Binär, Klappzahlen, Zeiger
// ---------------------------------------------------------------------------

function Binary({ hours, minutes, seconds }: { hours: number; minutes: number; seconds: number }) {
  const digits = [hours, minutes, seconds].flatMap((n) => [Math.floor(n / 10), n % 10]);
  const heights = [2, 4, 3, 4, 3, 4];
  return (
    <span className="nova-w-binary" aria-label={`${hours}:${minutes}`}>
      {digits.map((digit, column) => (
        <span key={column} className="nova-w-binary-col" data-gap={column === 2 || column === 4 || undefined}>
          {[8, 4, 2, 1].map((bit) => (
            <i key={bit} data-off={bit >= 1 << heights[column]! || undefined} data-on={(digit & bit) !== 0 || undefined} />
          ))}
        </span>
      ))}
    </span>
  );
}

/** One flip card: the new number folds down over the old one. */
function FlipDigit({ value }: { value: string }) {
  const [shown, setShown] = useState(value);
  const [old, setOld] = useState(value);
  const [flipping, setFlipping] = useState(false);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    if (value === shown) return;
    setOld(shown);
    setShown(value);
    setFlipping(true);
    const timer = setTimeout(() => setFlipping(false), 620);
    return () => clearTimeout(timer);
    // shown is the previous value here on purpose.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);
  return (
    <span className="nova-w-flip-card" data-flipping={flipping || undefined}>
      <span className="nova-w-flip-top">{shown}</span>
      <span className="nova-w-flip-bottom">{flipping ? old : shown}</span>
      {flipping && (
        <>
          <span className="nova-w-flip-fold-top">{old}</span>
          <span className="nova-w-flip-fold-bottom">{shown}</span>
        </>
      )}
    </span>
  );
}

function Flip({ hours, minutes }: { hours: number; minutes: number }) {
  const text = `${String(hours).padStart(2, "0")}${String(minutes).padStart(2, "0")}`;
  return (
    <span className="nova-w-flip" aria-label={`${hours}:${minutes}`}>
      <FlipDigit value={text[0]!} />
      <FlipDigit value={text[1]!} />
      <span className="nova-w-flip-colon" aria-hidden>
        :
      </span>
      <FlipDigit value={text[2]!} />
      <FlipDigit value={text[3]!} />
    </span>
  );
}

function Analog({ hours, minutes, seconds, ticks = true }: { hours: number; minutes: number; seconds: number; ticks?: boolean }) {
  const hand = (turn: number) => ({ transform: `rotate(${turn * 360}deg)` }) as CSSProperties;
  return (
    <span className="nova-w-analog" aria-label={`${hours}:${minutes}`}>
      <svg viewBox="0 0 100 100" aria-hidden>
        <circle cx="50" cy="50" r="47" className="nova-w-analog-face" />
        {ticks &&
          Array.from({ length: 60 }, (_, i) => (
            <line key={i} x1="50" y1={i % 5 === 0 ? 7 : 6} x2="50" y2={i % 5 === 0 ? 14 : 9} className={i % 5 === 0 ? "nova-w-analog-hour" : "nova-w-analog-minute"} transform={`rotate(${i * 6} 50 50)`} />
          ))}
        <g style={hand(((hours % 12) + minutes / 60) / 12)} className="nova-w-analog-hand">
          <line x1="50" y1="54" x2="50" y2="27" className="nova-w-analog-h" />
        </g>
        <g style={hand((minutes + seconds / 60) / 60)} className="nova-w-analog-hand">
          <line x1="50" y1="56" x2="50" y2="15" className="nova-w-analog-m" />
        </g>
        <g style={hand(seconds / 60)} className="nova-w-analog-hand nova-w-analog-second">
          <line x1="50" y1="60" x2="50" y2="12" className="nova-w-analog-s" />
        </g>
        <circle cx="50" cy="50" r="2.6" className="nova-w-analog-pin" />
      </svg>
    </span>
  );
}

// ---------------------------------------------------------------------------
// The widget
// ---------------------------------------------------------------------------

interface ClockConfig {
  face: Face;
}

function ClockTile({ config, size }: DockWidgetProps<ClockConfig>) {
  const seconds = config.face === "binary" || config.face === "analog";
  const at = new Date(useNow(seconds ? 1000 : 15_000));
  const [h, m, s] = [at.getHours(), at.getMinutes(), at.getSeconds()];
  const face = size === "s" && config.face !== "binary" ? "analog" : config.face;
  return (
    <TileBox className={`nova-w-clocks nova-w-clocks-${face}`}>
      {face === "words" ? (
        <span className="nova-w-wordclock-line">{spoken(h, m)}</span>
      ) : face === "binary" ? (
        <Binary hours={h} minutes={m} seconds={s} />
      ) : face === "flip" ? (
        <Flip hours={h} minutes={m} />
      ) : (
        <Analog hours={h} minutes={m} seconds={s} ticks={false} />
      )}
    </TileBox>
  );
}

function ClockCard({ config, setConfig }: DockWidgetProps<ClockConfig>) {
  const at = new Date(useNow(1000));
  const [h, m, s] = [at.getHours(), at.getMinutes(), at.getSeconds()];
  return (
    <div className="nova-w-card nova-w-clocks-card">
      <CardHead icon={Clock4} title="Uhren" />
      <Chips label="Zifferblatt" value={config.face} options={(Object.keys(FACES) as Face[]).map((value) => ({ value, label: FACES[value] }))} onChange={(face) => setConfig({ face })} />
      <div className="nova-w-clocks-stage" data-face={config.face}>
        {config.face === "words" ? (
          <Words hours={h} minutes={m} />
        ) : config.face === "binary" ? (
          <>
            <Binary hours={h} minutes={m} seconds={s} />
            <span className="nova-w-small">Stunden · Minuten · Sekunden, von unten 1 · 2 · 4 · 8</span>
          </>
        ) : config.face === "flip" ? (
          <Flip hours={h} minutes={m} />
        ) : (
          <Analog hours={h} minutes={m} seconds={s} />
        )}
      </div>
    </div>
  );
}

export const clocksWidget = defineWidget<ClockConfig>({
  kind: "clocks",
  name: "Uhren",
  description: "Vier Zifferblätter: Wortuhr („Viertel nach drei“), binär, mit Klappzahlen oder mit Zeigern.",
  category: "time",
  icon: Clock4,
  sizes: ["s", "m", "l"],
  defaultSize: "l",
  defaults: { face: "words" },
  keywords: "uhr wortuhr binär flip analog zifferblatt zeit",
  cardWidth: 300,
  Tile: ClockTile,
  Card: ClockCard,
});
