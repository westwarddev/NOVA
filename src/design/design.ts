// NOVA 2.0's design engine: one design dresses every surface at once, the main window,
// the island and the dock. The Design Studio edits it; a few shared choices (accent,
// material, corners, motion) reach all surfaces together, each in its own way.

import { DEFAULT_DOCK_LOOK, type DockLook, type DockMaterial } from "@/features/dock/types";
import { DEFAULT_LOOK, DEFAULT_MOTION, type IslandMotionStyle, type IslandPrefs } from "@/features/island/types";
import { resolveAccentColor } from "./accent";
import { LOOKS, type LookSettings } from "./looks";

/** What a design sets on the island; the rest of its preferences stay the user's. */
export type IslandDesign = Pick<IslandPrefs, "theme" | "edge" | "look" | "motion">;

export interface NovaDesign {
  window: LookSettings;
  island: IslandDesign;
  dock: DockLook;
}

export interface DesignPreset {
  id: string;
  name: string;
  /** One line under the name. */
  mood: string;
  design: NovaDesign;
}

/** The shared material, as each surface understands it. */
export type Material = DockMaterial;

/** How the whole design moves. */
export type Motion = IslandMotionStyle;

// ---------------------------------------------------------------------------
// The shared choices: read from a design, written into every surface
// ---------------------------------------------------------------------------

/** The accent's color (#rrggbb), whatever kind of accent the window has. */
export function accentOf(design: NovaDesign): string {
  return resolveAccentColor(design.window.accent);
}

export function withAccent(design: NovaDesign, color: string): NovaDesign {
  // The island and the dock follow the window's accent: one color, everywhere.
  return { ...design, window: { ...design.window, accent: { kind: "custom", color } }, island: { ...design.island, look: { ...design.island.look, accent: null } } };
}

/** The accent follows the desktop's wallpaper (Windows' own color from it). */
export function accentFollowsWallpaper(design: NovaDesign): boolean {
  return design.window.accent.kind === "wallpaper";
}

/** Lets the accent follow the wallpaper; `color` is what it is now, until the wallpaper says. */
export function withWallpaperAccent(design: NovaDesign, color: string): NovaDesign {
  return { ...design, window: { ...design.window, accent: { kind: "wallpaper", color } }, island: { ...design.island, look: { ...design.island.look, accent: null } } };
}

/** The design's material, as the dock shows it (the most direct of the three). */
export function materialOf(design: NovaDesign): Material {
  return design.dock.material;
}

const WINDOW_GLASS: Record<Material, Pick<LookSettings, "glassOpacity" | "glassTint" | "transparency">> = {
  glass: { glassOpacity: 48, glassTint: "#46525a", transparency: true },
  frost: { glassOpacity: 66, glassTint: "#b9c3cf", transparency: true },
  black: { glassOpacity: 88, glassTint: "#0b0c0f", transparency: true },
};

export function withMaterial(design: NovaDesign, material: Material): NovaDesign {
  // On the edge the island stays black (it has to run on into the bezel).
  const theme: IslandDesign["theme"] = material === "black" ? "black" : "glass";
  return {
    window: { ...design.window, ...WINDOW_GLASS[material] },
    island: { ...design.island, theme },
    dock: { ...design.dock, material },
  };
}

/** Corners in percent of NOVA's own (100 = as designed). */
export function cornersOf(design: NovaDesign): number {
  return design.window.cornerScale;
}

export function withCorners(design: NovaDesign, percent: number): NovaDesign {
  const scale = Math.min(150, Math.max(60, Math.round(percent)));
  const radius = (base: number, min: number, max: number) => Math.min(max, Math.max(min, Math.round((base * scale) / 100)));
  return {
    window: { ...design.window, cornerScale: scale },
    island: { ...design.island, look: { ...design.island.look, radius: radius(DEFAULT_LOOK.radius, 6, 30) } },
    dock: { ...design.dock, radius: radius(DEFAULT_DOCK_LOOK.radius, 6, 30) },
  };
}

export function motionOf(design: NovaDesign): Motion {
  return design.island.motion.style;
}

