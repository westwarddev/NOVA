import type { CSSProperties, ReactNode } from "react";
import { cn } from "@/lib/cn";
import { type ClockParts, handAngles, type WallClock } from "./time";
import { wordClockLanguage, wordClockText } from "./words";

/** Thin and large, nothing but the time. Sized by the caller through `className`. */
export function MinimalFace({ clock, showSeconds, className, font }: { clock: ClockParts; showSeconds: boolean; className?: string; font?: CSSProperties }) {
  return (
    <p className="flex items-baseline whitespace-nowrap tabular-nums" aria-label={`Es ist ${clock.time} Uhr`}>
      <span className={cn("leading-none font-extralight tracking-tight text-fg", className)} style={font}>
        {clock.time}
      </span>
      {showSeconds && <span className="ml-1.5 text-xl font-extralight text-fg-subtle">{clock.seconds}</span>}
      {clock.period && <span className="ml-1.5 text-sm font-light text-fg-subtle">{clock.period}</span>}
    </p>
  );
}

/**
 * Clean analog dial. Hands are placed with SVG attributes and no transition:
 * nothing runs between ticks, and the hands cannot spin backwards at the top of the minute.
 */
export function AnalogFace({ wall, label, showSeconds, showNumbers = false, className }: {
  wall: WallClock;
  label: string;
  showSeconds: boolean;
  showNumbers?: boolean;
  className?: string;
}) {
  const angles = handAngles(wall);
  return (
    <svg viewBox="0 0 100 100" role="img" aria-label={`Es ist ${label} Uhr`} className={cn("block aspect-square", className)}>
      <circle cx="50" cy="50" r="48.5" strokeWidth="1" className="fill-white/[0.03] stroke-line-strong" />
      {Array.from({ length: 12 }, (_, i) => (
        <line
          key={i}
          x1="50"
          y1="5"
          x2="50"
          y2={i % 3 === 0 ? 10.5 : 8}
          strokeWidth={i % 3 === 0 ? 1.4 : 0.8}
          strokeLinecap="round"
          transform={`rotate(${i * 30} 50 50)`}
          className={i % 3 === 0 ? "stroke-fg-muted" : "stroke-fg-subtle"}
        />
      ))}
      {showNumbers &&
        Array.from({ length: 12 }, (_, i) => {
          const radians = ((i + 1) * Math.PI) / 6;
          return (
            <text
              key={i}
              x={50 + 33.5 * Math.sin(radians)}
              y={50 - 33.5 * Math.cos(radians)}
              fontSize="7.5"
              textAnchor="middle"
              dominantBaseline="central"
              className="fill-fg-muted tabular-nums"
            >
              {i + 1}
            </text>
          );
        })}
      <line data-hand="hour" x1="50" y1="53" x2="50" y2="26" strokeWidth="2.8" strokeLinecap="round" transform={`rotate(${angles.hour} 50 50)`} className="stroke-fg" />
      <line data-hand="minute" x1="50" y1="54" x2="50" y2="14" strokeWidth="1.8" strokeLinecap="round" transform={`rotate(${angles.minute} 50 50)`} className="stroke-fg" />
      {showSeconds && (
        <line data-hand="second" x1="50" y1="56" x2="50" y2="11" strokeWidth="0.8" strokeLinecap="round" transform={`rotate(${angles.second} 50 50)`} className="stroke-accent-text" />
      )}
      <circle cx="50" cy="50" r="2.2" className={showSeconds ? "fill-accent-text" : "fill-fg"} />
    </svg>
  );
}

const FLIP_SIZES = {
  md: { card: "h-[60px] min-w-[54px] px-1.5 text-[36px]", small: "h-[34px] min-w-[32px] px-1 text-[18px]" },
  lg: { card: "h-[84px] min-w-[76px] px-2 text-[54px]", small: "h-[44px] min-w-[42px] px-1 text-[24px]" },
};

function FlipCard({ value, className }: { value: string; className: string }) {
  return (
    <span className={cn("relative inline-flex items-center justify-center rounded-[10px] border border-line bg-black/30 leading-none font-medium text-fg", className)}>
      {value}
      <span aria-hidden className="absolute inset-x-0 top-1/2 h-px -translate-y-1/2 bg-canvas/70" />
    </span>
  );
}

