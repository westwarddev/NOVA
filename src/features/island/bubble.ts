// The shapes NOVA Live's bubble goes through: the island's pane, a drop, the flower. All of
// them have the same number of points, counted clockwise from the top, so CSS turns one
// path into the next (`d` in island.css, "live-bloom").

/** The bubble's box (logical px); the flower fills it to the rim. */
export const BUBBLE = 76;
/** On the edge the bubble hangs free of the bezel by this much. */
export const BUBBLE_GAP = 9;

const PETALS = 7;
const POINTS = PETALS * 8;
/** Room inside the box for the rim's stroke. */
const RIM = 1.5;
/** A petal doesn't stand upright on top: turned a little, it looks grown rather than drawn. */
const TILT = 0.2;

type Point = readonly [x: number, y: number];

const at = (points: readonly Point[], index: number): Point => points[((index % points.length) + points.length) % points.length] ?? [0, 0];
const n = (value: number) => Number(value.toFixed(2));

/** A closed, smooth line through the points (Catmull-Rom as cubic curves). */
function smooth(points: readonly Point[]): string {
  let path = "";
  points.forEach((point, i) => {
    const [before, next, after] = [at(points, i - 1), at(points, i + 1), at(points, i + 2)];
    if (i === 0) path = `M${n(point[0])} ${n(point[1])}`;
    path += `C${n(point[0] + (next[0] - before[0]) / 6)} ${n(point[1] + (next[1] - before[1]) / 6)} ${n(next[0] - (after[0] - point[0]) / 6)} ${n(next[1] - (after[1] - point[1]) / 6)} ${n(next[0])} ${n(next[1])}`;
  });
  return `${path}Z`;
}

/** Seven soft petals: circles around the middle, melted into one line. */
export function flower(): string {
  const radius = BUBBLE / 2 - RIM;
  const [reach, petal] = [0.58, 0.42];
  const sector = (2 * Math.PI) / PETALS;
  return smooth(
    Array.from({ length: POINTS }, (_, i) => {
      const angle = (i / POINTS) * 2 * Math.PI;
      const off = ((((angle - TILT + sector / 2) % sector) + sector) % sector) - sector / 2;
      const r = radius * (reach * Math.cos(off) + Math.sqrt(petal ** 2 - (reach * Math.sin(off)) ** 2));
      return [BUBBLE / 2 + r * Math.sin(angle), BUBBLE / 2 - r * Math.cos(angle)] as const;
    }),
  );
}

/** A drop letting go of what it hangs from: narrow where it still holds on at `top`, round below. */
export function drop(top: number): string {
  const [middle, radius] = [BUBBLE * 0.46, BUBBLE * 0.33];
  return smooth(
    Array.from({ length: POINTS }, (_, i) => {
      const angle = (i / POINTS) * 2 * Math.PI;
      const up = Math.max(0, Math.cos(angle));
      return [BUBBLE / 2 + radius * Math.sin(angle) * (1 - 0.42 * up), middle - (up > 0 ? up * (middle - top) : Math.cos(angle) * radius)] as const;
    }),
  );
}

/** The island as it was: `x`/`y` is its top left corner in the bubble's box, `top` the radius of its upper corners. */
export function pane(x: number, y: number, width: number, height: number, top: number, bottom: number): string {
  const limit = Math.min(width, height) / 2;
  const corner = (cx: number, cy: number, r: number, from: number): Point[] =>
    r <= 0 ? [[cx, cy]] : Array.from({ length: 13 }, (_, i) => [cx + r * Math.sin(from + (i / 12) * (Math.PI / 2)), cy - r * Math.cos(from + (i / 12) * (Math.PI / 2))] as const);
  const [t, b] = [Math.min(top, limit), Math.min(bottom, limit)];
  const outline: Point[] = [
    [x + width / 2, y],
    ...corner(x + width - t, y + t, t, 0),
    ...corner(x + width - b, y + height - b, b, Math.PI / 2),
    ...corner(x + b, y + height - b, b, Math.PI),
    ...corner(x + t, y + t, t, Math.PI * 1.5),
  ];
  const lengths = outline.map((point, i) => Math.hypot(at(outline, i + 1)[0] - point[0], at(outline, i + 1)[1] - point[1]));
  const whole = lengths.reduce((sum, length) => sum + length, 0);
  let [side, passed] = [0, 0];
  return smooth(
    Array.from({ length: POINTS }, (_, i) => {
      const goal = (i / POINTS) * whole;
      while (side < outline.length - 1 && passed + (lengths[side] ?? 0) < goal) passed += lengths[side++] ?? 0;
      const [from, to] = [at(outline, side), at(outline, side + 1)];
      const share = (goal - passed) / (lengths[side] || 1);
      return [from[0] + (to[0] - from[0]) * share, from[1] + (to[1] - from[1]) * share] as const;
    }),
  );
}
