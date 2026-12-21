import type { DuplicateGroup } from "./api";

/**
 * Which copies are ticked for the Recycle Bin. One of each group always stays: ticking the last
 * one that was left lets the first ticked one stay instead, so "keep the other one" is one click.
 */
export function tick(group: DuplicateGroup, ticked: ReadonlySet<string>, id: string): Set<string> {
  const next = new Set(ticked);
  if (next.delete(id)) return next;
  next.add(id);
  if (group.files.every((file) => next.has(file.id))) next.delete(group.files.find((file) => file.id !== id)!.id);
  return next;
}

/** What NOVA would take away, as the ticks the result opens with. */
export const suggestedTicks = (groups: readonly DuplicateGroup[]) => new Set(groups.flatMap((group) => group.files.filter((file) => file.suggested).map((file) => file.id)));

export interface Tile<T> {
  item: T;
  /** In percent of the whole map. */
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * Rectangles whose area is each item's share, as square as they get ("squarified treemap").
 * `items` come biggest first; `width` and `height` only give the shape of the map.
 */
export function treemap<T extends { bytes: number }>(items: readonly T[], width: number, height: number): Tile<T>[] {
  const total = items.reduce((sum, item) => sum + item.bytes, 0);
  if (total <= 0) return [];
  const scale = (width * height) / total;
  const tiles: Tile<T>[] = [];
  let [x, y, w, h] = [0, 0, width, height];
  let left = items.filter((item) => item.bytes > 0);
  while (left.length > 0) {
    const side = Math.min(w, h);
    // One more tile in this row for as long as that makes its worst tile squarer.
    let row = 1;
    const worst = (amount: number) => {
      const areas = left.slice(0, amount).map((item) => item.bytes * scale);
      const thick = areas.reduce((sum, area) => sum + area, 0) / side;
      return Math.max(...areas.map((area) => Math.max(area / thick / thick, (thick * thick) / area)));
    };
    while (row < left.length && worst(row + 1) <= worst(row)) row++;
    const picked = left.slice(0, row);
    const thick = (picked.reduce((sum, item) => sum + item.bytes, 0) * scale) / side;
    let along = 0;
    for (const item of picked) {
      const long = (item.bytes * scale) / thick;
      const rect = w >= h ? { x, y: y + along, width: thick, height: long } : { x: x + along, y, width: long, height: thick };
      tiles.push({ item, x: (rect.x / width) * 100, y: (rect.y / height) * 100, width: (rect.width / width) * 100, height: (rect.height / height) * 100 });
      along += long;
    }
    if (w >= h) [x, w] = [x + thick, w - thick];
    else [y, h] = [y + thick, h - thick];
    left = left.slice(row);
  }
  return tiles;
}
