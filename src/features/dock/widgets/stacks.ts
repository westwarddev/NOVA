import type { DockWidget } from "../types";

/** A widget's stack (config `_stack`), or null. */
export const stackOf = (widget: DockWidget): string | null => (typeof widget.config._stack === "string" && widget.config._stack ? widget.config._stack : null);

const sameSlot = (a: DockWidget, b: DockWidget) => a.zone === b.zone && (a.zone !== "apps" || a.index === b.index);

const withStack = (widget: DockWidget, stack: string | null): DockWidget => {
  const config = { ...widget.config };
  if (stack) config._stack = stack;
  else delete config._stack;
  return { ...widget, config };
};

/** Widgets one after the other in the list form a stack when they share `_stack`: drawn as one. */
export function groupStacks(list: readonly DockWidget[]): DockWidget[][] {
  const groups: DockWidget[][] = [];
  for (const widget of list) {
    const last = groups.at(-1);
    const stack = stackOf(widget);
    if (last && stack && stackOf(last[0]!) === stack) last.push(widget);
    else groups.push([widget]);
  }
  return groups;
}

/** The neighbour a widget would be stacked with: the next one in its place, else the one before. */
export function stackNeighbour(widgets: readonly DockWidget[], id: string): DockWidget | null {
  const widget = widgets.find((w) => w.id === id);
  if (!widget) return null;
  const slot = widgets.filter((w) => sameSlot(w, widget));
  const stack = stackOf(widget);
  const group = slot.filter((w) => w.id === id || (stack !== null && stackOf(w) === stack));
  const first = slot.indexOf(group[0]!);
  const last = slot.indexOf(group.at(-1)!);
  return slot.slice(last + 1).find((w) => !group.includes(w)) ?? slot.slice(0, first).reverse().find((w) => !group.includes(w)) ?? null;
}

/** `id` and its neighbour (with their stacks) become one stack, side by side in the list. */
export function stackWithNeighbour(widgets: readonly DockWidget[], id: string): DockWidget[] {
  const widget = widgets.find((w) => w.id === id);
  const neighbour = stackNeighbour(widgets, id);
  if (!widget || !neighbour) return [...widgets];
  const stack = stackOf(widget) ?? stackOf(neighbour) ?? `st-${widget.id}`;
  const joins = (w: DockWidget) => w.id === widget.id || w.id === neighbour.id || (stackOf(widget) !== null && stackOf(w) === stackOf(widget)) || (stackOf(neighbour) !== null && stackOf(w) === stackOf(neighbour));
  const members = widgets.filter(joins).map((w) => withStack(w, stack));
  const at = widgets.findIndex(joins);
  const rest = widgets.filter((w) => !joins(w));
  const before = widgets.slice(0, at).filter((w) => !joins(w)).length;
  return [...rest.slice(0, before), ...members, ...rest.slice(before)];
}

/**
 * Stacks as they must be after any change (a drop, a removal, the studio): each stack's members
 * side by side where its first one is, and a member left alone no stack anymore.
 */
export function normalizeStacks(widgets: readonly DockWidget[]): DockWidget[] {
  const members = new Map<string, DockWidget[]>();
  for (const w of widgets) {
    const stack = stackOf(w);
    if (stack) members.set(stack, [...(members.get(stack) ?? []), w]);
  }
  if (members.size === 0) return [...widgets];
  const out: DockWidget[] = [];
  const placed = new Set<string>();
  for (const w of widgets) {
    const stack = stackOf(w);
    if (!stack) {
      out.push(w);
      continue;
    }
    if (placed.has(stack)) continue;
    placed.add(stack);
    const group = members.get(stack)!;
    // Only members in the same place belong together (a widget dragged elsewhere left it).
    const together = group.filter((m) => m.zone === w.zone && (w.zone !== "apps" || m.index === w.index));
    const apart = group.filter((m) => !together.includes(m));
    if (together.length === 1) out.push(withStack(w, null));
    else out.push(...together);
    for (const m of apart) out.push(withStack(m, null));
  }
  return out;
}

/** `id` leaves its stack (and stands right after it); a stack of one is no stack anymore. */
export function unstack(widgets: readonly DockWidget[], id: string): DockWidget[] {
  const widget = widgets.find((w) => w.id === id);
  const stack = widget ? stackOf(widget) : null;
  if (!widget || !stack) return [...widgets];
  const others = widgets.filter((w) => w.id !== id && stackOf(w) === stack);
  // Alone already (its stack lost the others): it just isn't a stack anymore, where it is.
  if (others.length === 0) return widgets.map((w) => (w.id === id ? withStack(w, null) : w));
  let next = widgets.filter((w) => w.id !== id);
  const lastAt = others.length ? next.indexOf(others.at(-1)!) : next.length - 1;
  next = [...next.slice(0, lastAt + 1), withStack(widget, null), ...next.slice(lastAt + 1)];
  if (others.length === 1) next = next.map((w) => (w.id === others[0]!.id ? withStack(w, null) : w));
  return next;
}
