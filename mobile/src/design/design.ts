// Which design the app wears. The same designs as on the PC (src/design/design.ts there),
// as the few facts a phone needs: an accent, a background, how the glass is made, how
// round and how lively things are. palette.ts turns them into the theme.
//
// "Wie am PC" follows what the PC sent last ("design.config", NOVA 2.0); the phone keeps
// it, so it also looks like the PC while the PC is off.

import type { DesignConfig, DesignMaterial, DesignMotion } from "@nova/companion-protocol";
import { parsePcMessage } from "@nova/companion-protocol";
import { fromHsl, isHex, toHsl } from "./color";

/** What the PC says about its look. */
export type DesignFacts = Omit<DesignConfig, "type" | "id" | "ts">;

export type PresetId = "nova2" | "nebelglas" | "graphit" | "kiln" | "aurora" | "classic";

export interface Design extends DesignFacts {
  /** The one main button is a plain pill (white on dark) instead of the accent: NOVA before 2.0. */
  plain: boolean;
  /** Big numbers in thin type, or in dots like on a display. */
  numerals: "thin" | "dots";
}

export interface Preset {
  id: PresetId;
  name: string;
  /** One line under the name. */
  mood: string;
  facts: DesignFacts;
  /** Where the phone differs from the PC's facts. */
  phone?: Partial<Design>;
}

export const CORNERS = { min: 60, max: 150, step: 5 } as const;

export const PRESETS: readonly Preset[] = [
  {
    id: "nova2",
    name: "NOVA 2.0",
    mood: "Nebelglas auf Graphit",
    facts: { accent: "#8fb6ff", material: "glass", corners: 112, motion: "springy", backdrop: ["#3d5661", "#0d0f12", "#22262b", "#0a0b0d"], glassTint: "#46525a", glassOpacity: 54 },
  },
  {
    id: "nebelglas",
    name: "Nebelglas",
    mood: "Kühl, ruhig, viel Glas",
    facts: { accent: "#9dc1ff", material: "glass", corners: 115, motion: "soft", backdrop: ["#46606c", "#1f252c", "#4a5058", "#141a20"], glassTint: "#7d8a93", glassOpacity: 44 },
  },
  {
    id: "graphit",
    name: "Graphit",
    mood: "Fast schwarz, ganz schlicht",
    facts: { accent: "#7aa7ff", material: "black", corners: 110, motion: "springy", backdrop: ["#2b2b30", "#0c0c0e", "#26262a", "#0a0a0c"], glassTint: "#2c2c31", glassOpacity: 60 },
  },
  {
    id: "kiln",
    name: "Kiln",
    mood: "Warmes Schwarz, Glut als Akzent",
    facts: { accent: "#ff9a5c", material: "black", corners: 92, motion: "springy", backdrop: ["#3a2418", "#0c0908", "#241812", "#090706"], glassTint: "#120d0b", glassOpacity: 86 },
    phone: { numerals: "dots" },
  },
  {
    id: "aurora",
    name: "Aurora",
    mood: "Polarlicht und mattes Glas",
    facts: { accent: "#7ef0d4", material: "frost", corners: 125, motion: "springy", backdrop: ["#1d6f6a", "#0b1024", "#5b3fd6", "#070a16"], glassTint: "#9fb2c4", glassOpacity: 62 },
  },
  {
    id: "classic",
    name: "Klassisch",
    mood: "NOVA wie bisher",
    facts: { accent: "#8b5cf6", material: "glass", corners: 100, motion: "springy", backdrop: [], glassTint: null, glassOpacity: 50 },
    // The app's look up to 1.3: violet, cyan and pink light on near-black, a white main button.
    phone: { accent: "#8b7bff", backdrop: ["#4a3aa0", "#07080d", "#12424d", "#1c1020"], plain: true },
  },
];

const presetById = (id: PresetId): Preset => PRESETS.find((preset) => preset.id === id)!;

/** Accents that read on every one of these grounds, as the PC offers them. */
export const ACCENTS: readonly { color: string; name: string }[] = [
  { color: "#8fb6ff", name: "Nebelblau" },
  { color: "#c9a2ff", name: "Flieder" },
  { color: "#7ef0d4", name: "Minze" },
  { color: "#ffb86b", name: "Bernstein" },
  { color: "#ff7eb3", name: "Rosa" },
  { color: "#9cf06a", name: "Limette" },
  { color: "#6ad7ff", name: "Himmel" },
  { color: "#f4f6fb", name: "Weiß" },
];

// ---------------------------------------------------------------------------
// What the user picked
// ---------------------------------------------------------------------------