export function withMotion(design: NovaDesign, style: Motion): NovaDesign {
  // The dock's magnification is its motion: calm designs let icons grow less.
  const magnify = style === "minimal" ? 0 : style === "soft" ? 22 : DEFAULT_DOCK_LOOK.magnify;
  return { ...design, island: { ...design.island, motion: { ...design.island.motion, style } }, dock: { ...design.dock, magnify } };
}

/** The design as it stands, from what each surface has now. */
export function designOf(window: LookSettings, island: IslandPrefs, dock: DockLook): NovaDesign {
  return { window, island: { theme: island.theme, edge: island.edge, look: island.look, motion: island.motion }, dock };
}

export function sameDesign(a: NovaDesign, b: NovaDesign): boolean {
  return JSON.stringify(sorted(a)) === JSON.stringify(sorted(b));
}

/** Keys in one order, however they came (Rust answers in its own). */
function sorted(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sorted);
  if (value && typeof value === "object") {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .map((key) => [key, sorted((value as Record<string, unknown>)[key])]),
    );
  }
  return value;
}

/** What a design leaves as it is on the dock: where it sits and what it shows. That is the
 * user's setup, not a look; a design changes how the dock looks, not where it is. */
export const DOCK_SETUP_KEYS = [
  "position",
  "align",
  "gap",
  "labels",
  "search",
  "clock",
  "status",
  "startIcon",
  "seconds",
  "hour12",
  "date",
  "music",
  "weather",
  "downloads",
  "trash",
  "glide",
  "hop",
] as const satisfies readonly (keyof DockLook)[];

/** `next` as it is put on over `current`: its look, the dock where and as the user has it.
 * A look saved before an option existed gets that option's default. */
export function wearDesign(current: NovaDesign, next: NovaDesign): NovaDesign {
  const setup = Object.fromEntries(DOCK_SETUP_KEYS.map((key) => [key, current.dock[key] ?? DEFAULT_DOCK_LOOK[key]]));
  return { ...next, dock: { ...DEFAULT_DOCK_LOOK, ...next.dock, ...setup } as DockLook };
}

// ---------------------------------------------------------------------------
// Designs to start from
// ---------------------------------------------------------------------------

const lookOf = (id: string): LookSettings => LOOKS.find((look) => look.id === id)!.settings;

const ISLAND: IslandDesign = { theme: "black", edge: true, look: DEFAULT_LOOK, motion: DEFAULT_MOTION };

/** Warm black with an ember accent: Kiln's dot-matrix night. */
const KILN_WINDOW: LookSettings = {
  ...lookOf("graphit"),
  accent: { kind: "custom", color: "#ff9a5c" },
  backdropGradient: { colors: ["#3a2418", "#0c0908", "#241812", "#090706"], style: "mesh", angle: 135, presetId: null },
  glassOpacity: 86,
  glassTint: "#120d0b",
  cornerScale: 92,
};

/** Polar light: teal and violet over deep blue, frosted panes. */
const AURORA_WINDOW: LookSettings = {
  ...lookOf("nebelglas"),
  accent: { kind: "custom", color: "#7ef0d4" },
  backdropGradient: { colors: ["#1d6f6a", "#0b1024", "#5b3fd6", "#070a16"], style: "mesh", angle: 135, presetId: null },
  glassOpacity: 62,
  glassTint: "#9fb2c4",
  cornerScale: 125,
};

