import type { Area, DesktopLayout, DesktopWidget } from "./types";

// Where the widgets go on a display, as plain math (nothing is drawn or measured here).
//
// A layout remembers the room it was made in (`area`). On a room of another size each widget
// keeps its distance to the edge it stands by, or else to the third it is in: left, middle or
// right, and top, middle or bottom. Widgets close together, one below the other or side by
// side, go as one, so a column stays a column. On a smaller room everything shrinks together
// first. So no widget can leave the screen, and two that didn't overlap never will.

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Room kept to the edges of the screen and between widgets. */
export const MARGIN = 24;
export const GAP = 16;
/** Dropped anywhere else, a widget lands on this grid. */
export const GRID = 8;
/** How close an edge pulls a dragged widget to it. */
const PULL = 9;

export type Anchor = "start" | "center" | "end";

/** The third of the room its middle is in. */
export function anchorOf(at: number, size: number, room: number): Anchor {
  const center = at + size / 2;
  return center < room / 3 ? "start" : center > (room * 2) / 3 ? "end" : "center";
}

type Axis = "x" | "y";
const ALONG = { x: { at: "x", size: "w" }, y: { at: "y", size: "h" } } as const;
/** Widgets this close to each other along an axis belong together. */
const TOGETHER = 48;

/** Where everything that stands together with a widget along an axis begins and ends. */
function standing(rect: Rect, others: readonly Rect[], axis: Axis): { from: number; to: number } {
  const { at, size } = ALONG[axis];
  const { at: side, size: width } = ALONG[axis === "x" ? "y" : "x"];
  const group = new Set<Rect>([rect]);
  // A set takes in what is added while it is gone through.
  for (const one of group)
    for (const other of others) {
      const gap = Math.max(one[at] - other[at] - other[size], other[at] - one[at] - one[size]);
      if (gap >= 0 && gap <= TOGETHER && one[side] < other[side] + other[width] && other[side] < one[side] + one[width]) group.add(other);
    }
  const all = [...group];
  return { from: Math.min(...all.map((r) => r[at])), to: Math.max(...all.map((r) => r[at] + r[size])) };
}

/** What a widget keeps to along an axis: the edge it (or its column, its row) stands by, else the third it is in. */
export function holdOf(rect: Rect, others: readonly Rect[], area: Area, axis: Axis): Anchor {
  const room = area[ALONG[axis].size];
  const { from, to } = standing(rect, others, axis);
  const [before, after] = [from, room - to];
  if (Math.min(before, after) <= MARGIN * 2 && Math.abs(before - after) > MARGIN) return before < after ? "start" : "end";
  return anchorOf(from, to - from, room);
}

function moved(at: number, size: number, from: number, to: number, anchor: Anchor): number {
  const shift = anchor === "start" ? 0 : anchor === "end" ? to - from : (to - from) / 2;
  return Math.max(0, Math.min(at + shift, to - size));
}

export interface Resolved {
  /** Everything is drawn this much smaller. */
  zoom: number;
  /** The room in the widgets' own pixels (the display's room divided by `zoom`). */
  area: Area;
  widgets: DesktopWidget[];
}

/** The layout on a room of any size. */
export function resolve(layout: DesktopLayout, room: Area): Resolved {
  const { area } = layout;
  const zoom = Math.min(1, room.w / area.w, room.h / area.h);
  const inside: Area = { w: room.w / zoom, h: room.h / zoom };
  const put = (hold: (widget: DesktopWidget, axis: Axis) => Anchor) =>
    layout.widgets.map((widget) => ({ ...widget, x: Math.round(moved(widget.x, widget.w, area.w, inside.w, hold(widget, "x"))), y: Math.round(moved(widget.y, widget.h, area.h, inside.h, hold(widget, "y"))) }));
  const widgets = put((widget, axis) => holdOf(widget, layout.widgets, area, axis));
  // Groups that reach into each other could meet: then each widget goes by its own third, which never does.
  const met = widgets.some((a, i) => widgets.some((b, j) => i < j && overlaps(a, b) && !overlaps(layout.widgets[i]!, layout.widgets[j]!)));
  return { zoom, area: inside, widgets: met ? put((widget, axis) => anchorOf(widget[ALONG[axis].at], widget[ALONG[axis].size], area[ALONG[axis].size])) : widgets };
}

