// A change to a design in plain terms: what NOVA AI answers when the user says what they want
// ("gemütlicher", "Dock kleiner"). Every value is checked and kept within what the sliders
// allow, whatever the model wrote; what is not understood is left as it is.

import { DOCK_LIMITS, type DockLook } from "@/features/dock/types";
import type { IslandMotionStyle, IslandTheme } from "@/features/island/types";
import { type BackdropGradient, isUiFont, MAX_BACKDROP_BLUR, MAX_BACKDROP_DIM, MAX_GLASS_OPACITY, MIN_GLASS_OPACITY, sanitizeGradient } from "./backdrop";
import { isHexColor, normalizeHex } from "./color";
import { accentFollowsWallpaper, accentOf, cornersOf, DESIGN_PRESETS, materialOf, motionOf, type NovaDesign, wearDesign, withAccent, withCorners, withMaterial, withMotion, withWallpaperAccent } from "./design";

type Raw = Record<string, unknown>;

const object = (value: unknown): Raw | null => (value !== null && typeof value === "object" && !Array.isArray(value) ? (value as Raw) : null);
const number = (value: unknown, min: number, max: number): number | undefined => (typeof value === "number" && Number.isFinite(value) ? Math.round(Math.min(max, Math.max(min, value))) : undefined);
const color = (value: unknown): string | undefined => (typeof value === "string" && isHexColor(value) ? normalizeHex(value) : undefined);

type Rule = { in: readonly string[] } | { min: number; max: number } | "switch" | "color" | "tint";

function keep(rule: Rule, value: unknown): string | number | boolean | undefined {
  if (rule === "switch") return typeof value === "boolean" ? value : undefined;
  if (rule === "color") return color(value);
  if (rule === "tint") return value === "" || value === "accent" ? value : color(value);
  if ("in" in rule) return typeof value === "string" && rule.in.includes(value) ? value : undefined;
  return number(value, rule.min, rule.max);
}

/** The values of `raw` that `rules` know and allow. */
function allowed(rules: Record<string, Rule>, raw: Raw): Raw {
  const out: Raw = {};
  for (const [key, rule] of Object.entries(rules)) {
    const value = keep(rule, raw[key]);
    if (value !== undefined) out[key] = value;
  }
  return out;
}

/** Everything the dock's look holds; a test keeps this list complete. */
export const DOCK_RULES: Record<keyof DockLook, Rule> = {
  ...DOCK_LIMITS,
  form: { in: ["floating", "edge"] },
  material: { in: ["glass", "frost", "black"] },
  indicator: { in: ["dot", "line", "glow", "none"] },
  search: "switch",
  clock: "switch",
  status: "switch",
  startIcon: { in: ["nova", "windows"] },
  tint: "tint",
  rim: "switch",
  shadow: { in: ["none", "soft", "strong"] },
  position: { in: ["bottom", "left", "right"] },
  align: { in: ["center", "start"] },
  labels: "switch",
  iconShadow: "switch",
  reflection: "switch",
  monochrome: "switch",
  seconds: "switch",
  hour12: "switch",
  date: { in: ["full", "short", "none"] },
  hop: "switch",
  glide: { in: ["off", "fast", "normal", "slow"] },
  music: "switch",
  weather: "switch",
  downloads: "switch",
  trash: "switch",
};

/** The same limits as `IslandLook::sanitized` in prefs.rs. */
const ISLAND_LOOK_RULES: Record<string, Rule> = {
  scale: { min: 80, max: 130 },
  radius: { min: 6, max: 30 },
  closedHeight: { min: 30, max: 46 },
  background: "color",
  opacity: { min: 30, max: 100 },
  frost: { min: 0, max: 100 },
  border: { in: ["off", "fine", "glow"] },
  shadow: { min: 0, max: 100 },
};

const MATERIALS = ["glass", "frost", "black"] as const;
const MOTIONS: readonly IslandMotionStyle[] = ["springy", "soft", "minimal"];
const THEMES: readonly IslandTheme[] = ["black", "white", "glass", "custom"];

/**
 * `design` with `change` put on. The shared choices come first (a preset, then accent,
 * material, corners, motion), so a finer wish for one surface has the last word.
 */
