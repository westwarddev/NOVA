import type { LucideIcon } from "lucide-react";
import type { ComponentType } from "react";
import type { DockWidget, DockWidgetSize } from "../types";

export type DockWidgetCategory = "apps" | "time" | "system" | "media" | "info" | "work" | "creative" | "learn" | "well" | "games" | "fun";

export const DOCK_WIDGET_CATEGORIES: readonly { id: DockWidgetCategory; label: string }[] = [
  { id: "apps", label: "Apps" },
  { id: "time", label: "Zeit & Fokus" },
  { id: "system", label: "System" },
  { id: "media", label: "Medien" },
  { id: "info", label: "Infos" },
  { id: "work", label: "Produktiv" },
  { id: "creative", label: "Kreativ" },
  { id: "learn", label: "Lernen" },
  { id: "well", label: "Wohlbefinden" },
  { id: "games", label: "Spiele" },
  { id: "fun", label: "Spaß" },
];

/** What every widget gets: itself, its settings, how it is drawn and what it may ask the dock. */
export interface DockWidgetProps<C extends object = Record<string, unknown>> {
  widget: DockWidget;
  /** Its settings: the saved ones over its defaults. */
  config: C;
  setConfig: (patch: Partial<C>) => void;
  /** As drawn: in a column always "s". */
  size: DockWidgetSize;
  vertical: boolean;
  /** A picture (the studio's stage, the gallery): it shows, but nothing it does is kept. */
  preview: boolean;
  /** Typing in its card: the dock takes the keyboard (true) and gives it back (false). */
  keyboard: (on: boolean) => void;
  closeCard: () => void;
  /** Keeps the card open while the pointer is away from the dock (picking a colour on the screen). */
  hold?: (on: boolean) => void;
}

export interface DockWidgetDefinition<C extends object = Record<string, unknown>> {
  kind: string;
  name: string;
  /** One line for the gallery. */
  description: string;
  category: DockWidgetCategory;
  icon: LucideIcon;
  sizes: readonly DockWidgetSize[];
  defaultSize: DockWidgetSize;
  defaults: C;
  /** More words the gallery's search finds it by. */
  keywords?: string;
  /** Its card's width (px). */
  cardWidth?: number;
  /** It fetches from the internet (the weather). */
  network?: boolean;
  /** The tile in the bar. */
  Tile: ComponentType<DockWidgetProps<C>>;
  /** The large card a click opens above it. */
  Card?: ComponentType<DockWidgetProps<C>>;
  /** It left the dock: what it runs on its own stops (a sound, an engine). */
  onRemove?: () => void;
}

/** A definition with its settings' type checked, kept in the list with the others. */
export function defineWidget<C extends object>(definition: DockWidgetDefinition<C>): DockWidgetDefinition {
  return definition as unknown as DockWidgetDefinition;
}
