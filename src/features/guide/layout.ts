/** Mirrors `ViewMark` / `GuideView` in src-tauri/src/control/overlay.rs (CSS pixels of the overlay window). */
export interface GuideMark {
  x: number;
  y: number;
  radius: number;
  label: string | null;
  step: string | null;
  /** number: something to say ("zwölf") in NOVA Live, at the corner of what it stands for. */
  kind: "guide" | "click" | "number";
}

export interface GuideView {
  marks: GuideMark[];
  banner: string | null;
  /** In a game: what NOVA does or asks right now. */
  status?: string | null;
  /** How wide the display is in the pixels of the marks. */
  width?: number | null;
}

export const EMPTY_VIEW: GuideView = { marks: [], banner: null, status: null };

export interface MarkLayout {
  /** Where the label bubble's corner sits, and which way it extends from there. */
  bubble: { x: number; y: number; side: "left" | "right"; vertical: "above" | "below" };
  /** A gentle curve from the bubble to the circle's edge. */
  arrow: { from: [number, number]; control: [number, number]; to: [number, number] };
}

const GAP = 70;
const BUBBLE_W = 240;
const BUBBLE_H = 64;

/**
 * Puts the label above and to the right of the circle, or wherever there is room
 * (near the right or top edge it flips), and draws the arrow from it to the circle.
 */
export function layoutMark(mark: GuideMark, width: number, height: number): MarkLayout {
  const side = mark.x + mark.radius + GAP + BUBBLE_W > width ? "left" : "right";
  const vertical = mark.y - mark.radius - GAP - BUBBLE_H < 0 ? "below" : "above";
  const dx = side === "right" ? 1 : -1;
  const dy = vertical === "above" ? -1 : 1;
  const bx = mark.x + dx * (mark.radius + GAP);
  const by = mark.y + dy * (mark.radius + GAP);
  // The arrow starts at the bubble's corner nearest the circle and ends on the ring.
  const from: [number, number] = [bx, by];
  const angle = Math.atan2(by - mark.y, bx - mark.x);
  const to: [number, number] = [mark.x + Math.cos(angle) * (mark.radius + 6), mark.y + Math.sin(angle) * (mark.radius + 6)];
  // Bend it a little, like a hand-drawn arrow.
  const mid: [number, number] = [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2];
  const bend = 0.35 * Math.hypot(from[0] - to[0], from[1] - to[1]);
  const control: [number, number] = [mid[0] + Math.sin(angle) * bend * dx * dy, mid[1] - Math.cos(angle) * bend * dx * dy];
  return {
    bubble: { x: Math.min(Math.max(bx, 8), width - 8), y: Math.min(Math.max(by, 8), height - 8), side, vertical },
    arrow: { from, control, to },
  };
}

/**
 * The marks in this page's own pixels. They come in pixels of the display's scale; Windows' setting
 * for larger text makes the page's larger still, and every mark would sit too far right and down.
 */
export function fitted(marks: GuideMark[], drawn: number | null | undefined, width: number): GuideMark[] {
  const by = drawn && drawn > 0 && width > 0 ? width / drawn : 1;
  if (Math.abs(by - 1) < 0.005) return marks;
  return marks.map((mark) => ({ ...mark, x: mark.x * by, y: mark.y * by, radius: mark.radius * by }));
}

/** A number's box: about as wide as "128", and as high as its text. */
const NUMBER_W = 36;
const NUMBER_H = 20;
/** So wide it is with the digits it has. */
const numberWidth = (mark: GuideMark) => Math.max(22, 12 + 8.5 * (mark.label?.length ?? 1));
/** Covered by more than this much, a number can't be read any more. */
const UNREADABLE = 0.55;

interface Spot {
  x: number;
  y: number;
}

/** The top left corner of a number's box: half over the corner it marks, and always on the screen. */
export function numberSpot(mark: GuideMark, width: number, height: number): Spot {
  const inside = (at: number, most: number) => Math.min(Math.max(at, 0), Math.max(0, most));
  return { x: inside(mark.x - 8, width - NUMBER_W), y: inside(mark.y - 8, height - NUMBER_H) };
}

/**
 * Where every number goes. A list entry and the picture in it begin at the same corner: the second
 * number would hide the first, so it moves beside it, or below. Close neighbours may overlap a
 * little: moved away, a number would stand on the wrong button.
 */
export function numberSpots(marks: GuideMark[], width: number, height: number): Spot[] {
  const placed: (Spot & { wide: number })[] = [];
  for (const mark of marks) {
    const wide = numberWidth(mark);
    const hidden = ({ x, y }: Spot) =>
      Math.max(0, ...placed.map((other) => Math.max(0, Math.min(x + wide, other.x + other.wide) - Math.max(x, other.x)) * Math.max(0, Math.min(y, other.y) + NUMBER_H - Math.max(y, other.y)))) / (wide * NUMBER_H);
    const at = (dx: number, dy: number) => numberSpot({ ...mark, x: mark.x + dx, y: mark.y + dy }, width, height);
    const corner = at(0, 0);
    const free = [corner, at(wide + 1, 0), at(0, NUMBER_H), at(2 * (wide + 1), 0), at(-wide - 1, 0)].find((spot) => hidden(spot) < UNREADABLE) ?? corner;
    placed.push({ ...free, wide });
  }
  return placed.map(({ x, y }) => ({ x, y }));
}