export function applyDesignChange(design: NovaDesign, change: unknown): NovaDesign {
  const raw = object(change);
  if (!raw) return design;
  let next = design;

  const preset = DESIGN_PRESETS.find((p) => p.id === raw.preset);
  if (preset) next = wearDesign(next, preset.design);

  const accent = color(raw.accent);
  if (raw.accentFromWallpaper === true) next = withWallpaperAccent(next, accentOf(next));
  // A shared choice named as it is already leaves the fine differences between the surfaces alone.
  else if (accent && (accent !== accentOf(next) || accentFollowsWallpaper(next))) next = withAccent(next, accent);

  const material = MATERIALS.find((m) => m === raw.material);
  if (material) next = withMaterial(next, material);
  const corners = number(raw.corners, 60, 150);
  if (corners !== undefined && corners !== cornersOf(next)) next = withCorners(next, corners);
  const motion = MOTIONS.find((m) => m === raw.motion);
  if (motion && motion !== motionOf(next)) next = withMotion(next, motion);

  const background = object(raw.background);
  if (background) next = { ...next, window: { ...next.window, ...backgroundOf(background) } };
  const glass = object(raw.glass);
  if (glass) {
    const opacity = number(glass.opacity, MIN_GLASS_OPACITY, MAX_GLASS_OPACITY);
    const tint = color(glass.tint);
    next = { ...next, window: { ...next.window, ...(opacity !== undefined && { glassOpacity: opacity }), ...(tint && { glassTint: tint }) } };
  }
  if (isUiFont(raw.font)) next = { ...next, window: { ...next.window, uiFont: raw.font } };

  const island = object(raw.island);
  if (island) {
    const theme = THEMES.find((t) => t === island.theme);
    const speed = number(island.speed, 50, 200);
    next = {
      ...next,
      island: {
        ...next.island,
        ...(theme && { theme }),
        ...(typeof island.edge === "boolean" && { edge: island.edge }),
        look: { ...next.island.look, ...allowed(ISLAND_LOOK_RULES, island) },
        motion: { ...next.island.motion, ...(speed !== undefined && { speed }) },
      },
    };
  }
  const dock = object(raw.dock);
  if (dock) next = { ...next, dock: { ...next.dock, ...allowed(DOCK_RULES, dock) } };
  return next;
}

function backgroundOf(raw: Raw): Partial<NovaDesign["window"]> {
  const dim = number(raw.dim, 0, MAX_BACKDROP_DIM);
  const blur = number(raw.blur, 0, MAX_BACKDROP_BLUR);
  const rest = { ...(dim !== undefined && { backdropDim: dim }), ...(blur !== undefined && { backdropBlur: blur }) };
  if (raw.wallpaper === true) return { ...rest, wallpaperBackdrop: true, backdropGradient: null, backdropImage: null };
  const gradient: BackdropGradient | null | undefined = raw.colors === undefined ? undefined : sanitizeGradient({ colors: raw.colors, style: raw.style ?? "mesh", angle: raw.angle ?? 135, presetId: null });
  if (!gradient) return rest;
  return { ...rest, wallpaperBackdrop: false, backdropGradient: gradient, backdropImage: null };
}

/** Widgets to put in the dock or take out, by kind; only those that exist. */
export function widgetChange(change: unknown, kinds: ReadonlySet<string>): { add: string[]; remove: string[] } {
  const raw = object(object(change)?.dockWidgets);
  const list = (value: unknown) => (Array.isArray(value) ? [...new Set(value.filter((kind): kind is string => typeof kind === "string" && kinds.has(kind)))].slice(0, 8) : []);
  return { add: list(raw?.add), remove: list(raw?.remove) };
}

/** The design as it is now, in the same words a change uses: what the model starts from. */
export function describeDesign(design: NovaDesign): Raw {
  const { window, island, dock } = design;
  return {
    accent: accentOf(design),
    accentFromWallpaper: accentFollowsWallpaper(design),
    material: materialOf(design),
    corners: cornersOf(design),
    motion: motionOf(design),
    background: {
      wallpaper: window.wallpaperBackdrop,
      ...(window.backdropGradient && { colors: window.backdropGradient.colors, style: window.backdropGradient.style, angle: window.backdropGradient.angle }),
      ownPicture: window.backdropImage !== null,
      dim: window.backdropDim,
      blur: window.backdropBlur,
    },
    glass: { opacity: window.glassOpacity, tint: window.glassTint },
    font: window.uiFont,
    island: { theme: island.theme, edge: island.edge, speed: island.motion.speed, ...allowed(ISLAND_LOOK_RULES, island.look as unknown as Raw) },
    dock,
  };
}