export interface DesignChoice {
  /** A design of the phone's own, or the PC's. */
  base: "pc" | PresetId;
  /** The user's own accent and corners on top; `null` as the design has them. */
  accent: string | null;
  corners: number | null;
}

/** Follows the PC from the start; until one says how it looks, that is NOVA 2.0. */
export const DEFAULT_CHOICE: DesignChoice = { base: "pc", accent: null, corners: null };

/** A saved choice back; anything damaged falls back piece by piece. */
export function restoreChoice(raw: unknown): DesignChoice {
  if (typeof raw !== "object" || raw === null) return DEFAULT_CHOICE;
  const { base, accent, corners } = raw as Record<string, unknown>;
  return {
    base: base === "pc" || PRESETS.some((preset) => preset.id === base) ? (base as DesignChoice["base"]) : DEFAULT_CHOICE.base,
    accent: isHex(accent) ? accent : null,
    corners: typeof corners === "number" && corners >= CORNERS.min && corners <= CORNERS.max ? Math.round(corners) : null,
  };
}

// ---------------------------------------------------------------------------
// The PC's design
// ---------------------------------------------------------------------------

export function factsFrom(message: DesignConfig): DesignFacts {
  const { accent, material, corners, motion, backdrop, glassTint, glassOpacity } = message;
  return { accent, material, corners, motion, backdrop, glassTint, glassOpacity };
}

/** The kept design back, checked like the PC's message; `null` if there is none or it is damaged. */
export function restoreFacts(raw: unknown): DesignFacts | null {
  if (typeof raw !== "object" || raw === null) return null;
  const parsed = parsePcMessage({ ...(raw as Record<string, unknown>), type: "design.config", id: "saved", ts: 0 });
  return parsed.ok && parsed.value.type === "design.config" ? factsFrom(parsed.value) : null;
}

/**
 * The look from saved settings. Before 2.0 there was no design, and "System" was simply the
 * default: such a phone starts dark like NOVA itself. Whoever had picked Hell keeps it.
 */
export function restoreLook(saved: { appearance?: unknown; design?: unknown }): { appearance: "system" | "dark" | "light"; design: DesignChoice } {
  const { appearance } = saved;
  const before2 = saved.design === undefined;
  const mode = appearance === "light" || appearance === "dark" ? appearance : appearance === "system" && !before2 ? "system" : "dark";
  return { appearance: mode, design: restoreChoice(saved.design) };
}

/** The design with a name these facts are, if they are one unchanged. How it moves doesn't count. */
export function presetOf(facts: DesignFacts): Preset | null {
  return (
    PRESETS.find(
      ({ facts: own }) =>
        own.accent === facts.accent &&
        own.material === facts.material &&
        own.corners === facts.corners &&
        own.glassTint === facts.glassTint &&
        own.glassOpacity === facts.glassOpacity &&
        own.backdrop.length === facts.backdrop.length &&
        own.backdrop.every((color, i) => color === facts.backdrop[i]),
    ) ?? null
  );
}

/**
 * A background made from the accent, for a PC that shows its wallpaper or an own picture:
 * the picture stays there, only its mood comes along. Quiet on purpose, never a glow.
 */
export function backdropFrom(accent: string): string[] {
  const { h, s } = toHsl(accent);
  const soft = Math.min(s, 34);
  return [fromHsl({ h, s: soft, l: 27 }), "#0d0e12", fromHsl({ h: h + 24, s: soft * 0.6, l: 16 }), "#0a0b0d"];
}

export interface ResolvedDesign {
  design: Design;
  /** "NOVA 2.0", "Eigenes Design". */
  name: string;
  preset: PresetId | null;
}

const plainDesign = (facts: DesignFacts): Design => ({ ...facts, plain: false, numerals: "thin" });

function fromFacts(facts: DesignFacts): ResolvedDesign {
  const preset = presetOf(facts);
  if (preset) return { design: { ...plainDesign(preset.facts), ...preset.phone, motion: facts.motion }, name: preset.name, preset: preset.id };
  const backdrop = facts.backdrop.length >= 2 ? facts.backdrop : backdropFrom(facts.accent);
  return { design: plainDesign({ ...facts, backdrop }), name: "Eigenes Design", preset: null };
}

/** The design to draw: the choice, the PC's facts where it follows the PC, and the user's own touches. */
export function resolveDesign(choice: DesignChoice, pc: DesignFacts | null): ResolvedDesign {
  const found = choice.base === "pc" ? fromFacts(pc ?? presetById("nova2").facts) : fromFacts(presetById(choice.base).facts);
  return { ...found, design: { ...found.design, accent: choice.accent ?? found.design.accent, corners: choice.corners ?? found.design.corners } };
}

export type { DesignMaterial, DesignMotion };
