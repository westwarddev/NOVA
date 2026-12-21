import type { DeskIcon, DeskScan, DeskScreen } from "./icons";

// Which piece of the desktop the preview shows.

export interface PlacedIcon extends DeskIcon {
  x: number;
  y: number;
}

/** A desktop to show: the real one, or a tidy one when Windows doesn't say where its icons are. */
export interface Desk {
  screen: DeskScreen;
  items: PlacedIcon[];
}

/** Room for the name under an icon and around it, at 100 % (two lines of 12 px). */
const NAME_HEIGHT = 40;
const SIDE = 22;
const TOP = 6;

const PLAIN: DeskScreen = { width: 1920, height: 1080, icon: 48, scale: 1 };

export function deskOf(scan: Pick<DeskScan, "screen" | "items">): Desk {
  const placed = scan.items.filter((item): item is PlacedIcon => item.x !== null && item.y !== null);
  if (scan.screen && placed.length > 0) return { screen: scan.screen, items: placed };
  // As Windows fills an empty desktop: from the upper left corner downwards.
  return { screen: PLAIN, items: scan.items.map((item, index) => ({ ...item, x: 30 + 100 * Math.floor(index / 9), y: 8 + 104 * (index % 9) })) };
}

export interface Cut {
  x: number;
  y: number;
}

/** Where an icon and its name lie, in pixels of the screen. The room around one at the edge ends there. */
function boxOf(item: PlacedIcon, { icon, scale, width, height }: DeskScreen) {
  return { left: Math.max(0, item.x - SIDE * scale), top: Math.max(0, item.y - TOP * scale), right: Math.min(width, item.x + icon + SIDE * scale), bottom: Math.min(height, item.y + icon + NAME_HEIGHT * scale) };
}

/**
 * The upper left corner of the piece (`width` × `height` pixels of the screen) with the most
 * icons that count, whole ones, in its middle. Never beyond the screen's edge.
 */
export function bestCut({ screen, items }: Desk, width: number, height: number, counts: (item: PlacedIcon) => boolean = () => true): Cut {
  const clamp = (value: number, size: number, whole: number) => Math.max(0, Math.min(value, Math.max(0, whole - size)));
  const wanted = items.filter(counts);
  const boxes = (wanted.length > 0 ? wanted : items).map((item) => boxOf(item, screen));
  let best: { count: number; inside: typeof boxes } = { count: 0, inside: [] };
  for (const across of boxes) {
    for (const down of boxes) {
      // One icon gives the left edge, another the upper one.
      const x = clamp(across.left, width, screen.width);
      const y = clamp(down.top, height, screen.height);
      const inside = boxes.filter((box) => box.left >= x - 1 && box.right <= x + width + 1 && box.top >= y - 1 && box.bottom <= y + height + 1);
      if (inside.length > best.count) best = { count: inside.length, inside };
    }
    // Thousands of icons: the first few hundred tries find a good place too.
    if (boxes.length > 150 && best.count >= 6) break;
  }
  if (best.count === 0) return { x: 0, y: 0 };
  const middle = (low: number, high: number) => (low + high) / 2;
  return {
    x: Math.round(clamp(middle(Math.min(...best.inside.map((b) => b.left)), Math.max(...best.inside.map((b) => b.right))) - width / 2, width, screen.width)),
    y: Math.round(clamp(middle(Math.min(...best.inside.map((b) => b.top)), Math.max(...best.inside.map((b) => b.bottom))) - height / 2, height, screen.height)),
  };
}