/** The layout as it stands on this room now, to be changed further. */
export function rebase(layout: DesktopLayout, room: Area): DesktopLayout {
  const { area, widgets } = resolve(layout, room);
  return { area: { w: Math.round(area.w), h: Math.round(area.h) }, widgets };
}

export function overlaps(a: Rect, b: Rect, gap = 0): boolean {
  return a.x < b.x + b.w + gap && b.x < a.x + a.w + gap && a.y < b.y + b.h + gap && b.y < a.y + a.h + gap;
}

const free = (rect: Rect, others: readonly Rect[], gap = 0) => others.every((other) => !overlaps(rect, other, gap));
const clamp = (value: number, most: number) => Math.max(0, Math.min(value, Math.max(0, most)));

export function inside<T extends Rect>(rect: T, area: Area): T {
  return { ...rect, x: clamp(rect.x, area.w - rect.w), y: clamp(rect.y, area.h - rect.h) };
}

/**
 * How tall a widget may grow from where it is (a card that gets longer): down to the next one
 * or the edge; at the bottom it grows up, in the middle to both sides.
 */
export function roomFor(widget: Rect, others: readonly Rect[], area: Area): { grow: Anchor; height: number } {
  const grow = holdOf(widget, others, area, "y");
  const beside = others.filter((o) => o !== widget && o.x < widget.x + widget.w && widget.x < o.x + o.w);
  const bottom = widget.y + widget.h;
  const below = Math.min(area.h, ...beside.filter((o) => o.y >= bottom).map((o) => o.y - GAP / 2)) - bottom;
  const above = widget.y - Math.max(0, ...beside.filter((o) => o.y + o.h <= widget.y).map((o) => o.y + o.h + GAP / 2));
  const more = grow === "start" ? below : grow === "end" ? above : 2 * Math.min(above, below);
  return { grow, height: Math.max(widget.h, widget.h + more) };
}

export interface Guide {
  axis: "x" | "y";
  at: number;
  from: number;
  to: number;
}

interface Pull {
  at: number;
  line: number;
  other: Rect | null;
}

function nearest(value: number, pulls: readonly Pull[]): Pull | null {
  let best: Pull | null = null;
  for (const pull of pulls) {
    const distance = Math.abs(pull.at - value);
    if (distance <= PULL && (!best || distance < Math.abs(best.at - value))) best = pull;
  }
  return best;
}

/** Every place along one axis that pulls a widget of this size: the edges, the middle, and the others' edges. */
function pullsAlong(size: number, room: number, others: readonly Rect[], axis: "x" | "y"): Pull[] {
  const pulls: Pull[] = [
    { at: MARGIN, line: MARGIN, other: null },
    { at: (room - size) / 2, line: room / 2, other: null },
    { at: room - MARGIN - size, line: room - MARGIN, other: null },
  ];
  for (const other of others) {
    const start = axis === "x" ? other.x : other.y;
    const length = axis === "x" ? other.w : other.h;
    const end = start + length;
    pulls.push(
      { at: start, line: start, other },
      { at: end - size, line: end, other },
      { at: start + length / 2 - size / 2, line: start + length / 2, other },
      { at: end + GAP, line: end + GAP, other },
      { at: start - GAP - size, line: start - GAP, other },
    );
  }
  return pulls;
}

/**
 * A widget being dragged: pulled to the edges, the middle and the other widgets (with lines
 * that show what it lines up with), else onto the grid. `loose` (Alt held): exactly where it is.
 */
export function snap(rect: Rect, others: readonly Rect[], area: Area, loose = false): { x: number; y: number; guides: Guide[] } {
  const kept = inside(rect, area);
  if (loose) return { x: Math.round(kept.x), y: Math.round(kept.y), guides: [] };
  const guides: Guide[] = [];
  const px = nearest(kept.x, pullsAlong(rect.w, area.w, others, "x"));
  const py = nearest(kept.y, pullsAlong(rect.h, area.h, others, "y"));
  const x = clamp(px ? px.at : Math.round(kept.x / GRID) * GRID, area.w - rect.w);
  const y = clamp(py ? py.at : Math.round(kept.y / GRID) * GRID, area.h - rect.h);
  if (px) guides.push({ axis: "x", at: px.line, from: px.other ? Math.min(y, px.other.y) : 0, to: px.other ? Math.max(y + rect.h, px.other.y + px.other.h) : area.h });
  if (py) guides.push({ axis: "y", at: py.line, from: py.other ? Math.min(x, py.other.x) : 0, to: py.other ? Math.max(x + rect.w, py.other.x + py.other.w) : area.w });
  return { x: Math.round(x), y: Math.round(y), guides };
}