export const DESIGN_PRESETS: readonly DesignPreset[] = [
  {
    id: "nova2",
    name: "NOVA 2.0",
    mood: "Nebelglas auf Graphit",
    design: { window: lookOf("nova2"), island: ISLAND, dock: DEFAULT_DOCK_LOOK },
  },
  {
    id: "nebelglas",
    name: "Nebelglas",
    mood: "Kühl, ruhig, viel Glas",
    design: withMotion({ window: lookOf("nebelglas"), island: { ...ISLAND, look: { ...DEFAULT_LOOK, radius: 26 } }, dock: { ...DEFAULT_DOCK_LOOK, radius: 23 } }, "soft"),
  },
  {
    id: "graphit",
    name: "Graphit",
    mood: "Fast schwarz, alles am Rand",
    design: { window: lookOf("graphit"), island: ISLAND, dock: { ...DEFAULT_DOCK_LOOK, form: "edge", material: "black", radius: 18, indicator: "line" } },
  },
  {
    id: "kiln",
    name: "Kiln",
    mood: "Warmes Schwarz, Glut als Akzent",
    design: { window: KILN_WINDOW, island: ISLAND, dock: { ...DEFAULT_DOCK_LOOK, material: "black", radius: 16, indicator: "glow", magnify: 26 } },
  },
  {
    id: "aurora",
    name: "Aurora",
    mood: "Polarlicht und mattes Glas",
    design: { window: AURORA_WINDOW, island: { ...ISLAND, edge: false, theme: "glass", look: { ...DEFAULT_LOOK, radius: 27 } }, dock: { ...DEFAULT_DOCK_LOOK, material: "frost", radius: 25, iconSize: 42, magnify: 44 } },
  },
  {
    id: "classic",
    name: "Klassisch",
    mood: "NOVA wie bisher",
    design: { window: lookOf("classic"), island: { ...ISLAND, edge: false }, dock: DEFAULT_DOCK_LOOK },
  },
];

/** The preset this design is, if it is one unchanged. */
export function presetOf(design: NovaDesign): DesignPreset | null {
  return DESIGN_PRESETS.find((preset) => sameDesign(wearDesign(design, preset.design), design)) ?? null;
}

// ---------------------------------------------------------------------------
// "Überrasch mich": a design that holds together
// ---------------------------------------------------------------------------

/** Accents that read on dark glass, each with a background that belongs to it. */
const SURPRISES: readonly { accent: string; colors: [string, string, string, string] }[] = [
  { accent: "#8fb6ff", colors: ["#3d5661", "#0d0f12", "#22262b", "#0a0b0d"] },
  { accent: "#c9a2ff", colors: ["#4b2f7a", "#0d0a16", "#2a1f45", "#08060f"] },
  { accent: "#7ef0d4", colors: ["#1d6f6a", "#0b1024", "#2d4a6b", "#070a16"] },
  { accent: "#ffb86b", colors: ["#5a3420", "#0f0a08", "#3a2a1c", "#0a0706"] },
  { accent: "#ff7eb3", colors: ["#6a2550", "#110814", "#3a1e3f", "#0b0610"] },
  { accent: "#9cf06a", colors: ["#2f5a2a", "#0a0f0a", "#24382a", "#070a07"] },
  { accent: "#6ad7ff", colors: ["#1d4f7a", "#070d16", "#244a5c", "#060a10"] },
];

const MATERIALS: readonly Material[] = ["glass", "frost", "black"];
const MOTIONS: readonly Motion[] = ["springy", "soft", "minimal"];

/** A new design from `from`: another accent with its own background, material, corners, form. */
export function surprise(from: NovaDesign, random: () => number = Math.random): NovaDesign {
  const pick = <T,>(items: readonly T[]) => items[Math.floor(random() * items.length) % items.length]!;
  const current = accentOf(from).toLowerCase();
  const choices = SURPRISES.filter((s) => s.accent !== current);
  const colors = pick(choices.length ? choices : SURPRISES);
  let design = withAccent(from, colors.accent);
  design = { ...design, window: { ...design.window, backdropGradient: { colors: colors.colors, style: "mesh", angle: 135, presetId: null }, wallpaperBackdrop: false, backdropImage: null } };
  design = withMaterial(design, pick(MATERIALS));
  design = withCorners(design, 85 + Math.round(random() * 45));
  design = withMotion(design, pick(MOTIONS));
  const edge = random() < 0.5;
  return { ...design, island: { ...design.island, edge }, dock: { ...design.dock, form: design.dock.material === "black" && random() < 0.6 ? "edge" : "floating", indicator: pick(["dot", "line", "glow"] as const) } };
}