/** Split-flap look with static cards: the digits simply change, no flip runs. */
export function FlipFace({ clock, showSeconds, size }: { clock: ClockParts; showSeconds: boolean; size: keyof typeof FLIP_SIZES }) {
  const { card, small } = FLIP_SIZES[size];
  return (
    <div role="img" aria-label={`Es ist ${clock.time} Uhr`} className="flex items-end gap-1.5 tabular-nums">
      <FlipCard value={clock.hour} className={card} />
      <FlipCard value={clock.minute} className={card} />
      {(showSeconds || clock.period) && (
        <div className="flex flex-col items-start gap-1">
          {clock.period && <span className="pl-0.5 text-[11px] font-medium text-fg-muted">{clock.period}</span>}
          {showSeconds && <FlipCard value={clock.seconds} className={small} />}
        </div>
      )}
    </div>
  );
}

/**
 * Liquid glass numerals, as on a phone's lock screen: clear glyphs with a bright upper edge and a
 * breath of the accent color low down (`.clock-glass` in index.css).
 */
export function GlassFace({ clock, showSeconds, className, font }: { clock: ClockParts; showSeconds: boolean; className?: string; font?: CSSProperties }) {
  return (
    <p className="flex items-baseline whitespace-nowrap tabular-nums" aria-label={`Es ist ${clock.time} Uhr`}>
      <span className={cn("clock-glass leading-none font-semibold tracking-tight", className)} style={font}>
        {clock.time}
      </span>
      {showSeconds && <span className="ml-1.5 text-xl font-light text-fg-subtle">{clock.seconds}</span>}
      {clock.period && <span className="ml-1.5 text-sm font-medium text-fg-subtle">{clock.period}</span>}
    </p>
  );
}

/** Hours over minutes, tall and tight; minutes in the accent color. */
export function StackedFace({ clock, className, font }: { clock: ClockParts; className?: string; font?: CSSProperties }) {
  return (
    <p className={cn("flex flex-col items-end leading-[0.84] font-bold tracking-tighter tabular-nums", className)} style={font} aria-label={`Es ist ${clock.time} Uhr`}>
      <span className="text-fg">{clock.hour}</span>
      <span className="text-accent-text">{clock.minute}</span>
    </p>
  );
}

/** Each sign as seven rows of dots, five wide (the colon one wide). */
const DOT_SIGNS: Record<string, readonly string[]> = {
  0: [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
  1: ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
  2: [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
  3: [".###.", "#...#", "....#", "..##.", "....#", "#...#", ".###."],
  4: ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
  5: ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
  6: ["..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###."],
  7: ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
  8: [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
  9: [".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##.."],
  ":": [".", ".", "#", ".", "#", ".", "."],
};

/**
 * Numbers out of dots, like a display board: the lit dots in the text color, the others
 * faintly there. `pitch` is the distance between two dots in pixels.
 */
export function DotsFace({ clock, pitch = 9, className }: { clock: ClockParts; pitch?: number; className?: string }) {
  const radius = pitch * 0.34;
  const dots: ReactNode[] = [];
  let column = 0;
  for (const sign of clock.time) {
    const rows = DOT_SIGNS[sign];
    if (!rows) continue;
    rows.forEach((row, y) => {
      [...row].forEach((cell, x) => {
        dots.push(<circle key={`${column + x}-${y}`} cx={(column + x) * pitch + radius + 1} cy={y * pitch + radius + 1} r={radius} className={cell === "#" ? "fill-fg" : "fill-fg/[0.09]"} />);
      });
    });
    column += (rows[0]?.length ?? 0) + 1;
  }
  const width = Math.max(0, column - 1) * pitch + 2;
  return (
    <p className={cn("flex items-end gap-2", className)} aria-label={`Es ist ${clock.time} Uhr`}>
      <svg width={width} height={7 * pitch} viewBox={`0 0 ${width} ${7 * pitch}`} aria-hidden>
        {dots}
      </svg>
      {clock.period && <span className="text-sm font-medium text-fg-subtle">{clock.period}</span>}
    </p>
  );
}

/** The time in words, as one would say it. */
export function WordsFace({ wall, className }: { wall: WallClock; className?: string }) {
  return <p className={cn("leading-tight font-light tracking-tight text-fg", className)}>{wordClockText(wall.hours, wall.minutes, wordClockLanguage())}</p>;
}
