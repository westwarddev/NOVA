import type { LucideIcon } from "lucide-react";
import type { ComponentType } from "react";
import type { Area, DesktopSize, DesktopStyle } from "../types";

/** What a widget made for the desktop gets. */
export interface WallProps<C extends object = Record<string, unknown>> {
  id: string;
  config: C;
  style: DesktopStyle;
  /** A picture (the studio, the gallery): it shows, but nothing it does counts. */
  preview: boolean;
}

/** A switch or a choice in the widget's settings. */
export type WallOption =
  | { kind: "switch"; key: string; label: string; hint?: string; when?: (config: Record<string, unknown>) => boolean }
  | { kind: "choice"; key: string; label: string; options: readonly { value: string; label: string }[]; when?: (config: Record<string, unknown>) => boolean };

/** A widget made for the desktop: large, quiet, its numbers as type. */
export interface WallDefinition<C extends object = Record<string, unknown>> {
  kind: string;
  name: string;
  description: string;
  icon: LucideIcon;
  keywords: string;
  /** Its panel at size M, with these settings (logical pixels). */
  box: (config: C) => Area;
  defaults: C;
  defaultStyle: DesktopStyle;
  defaultSize: DesktopSize;
  options: readonly WallOption[];
  View: ComponentType<WallProps<C>>;
}

export function defineWall<C extends object>(definition: WallDefinition<C>): WallDefinition {
  return definition as unknown as WallDefinition;
}
