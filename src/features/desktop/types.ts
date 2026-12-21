import type { DockMaterial } from "@/features/dock/types";

/** The surface a widget stands on: glass in NOVA's material, nothing at all, or near-black with dot-matrix numerals. */
export type DesktopStyle = "glass" | "bare" | "kiln";
export type DesktopSize = "s" | "m" | "l" | "xl";

/** A room in logical pixels. */
export interface Area {
  w: number;
  h: number;
}

/** A widget on the desktop; mirrors `DesktopWidget` in src-tauri/src/desktop_layer/prefs.rs. */
export interface DesktopWidget {
  id: string;
  kind: string;
  style: DesktopStyle;
  size: DesktopSize;
  /** Its place in the layout's own area (see `layout.ts`). */
  x: number;
  y: number;
  w: number;
  h: number;
  config: Record<string, unknown>;
}

/** One display's widgets, and how much room there was when they were put in place. */
export interface DesktopLayout {
  area: Area;
  widgets: DesktopWidget[];
}

export interface DesktopPrefs {
  enabled: boolean;
  /** By display: "main" is whichever one is the main display, the others have a key of their own. */
  displays: Record<string, DesktopLayout>;
}

/** A connected display (logical pixels). */
export interface DesktopDisplay {
  key: string;
  name: string;
  primary: boolean;
  width: number;
  height: number;
  /** What the taskbar and NOVA's dock leave free. */
  free: { x: number; y: number; w: number; h: number };
}

export type DesktopMode = "off" | "on" | "preview";

/** Mirrors `DesktopStatus` in src-tauri/src/desktop_layer.rs. */
export interface DesktopStatus {
  prefs: DesktopPrefs;
  displays: DesktopDisplay[];
  mode: DesktopMode;
  /** The display being arranged on the desktop itself. */
  editing: string | null;
  canUndo: boolean;
  canRedo: boolean;
  /** Under which widget's id each kind keeps its data: the dock's where it has one too. */
  data: Record<string, string>;
  /** Where each kind rings and counts: "dock", or a display's key. Once only, wherever it shows. */
  runs: Record<string, string>;
  /** The design's material, as the dock wears it. */
  material: DockMaterial;
}

export const MAIN_DISPLAY = "main";
export const EMPTY_LAYOUT: DesktopLayout = { area: { w: 1536, h: 816 }, widgets: [] };
