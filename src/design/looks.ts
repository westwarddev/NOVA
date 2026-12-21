import { defaultSettings, type Settings } from "@/stores/settings";
import { gradientCss } from "./backdrop";

/**
 * A look is a design as one bundle: accent, background, glass, corners and font together.
 * It is the seed of NOVA 2.0's design engine, where one design will also dress the dock,
 * the island and the desktop. Today it sets what Settings → Darstellung sets, in one step.
 */
export type LookSettings = Pick<
  Settings,
  | "accent"
  | "transparency"
  | "wallpaperBackdrop"
  | "backdropGradient"
  | "backdropDim"
  | "glassOpacity"
  | "backdropImage"
  | "backdropBlur"
  | "backdropAnimated"
  | "glassTint"
  | "cornerScale"
  | "uiFont"
>;

export type LookId = "classic" | "nova2" | "nebelglas" | "graphit";

export interface Look {
  id: LookId;
  label: string;
  description: string;
  settings: LookSettings;
}

function classic(): LookSettings {
  const { accent, transparency, wallpaperBackdrop, backdropGradient, backdropDim, glassOpacity, backdropImage, backdropBlur, backdropAnimated, glassTint, cornerScale, uiFont } = defaultSettings();
  return { accent, transparency, wallpaperBackdrop, backdropGradient, backdropDim, glassOpacity, backdropImage, backdropBlur, backdropAnimated, glassTint, cornerScale, uiFont };
}

/** Dark fog, cool glass, one quiet accent: the direction of NOVA 2.0. */
const NEBELGLAS: LookSettings = {
  accent: { kind: "custom", color: "#9dc1ff" },
  transparency: true,
  wallpaperBackdrop: false,
  backdropGradient: { colors: ["#46606c", "#1f252c", "#4a5058", "#141a20"], style: "mesh", angle: 135, presetId: null },
  backdropDim: 30,
  glassOpacity: 44,
  backdropImage: null,
  backdropBlur: 0,
  backdropAnimated: false,
  glassTint: "#7d8a93",
  cornerScale: 115,
  uiFont: "inter",
};

/** Almost black and without color of its own, so content and one blue accent carry the page. */
const GRAPHIT: LookSettings = {
  accent: { kind: "custom", color: "#7aa7ff" },
  transparency: true,
  wallpaperBackdrop: false,
  backdropGradient: { colors: ["#2b2b30", "#0c0c0e", "#26262a", "#0a0a0c"], style: "mesh", angle: 135, presetId: null },
  backdropDim: 20,
  glassOpacity: 60,
  backdropImage: null,
  backdropBlur: 0,
  backdropAnimated: false,
  glassTint: "#2c2c31",
  cornerScale: 110,
  uiFont: "inter",
};

/**
 * The look NOVA 2.0 is heading for: Nebelglas and Graphit in one. Graphit's near-black depth
 * as the ground, Nebelglas' cool fog rising from one corner, glass between the two.
 */
const NOVA2: LookSettings = {
  accent: { kind: "custom", color: "#8fb6ff" },
  transparency: true,
  wallpaperBackdrop: false,
  backdropGradient: { colors: ["#3d5661", "#0d0f12", "#22262b", "#0a0b0d"], style: "mesh", angle: 135, presetId: null },
  backdropDim: 24,
  glassOpacity: 54,
  backdropImage: null,
  backdropBlur: 0,
  backdropAnimated: false,
  glassTint: "#46525a",
  cornerScale: 112,
  uiFont: "inter",
};

export const LOOKS: readonly Look[] = [
  { id: "classic", label: "Klassisch", description: "Wie bisher", settings: classic() },
  { id: "nova2", label: "NOVA 2.0", description: "Nebel auf Graphit", settings: NOVA2 },
  { id: "nebelglas", label: "Nebelglas", description: "Kühl und ruhig", settings: NEBELGLAS },
  { id: "graphit", label: "Graphit", description: "Fast schwarz", settings: GRAPHIT },
];

/** The look the settings wear right now, or null once something was changed by hand. */
export function currentLook(settings: LookSettings): LookId | null {
  const same = (look: LookSettings) => (Object.keys(look) as (keyof LookSettings)[]).every((key) => JSON.stringify(look[key]) === JSON.stringify(settings[key]));
  return LOOKS.find((look) => same(look.settings))?.id ?? null;
}

/** What a look's background looks like, for its small preview. */
export function lookBackground(look: Look): string {
  return look.settings.backdropGradient ? gradientCss(look.settings.backdropGradient) : "radial-gradient(at 20% 15%, #5b3fd6 0%, transparent 60%), radial-gradient(at 85% 85%, #2a6df4 0%, transparent 60%), linear-gradient(#0b0d16, #0b0d16)";
}
