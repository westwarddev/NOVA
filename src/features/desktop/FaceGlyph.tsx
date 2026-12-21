import type { ReactNode } from "react";
import type { Face } from "./wall/clock";

/** A clock face in a few strokes, to choose by. */
export function FaceGlyph({ face }: { face: Face | string }) {
  return (
    <svg viewBox="0 0 44 30" width="44" height="30" aria-hidden className="nd-glyph">
      {GLYPHS[face as Face] ?? null}
    </svg>
  );
}

const line = { fill: "none", stroke: "currentColor", strokeLinecap: "round" as const, strokeLinejoin: "round" as const };
const dots = (points: readonly [number, number][], r = 1.25) => points.map(([x, y]) => <circle key={`${x},${y}`} cx={x} cy={y} r={r} fill="currentColor" />);

const GLYPHS: Record<Face, ReactNode> = {
  fein: (
    <g {...line} strokeWidth="1.4">
      <path d="M9 9.5 12 8v14M17.5 8h5.5l-3.6 14M30 8h-4.5l-.6 6c4-1.6 6.6.4 6.6 3.6 0 3.4-4 5.600-7.200 3.200M37 8v14" />
    </g>
  ),
  punkte: <g>{dots([[6, 8], [10, 8], [14, 8], [14, 12], [14, 16], [10, 16], [6, 20], [6, 24], [10, 24], [14, 24], [22, 12], [22, 20], [30, 8], [34, 8], [38, 8], [30, 12], [30, 16], [34, 16], [38, 16], [38, 20], [38, 24], [34, 24], [30, 24]])}</g>,
  zeile: (
    <g>
      <rect x="3" y="12" width="12" height="6" rx="1.5" fill="currentColor" />
      <rect x="19" y="13.500" width="11" height="3" rx="1.500" fill="currentColor" opacity=".55" />
      <rect x="34" y="13.500" width="7" height="3" rx="1.500" fill="currentColor" opacity=".55" />
    </g>
  ),
  hochkant: (
    <g {...line} strokeWidth="1.500">
      <path d="M16 4 18 3v10M24 3h5v4.500h-5V13h5" />
      <path d="M15 18h5l-3 9M29 17.500c-5 .5-5.500 9.500-2 9.500 3.500 0 3-5 0-5-1.800 0-3 1.200-3 2.500" opacity=".6" />
    </g>
  ),
  worte: (
    <g fill="currentColor">
      <rect x="5" y="5" width="10" height="3" rx="1.500" />
      <rect x="18" y="5" width="7" height="3" rx="1.500" opacity=".25" />
      <rect x="28" y="5" width="11" height="3" rx="1.500" opacity=".25" />
      <rect x="5" y="13.500" width="7" height="3" rx="1.500" opacity=".25" />
      <rect x="15" y="13.500" width="14" height="3" rx="1.500" />
      <rect x="32" y="13.500" width="7" height="3" rx="1.500" opacity=".25" />
      <rect x="5" y="22" width="13" height="3" rx="1.500" opacity=".25" />
      <rect x="21" y="22" width="8" height="3" rx="1.500" />
      <rect x="32" y="22" width="7" height="3" rx="1.500" opacity=".25" />
    </g>
  ),
  klappen: (
    <g>
      <rect x="4" y="5" width="16" height="20" rx="3.500" fill="currentColor" opacity=".28" />
      <rect x="24" y="5" width="16" height="20" rx="3.500" fill="currentColor" opacity=".28" />
      <path d="M4 15h16M24 15h16" stroke="currentColor" strokeWidth="1.500" opacity=".7" />
    </g>
  ),
  zeiger: (
    <g {...line} strokeWidth="1.500">
      <circle cx="22" cy="15" r="11.500" />
      <path d="M22 15V7.500M22 15l5 3" />
    </g>
  ),
  ring: (
    <g {...line} strokeWidth="2">
      <path d="M14 23.500a11.500 11.500 0 1 1 16 0" opacity=".35" />
      <path d="M14 23.500A11.500 11.500 0 0 1 22 3.500" />
      <circle cx="22" cy="3.500" r="1.800" fill="currentColor" stroke="none" />
    </g>
  ),
};
