// NOVA 2.0's dock: what it looks like and what it holds. Mirrors `DockPrefs` in dock.rs;
// default-prefs.json is the one source for the defaults, tested on both sides.

import type { ReactNode } from "react";
import defaults from "./default-prefs.json";

/** Floating above the bottom edge, or sitting on it like the island hangs from the top. */
export type DockForm = "floating" | "edge";
/** Glass shows the wallpaper through fog; frost is a matt, lighter pane; black is solid. */
export type DockMaterial = "glass" | "frost" | "black";
/** What marks an app that is open. */
export type DockIndicator = "dot" | "line" | "glow" | "none";
/** When the dock makes way (in the taskbar's place only): never (windows end above it), for
 * the window in front (windows get the whole screen), or always until the pointer comes to the bottom edge. */
export type DockHide = "never" | "smart" | "always";
/** What the Start button shows; it opens Windows' Start menu either way. */
export type DockStartIcon = "nova" | "windows";
/** Which edge of the main display the dock sits at (the top is Nova Island's). */
export type DockPosition = "bottom" | "left" | "right";
/** Along its edge: in the middle, or at the start (left, or the top). */
export type DockAlign = "center" | "start";
/** The shadow under the bar. */
export type DockShadow = "none" | "soft" | "strong";
/** The date under the time. */
export type DockDate = "full" | "short" | "none";
/** How windows glide out of their icon and back (off: Windows' own way). */
export type DockGlide = "off" | "fast" | "normal" | "slow";

export interface DockLook {
  form: DockForm;
  material: DockMaterial;
  /** Icon size (px). */
  iconSize: number;
  /** How much icons grow towards the pointer (percent of their size, 0 = not at all). */
  magnify: number;
  /** Corner radius of the bar (px). */
  radius: number;
  /** Room between icons (px). */
  spacing: number;
  indicator: DockIndicator;
  /** The field "Suchen" beside Start: Windows' own search. */
  search: boolean;
  /** Time and date at the end. */
  clock: boolean;
  /** Network, volume and battery beside the clock. */
  status: boolean;
  startIcon: DockStartIcon;

  // Colour and light
  /** A colour laid over the pane: "" none, "accent" NOVA's accent, or "#rrggbb". */
  tint: string;
  /** How strongly the tint colours the pane (percent). */
  tintStrength: number;
  /** How solid the pane is (percent; the icons stay solid). */
  opacity: number;
  /** A rim of light in the accent colour. */
  rim: boolean;
  shadow: DockShadow;

  // Place
  position: DockPosition;
  align: DockAlign;
  /** Room between the floating bar and the screen's edge (px). */
  gap: number;
  /** Room around the icons inside the bar (px). */
  padding: number;

  // Icons
  /** App names under the icons. */
  labels: boolean;
  /** A soft shadow under each icon. */
  iconShadow: boolean;
  /** A faint reflection of each icon on the bar. */
  reflection: boolean;
  /** Icons in grey until the pointer comes. */
  monochrome: boolean;

  // Clock
  seconds: boolean;
  hour12: boolean;
  date: DockDate;

  // Motion
  /** How far the growing spreads from the pointer (tenths of an icon size). */
  reach: number;
  /** A click makes the icon hop. */
  hop: boolean;
  glide: DockGlide;

  // Modules
  /** Now playing, with play/pause and next. */
  music: boolean;
  /** The weather of the place chosen in NOVA (Live). */
  weather: boolean;
  /** The newest downloads, a click away. */
  downloads: boolean;
  /** The recycle bin. */
  trash: boolean;
}

/** How wide a widget is in the bar: about an icon, two, or three and a half (a column: always one). */
export type DockWidgetSize = "s" | "m" | "l";
/** Before the apps, among them, or after them. */
export type DockWidgetZone = "lead" | "apps" | "tail";

/** A widget in the bar; mirrors `DockWidget` in dock.rs. Among the apps, `index` is how many pinned
 * apps come before it; within one place the list's order counts. */
