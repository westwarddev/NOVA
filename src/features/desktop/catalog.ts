import type { LucideIcon } from "lucide-react";
import { DOCK_WIDGETS } from "@/features/dock/widgets/registry";
import { DOCK_WIDGET_CATEGORIES, type DockWidgetCategory, type DockWidgetDefinition } from "@/features/dock/widgets/types";
import type { Rect } from "./layout";
import type { Area, DesktopSize, DesktopStyle, DesktopWidget } from "./types";
import { clockWall } from "./wall/clock";
import { dayWall, greetingWall, monthWall, playingWall } from "./wall/day";
import type { WallDefinition } from "./wall/types";

// Everything that can stand on the desktop: the widgets made for it, and the dock's whole
// catalogue, whose cards lie open here.

export const WALL_WIDGETS: readonly WallDefinition[] = [clockWall, dayWall, monthWall, playingWall, greetingWall];

/** The dock's clipboard history exists only while the dock runs with that widget in it. */
const ONLY_IN_DOCK: ReadonlySet<string> = new Set(["clipboard"]);
export const CARD_WIDGETS: readonly DockWidgetDefinition[] = DOCK_WIDGETS.filter((widget) => widget.Card && !ONLY_IN_DOCK.has(widget.kind));

export type DesktopCategory = "wall" | DockWidgetCategory;
export const DESKTOP_CATEGORIES: readonly { id: DesktopCategory; label: string }[] = [{ id: "wall", label: "Für den Desktop" }, ...DOCK_WIDGET_CATEGORIES];

export interface DesktopKind {
  kind: string;
  name: string;
  description: string;
  icon: LucideIcon;
  category: DesktopCategory;
  keywords: string;
  wall: WallDefinition | null;
  card: DockWidgetDefinition | null;
  defaultStyle: DesktopStyle;
  defaultSize: DesktopSize;
  sizes: readonly DesktopSize[];
}

export const DESKTOP_KINDS: readonly DesktopKind[] = [
  ...WALL_WIDGETS.map(
    (wall): DesktopKind => ({ ...wall, category: "wall", wall, card: null, sizes: ["s", "m", "l", "xl"] }),
  ),
  ...CARD_WIDGETS.map(
    (card): DesktopKind => ({ kind: card.kind, name: card.name, description: card.description, icon: card.icon, category: card.category, keywords: card.keywords ?? "", wall: null, card, defaultStyle: "glass", defaultSize: "m", sizes: ["s", "m", "l"] }),
  ),
];
const BY_KIND = new Map(DESKTOP_KINDS.map((kind) => [kind.kind, kind]));

/** What this NOVA knows about a kind (null: from a newer one). */
export function desktopKind(kind: string): DesktopKind | null {
  return BY_KIND.get(kind) ?? null;
}

export function findDesktopKinds(query: string, category: DesktopCategory | null): DesktopKind[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return DESKTOP_KINDS.filter((kind) => {
    if (category && kind.category !== category) return false;
    const text = `${kind.name} ${kind.description} ${kind.keywords}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}

export const SIZE_NAMES: Record<DesktopSize, string> = { s: "Klein", m: "Mittel", l: "Groß", xl: "Riesig" };
export const STYLE_NAMES: Record<DesktopStyle, string> = { glass: "Glas", bare: "Frei", kiln: "Kiln" };
const WALL_ZOOM: Record<DesktopSize, number> = { s: 0.72, m: 1, l: 1.45, xl: 2.1 };
const CARD_ZOOM: Record<DesktopSize, number> = { s: 0.86, m: 1, l: 1.25, xl: 1.25 };
/** A card's height until it was measured once. */
const CARD_HEIGHT = 250;

/** How much larger than its own pixels a widget is drawn. */
export function zoomOf(kind: string, size: DesktopSize): number {
  return (desktopKind(kind)?.wall ? WALL_ZOOM : CARD_ZOOM)[size];
}

export function configOf(widget: Pick<DesktopWidget, "kind" | "config">): Record<string, unknown> {
  const kind = desktopKind(widget.kind);
  return { ...(kind?.wall?.defaults ?? kind?.card?.defaults), ...widget.config };
}

/** Whether the widget's height is its own (cards grow with what they show). */
export const growsOf = (kind: string) => !desktopKind(kind)?.wall;

/** The room a widget takes: exact for the desktop's own, as last measured (else a guess) for cards. */
export function boxOf(widget: Pick<DesktopWidget, "kind" | "size" | "config">, measured?: number): Area {
  const kind = desktopKind(widget.kind);
  const zoom = zoomOf(widget.kind, widget.size);
  if (kind?.wall) {
    const box = kind.wall.box(configOf(widget));
    return { w: Math.round(box.w * zoom), h: Math.round(box.h * zoom) };
  }
  return { w: Math.round((kind?.card?.cardWidth ?? 300) * zoom), h: Math.round((measured ?? CARD_HEIGHT) * zoom) };
}

/** A new widget's id: marked as the desktop's, with its kind and something unique (the shape Rust keeps). */
export function newDesktopId(kind: string): string {
  return `d-${kind.slice(0, 14)}-${Date.now().toString(36)}${Math.floor(Math.random() * 1296)
    .toString(36)
    .padStart(2, "0")}`;
}

export function makeDesktopWidget(kind: string, at: Rect, change: Partial<Pick<DesktopWidget, "style" | "size" | "config">> = {}): DesktopWidget {
  const known = desktopKind(kind);
  return { id: newDesktopId(kind), kind, style: change.style ?? known?.defaultStyle ?? "glass", size: change.size ?? known?.defaultSize ?? "m", x: at.x, y: at.y, w: at.w, h: at.h, config: change.config ?? {} };
}
