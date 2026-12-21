import { boxOf, configOf, desktopKind, growsOf, makeDesktopWidget, zoomOf } from "./catalog";
import { anchorOf, findSpace, inside, type Rect, rebase, resized, roomFor, settle } from "./layout";
import type { Area, DesktopLayout, DesktopSize, DesktopStyle, DesktopWidget } from "./types";

// What can be done to a layout, each as a new layout (or null: there is no room for it). Used
// on the desktop itself and on the studio's stage alike.

/** Cards' own heights, as measured where they are drawn (by widget). */
export type Heights = Readonly<Record<string, number>>;

/** Where a widget really is: a card is as tall as what it shows, within the room it has. */
export function liveRect(widget: DesktopWidget, others: readonly Rect[], area: Area, heights: Heights): Rect {
  const measured = heights[widget.id];
  if (!growsOf(widget.kind) || measured === undefined) return { x: widget.x, y: widget.y, w: widget.w, h: widget.h };
  const { grow, height } = roomFor(widget, others, area);
  const h = Math.min(Math.round(measured * zoomOf(widget.kind, widget.size)), Math.max(60, Math.floor(height)));
  const y = grow === "start" ? widget.y : grow === "end" ? widget.y + widget.h - h : widget.y + Math.round((widget.h - h) / 2);
  return { x: widget.x, y, w: widget.w, h };
}

/** Every widget's real place, in the order of the list. */
export function liveRects(widgets: readonly DesktopWidget[], area: Area, heights: Heights): Rect[] {
  return widgets.map((widget) => liveRect(widget, widgets.filter((other) => other !== widget), area, heights));
}

/** The layout on this room with every widget as it really is, to be changed further. */
export function current(layout: DesktopLayout, room: Area, heights: Heights): DesktopLayout {
  const base = rebase(layout, room);
  const rects = liveRects(base.widgets, base.area, heights);
  return { ...base, widgets: base.widgets.map((widget, i) => ({ ...widget, ...rects[i]! })) };
}

const othersOf = (layout: DesktopLayout, id: string) => layout.widgets.filter((widget) => widget.id !== id);
const replace = (layout: DesktopLayout, id: string, change: Partial<DesktopWidget>): DesktopLayout => ({ ...layout, widgets: layout.widgets.map((widget) => (widget.id === id ? { ...widget, ...change } : widget)) });

export function moveWidget(layout: DesktopLayout, id: string, x: number, y: number): DesktopLayout | null {
  const widget = layout.widgets.find((w) => w.id === id);
  if (!widget) return null;
  const place = settle({ x, y, w: widget.w, h: widget.h }, othersOf(layout, id), layout.area);
  return place && replace(layout, id, { x: place.x, y: place.y });
}

/** A step with the arrow keys: it stops at a neighbour instead of jumping over it. */
export function nudgeWidget(layout: DesktopLayout, id: string, dx: number, dy: number): DesktopLayout | null {
  const widget = layout.widgets.find((w) => w.id === id);
  if (!widget) return null;
  const at = inside({ x: widget.x + dx, y: widget.y + dy, w: widget.w, h: widget.h }, layout.area);
  if (at.x === widget.x && at.y === widget.y) return null;
  const blocked = othersOf(layout, id).some((o) => at.x < o.x + o.w && o.x < at.x + at.w && at.y < o.y + o.h && o.y < at.y + at.h);
  return blocked ? null : replace(layout, id, { x: at.x, y: at.y });
}

function refit(layout: DesktopLayout, widget: DesktopWidget, change: Partial<Pick<DesktopWidget, "size" | "config">>, heights: Heights): DesktopLayout | null {
  const next = { ...widget, ...change };
  const box = boxOf(next, heights[widget.id]);
  if (box.w === widget.w && box.h === widget.h) return replace(layout, widget.id, change);
  const place = resized(widget, box, othersOf(layout, widget.id), layout.area);
  return place && replace(layout, widget.id, { ...change, ...place });
}

export function sizeWidget(layout: DesktopLayout, id: string, size: DesktopSize, heights: Heights): DesktopLayout | null {
  const widget = layout.widgets.find((w) => w.id === id);
  return widget ? refit(layout, widget, { size }, heights) : null;
}

/** Its settings: some change how much room it needs. */
export function configWidget(layout: DesktopLayout, id: string, patch: Record<string, unknown>, heights: Heights): DesktopLayout | null {
  const widget = layout.widgets.find((w) => w.id === id);
  if (!widget) return null;
  const config = { ...widget.config, ...patch };
  for (const [key, value] of Object.entries(patch)) if (value === undefined || value === null) delete config[key];
  return refit(layout, widget, { config }, heights);
}

export function styleWidget(layout: DesktopLayout, id: string, style: DesktopStyle): DesktopLayout {
  return replace(layout, id, { style });
}

export function removeWidget(layout: DesktopLayout, id: string): DesktopLayout {
  return { ...layout, widgets: othersOf(layout, id) };
}

/** A new widget in the first free place, smaller than usual if only that fits. */
export function addWidget(layout: DesktopLayout, kind: string, change: Partial<Pick<DesktopWidget, "style" | "size" | "config">> = {}): { layout: DesktopLayout; id: string } | null {
  const known = desktopKind(kind);
  if (!known || layout.widgets.some((w) => w.kind === kind && known.card)) return null;
  const wanted = change.size ?? known.defaultSize;
  for (const size of [wanted, ...known.sizes.slice(0, known.sizes.indexOf(wanted)).reverse()]) {
    const config = change.config ?? {};
    const place = findSpace(boxOf({ kind, size, config }), layout.widgets, layout.area);
    if (!place) continue;
    const widget = makeDesktopWidget(kind, place, { ...change, size, config });
    return { layout: { ...layout, widgets: [...layout.widgets, widget] }, id: widget.id };
  }
  return null;
}

/** The size whose width comes nearest to where the corner was dragged. */
export function sizeNear(widget: DesktopWidget, width: number): DesktopSize {
  const sizes = desktopKind(widget.kind)?.sizes ?? ["m"];
  const off = (size: DesktopSize) => Math.abs(boxOf({ ...widget, size }).w - width);
  return sizes.reduce((best, size) => (off(size) < off(best) ? size : best), sizes[0]!);
}

/** Where a widget stands, in words (for its line in the list and for screen readers). */
export function placeText(widget: Rect, area: Area): string {
  const row = { start: "oben", center: "mittig", end: "unten" }[anchorOf(widget.y, widget.h, area.h)];
  const column = { start: "links", center: "in der Mitte", end: "rechts" }[anchorOf(widget.x, widget.w, area.w)];
  if (row === "mittig") return column === "in der Mitte" ? "In der Mitte" : `Mitte ${column}`;
  return `${row[0]!.toUpperCase()}${row.slice(1)} ${column}`;
}

export { configOf };