export interface DockWidget {
  id: string;
  kind: string;
  size: DockWidgetSize;
  zone: DockWidgetZone;
  index: number;
  config: Record<string, unknown>;
}

export interface DockPrefs {
  /** The dock replaces Windows' taskbar (opt-in; the taskbar comes back when it is off). */
  enabled: boolean;
  look: DockLook;
  hide: DockHide;
  /** Changed only through `dock_widgets_set` (dock_configure keeps what is saved). */
  widgets: DockWidget[];
}

export const DEFAULT_DOCK_PREFS: DockPrefs = defaults as DockPrefs;
export const DEFAULT_DOCK_LOOK: DockLook = DEFAULT_DOCK_PREFS.look;

/** The same limits as `DockLook::sanitized` in dock.rs. */
export const DOCK_LIMITS = {
  iconSize: { min: 30, max: 56 },
  magnify: { min: 0, max: 80 },
  radius: { min: 6, max: 44 },
  spacing: { min: 2, max: 14 },
  tintStrength: { min: 5, max: 60 },
  opacity: { min: 40, max: 100 },
  gap: { min: 0, max: 32 },
  padding: { min: 4, max: 16 },
  reach: { min: 15, max: 40 },
} as const;

/** An app on the dock: pinned, or open without being pinned. */
export interface DockApp {
  id: string;
  name: string;
  /** Its icon: an image URL (from Windows' icon list), something drawn, or null for its first letter. */
  icon: string | ReactNode | null;
  /** It has a window open. */
  running: boolean;
  /** Its window is in front. */
  active?: boolean;
  /** On the dock for good; else only while it is open (after the pinned ones). */
  pinned?: boolean;
  /** One of its windows flashed for attention (a new message) and it wasn't in front since. */
  attention?: boolean;
}

/** The dock's corner for the network, the volume and the battery; mirrors `DockSystem` in dock/system.rs. */
export interface DockSystem {
  network: { kind: "wifi" | "wired" | "none"; name: string | null; bars: number | null; internet: boolean };
  /** 0–1; null without an output device. */
  volume: { level: number; muted: boolean } | null;
  /** null on a PC without a battery. */
  battery: { percent: number; charging: boolean } | null;
}

/** What the dock's modules show (a module without its data stays away). */
export interface DockModules {
  music?: { title: string; artist: string; artwork: string | null; playing: boolean; canNext: boolean } | null;
  /** The weather of NOVA's place; `place` null while none is chosen (the module then says so). */
  weather?: { temperature: number | null; unit: string; code: number; isDay: boolean; place: string | null } | null;
  /** The newest downloads (name, icon). */
  downloads?: { items: { id: string; name: string; icon: string | null }[] } | null;
  trash?: { items: number } | null;
}

const HEX = /^#[0-9a-f]{6}$/i;

export function clampDockLook(look: DockLook): DockLook {
  const clamp = (value: number, { min, max }: { min: number; max: number }) => Math.round(Math.min(max, Math.max(min, Number.isFinite(value) ? value : min)));
  return {
    ...look,
    iconSize: clamp(look.iconSize, DOCK_LIMITS.iconSize),
    magnify: clamp(look.magnify, DOCK_LIMITS.magnify),
    radius: clamp(look.radius, DOCK_LIMITS.radius),
    spacing: clamp(look.spacing, DOCK_LIMITS.spacing),
    tintStrength: clamp(look.tintStrength, DOCK_LIMITS.tintStrength),
    opacity: clamp(look.opacity, DOCK_LIMITS.opacity),
    gap: clamp(look.gap, DOCK_LIMITS.gap),
    padding: clamp(look.padding, DOCK_LIMITS.padding),
    reach: clamp(look.reach, DOCK_LIMITS.reach),
    tint: look.tint === "accent" || HEX.test(look.tint) ? look.tint : "",
  };
}
