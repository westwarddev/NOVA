import { boxOf, makeDesktopWidget } from "./catalog";
import { GAP, MARGIN } from "./layout";
import type { DesktopLayout, DesktopSize, DesktopStyle, DesktopWidget } from "./types";

// Ready-made desktops. They are laid out once, for an ordinary screen (1920 × 1080 at 125 %);
// `resolve` puts them onto any other. None reaches the middle of the top edge: that is the
// Island's.

const AREA = { w: 1536, h: 816 } as const;

export interface Arrangement {
  id: string;
  name: string;
  mood: string;
  build: () => DesktopLayout;
}

type Column = "left" | "center" | "right";
interface Piece {
  kind: string;
  size?: DesktopSize;
  style?: DesktopStyle;
  config?: Record<string, unknown>;
  /** For cards: how tall they usually are (they are measured once drawn). */
  height?: number;
}

/** Pieces one below the other along an edge (or in the middle), from the top, the bottom or around the middle. */
function stack(column: Column, from: "top" | "bottom" | "middle", pieces: readonly Piece[], gap = GAP): DesktopWidget[] {
  const boxes = pieces.map((piece) => boxOf({ kind: piece.kind, size: piece.size ?? "m", config: piece.config ?? {} }, piece.height));
  const total = boxes.reduce((sum, box) => sum + box.h, 0) + gap * (pieces.length - 1);
  let y = from === "top" ? MARGIN : from === "bottom" ? AREA.h - MARGIN - total : Math.round((AREA.h - total) / 2);
  return pieces.map((piece, i) => {
    const box = boxes[i]!;
    const x = column === "left" ? MARGIN : column === "right" ? AREA.w - MARGIN - box.w : Math.round((AREA.w - box.w) / 2);
    const widget = makeDesktopWidget(piece.kind, { x, y, ...box }, piece);
    y += box.h + gap;
    return widget;
  });
}

const clock = (face: string, more: Record<string, unknown> = {}) => ({ face, date: true, weather: false, seconds: false, ruler: false, ...more });

export const ARRANGEMENTS: readonly Arrangement[] = [
  {
    id: "center",
    name: "Uhr groß in der Mitte",
    mood: "Nur die Zeit, fein und riesig",
    build: () => ({ area: AREA, widgets: stack("center", "middle", [{ kind: "wall-clock", size: "xl", style: "bare", config: clock("fein") }, { kind: "wall-greeting", size: "m", style: "bare", config: { second: true, date: false } }], 8) }),
  },
  {
    id: "day",
    name: "Rechts der Tag",
    mood: "Uhr, Tag und Monat am Rand",
    build: () => ({
      area: AREA,
      widgets: stack("right", "top", [
        { kind: "wall-clock", size: "s", style: "glass", config: clock("fein", { ruler: true }) },
        { kind: "wall-day", size: "s", style: "glass" },
        { kind: "wall-month", size: "s", style: "glass" },
      ]),
    }),
  },
  {
    id: "line",
    name: "Nur eine Zeile",
    mood: "Zeit, Datum, Wetter, sonst nichts",
    build: () => ({ area: AREA, widgets: stack("center", "bottom", [{ kind: "wall-clock", style: "bare", config: clock("zeile", { weather: true }) }]) }),
  },
  {
    id: "kiln",
    name: "Punktmatrix",
    mood: "Fast schwarz, Zahlen aus Punkten",
    build: () => ({
      area: AREA,
      widgets: [
        ...stack("left", "bottom", [{ kind: "wall-clock", size: "l", style: "kiln", config: clock("punkte", { ruler: true }) }]),
        ...stack("right", "bottom", [{ kind: "wall-day", size: "m", style: "kiln" }]),
      ],
    }),
  },
  {
    id: "desk",
    name: "Schreibtisch",
    mood: "Notizen und Aufgaben griffbereit",
    build: () => ({
      area: AREA,
      widgets: [
        ...stack("left", "top", [{ kind: "note", height: 272 }, { kind: "todo", height: 380 }]),
        ...stack("right", "top", [
          { kind: "wall-clock", size: "s", style: "glass", config: clock("fein") },
          { kind: "weather", height: 472 },
        ]),
      ],
    }),
  },
  {
    id: "music",
    name: "Feierabend",
    mood: "Tagesring und was gerade läuft",
    build: () => ({
      area: AREA,
      widgets: stack("left", "bottom", [
        { kind: "wall-clock", size: "m", style: "bare", config: clock("ring", { weather: true }) },
        { kind: "wall-playing", size: "m", style: "glass" },
      ]),
    }),
  },
];