/** The places worth trying for a widget of this size: along the margins and right beside the others. */
function spots(size: Area, others: readonly Rect[], area: Area): Rect[] {
  const xs = new Set([MARGIN, area.w - MARGIN - size.w, (area.w - size.w) / 2, 0, area.w - size.w]);
  const ys = new Set([MARGIN, area.h - MARGIN - size.h, (area.h - size.h) / 2, 0, area.h - size.h]);
  for (const o of others) {
    for (const x of [o.x, o.x + o.w - size.w, o.x + o.w + GAP, o.x - GAP - size.w]) xs.add(x);
    for (const y of [o.y, o.y + o.h - size.h, o.y + o.h + GAP, o.y - GAP - size.h]) ys.add(y);
  }
  const fits: Rect[] = [];
  for (const x of xs) {
    if (x < 0 || x + size.w > area.w) continue;
    for (const y of ys) {
      if (y < 0 || y + size.h > area.h) continue;
      const rect = { x: Math.round(x), y: Math.round(y), w: size.w, h: size.h };
      if (free(rect, others, GAP / 2)) fits.push(rect);
    }
  }
  return fits;
}

/** Where a widget dropped on others goes instead: the nearest free place, or null when there is none. */
export function settle(rect: Rect, others: readonly Rect[], area: Area): Rect | null {
  const kept = inside(rect, area);
  if (kept.w > area.w || kept.h > area.h) return null;
  if (free(kept, others)) return kept;
  let best: Rect | null = null;
  let distance = Number.POSITIVE_INFINITY;
  for (const spot of [...spots(kept, others, area), ...sideways(kept, others, area)]) {
    const d = Math.hypot(spot.x - kept.x, spot.y - kept.y);
    if (d < distance) {
      best = spot;
      distance = d;
    }
  }
  return best;
}

/** Straight beside each widget in the way, at the height (or width) it was dropped at. */
function sideways(rect: Rect, others: readonly Rect[], area: Area): Rect[] {
  return others
    .flatMap((o) => [
      { ...rect, x: o.x + o.w + GAP },
      { ...rect, x: o.x - GAP - rect.w },
      { ...rect, y: o.y + o.h + GAP },
      { ...rect, y: o.y - GAP - rect.h },
    ])
    .filter((r) => r.x >= 0 && r.y >= 0 && r.x + r.w <= area.w && r.y + r.h <= area.h && free(r, others, GAP / 2));
}

/** Where a new widget goes: on the right, from the top; null when the screen is full. */
export function findSpace(size: Area, others: readonly Rect[], area: Area): Rect | null {
  const within = (r: Rect) => r.x >= MARGIN - 1 && r.y >= MARGIN - 1 && r.x + r.w <= area.w - MARGIN + 1 && r.y + r.h <= area.h - MARGIN + 1;
  const all = spots(size, others, area);
  const good = all.filter(within);
  const pool = good.length ? good : all;
  const rank = (r: Rect) => Math.round((area.w - r.x - r.w) / 8) * 10_000 + r.y;
  return pool.reduce<Rect | null>((best, r) => (!best || rank(r) < rank(best) ? r : best), null);
}

/** The same widget in another size: it keeps the corner it stands by, and moves over if it would overlap. */
export function resized(widget: Rect, size: Area, others: readonly Rect[], area: Area): Rect | null {
  const along = (at: number, was: number, is: number, axis: Axis) => {
    const anchor = holdOf(widget, others, area, axis);
    return anchor === "start" ? at : anchor === "end" ? at + was - is : at + (was - is) / 2;
  };
  return settle({ x: Math.round(along(widget.x, widget.w, size.w, "x")), y: Math.round(along(widget.y, widget.h, size.h, "y")), w: size.w, h: size.h }, others, area);
}
