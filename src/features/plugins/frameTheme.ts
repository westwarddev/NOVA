import { useMemo } from "react";
import { type AccentTokens, deriveAccentTokens, resolveAccentColor } from "@/design/accent";
import { MAX_GLASS_OPACITY, tintedGlass, UI_FONTS } from "@/design/backdrop";
import { prefersReducedMotion } from "@/design/themeDom";
import { type Settings, useSettings } from "@/stores/settings";

/**
 * What a plugin's frame learns about the user's design: finished values to draw with, and
 * nothing that says where they come from. No picture, no wallpaper, no names, no settings:
 * a plugin only ever needs to look like the page around it.
 */
export interface FrameTheme extends AccentTokens {
  reducedMotion: boolean;
  /** The glass of a card and of a raised card, as CSS colors. */
  surface: string;
  surfaceStrong: string;
  /** Corner radii in pixels. */
  radiusWidget: number;
  radiusControl: number;
  radiusChip: number;
  /** The interface font, as a CSS font-family list. */
  font: string;
}

/** The glass without transparency effects; the same two values as in styles/index.css. */
const OPAQUE = { surface: "#151a28", surfaceStrong: "#1a2031" };

type Look = Pick<Settings, "accent" | "transparency" | "motion" | "glassOpacity" | "glassTint" | "cornerScale" | "uiFont" | "backdropGradient" | "backdropImage">;

export function frameTheme(look: Look): FrameTheme {
  const corners = look.cornerScale / 100;
  // A frame can't blur what lies behind it. Over the user's own picture its glass is
  // thicker instead, or text would stand on the bare photo.
  const opacity = look.backdropImage && !look.backdropGradient ? Math.min(look.glassOpacity + 26, MAX_GLASS_OPACITY) : look.glassOpacity;
  const glass: Pick<FrameTheme, "surface" | "surfaceStrong"> = look.transparency
    ? { surface: tintedGlass(look.glassTint, opacity), surfaceStrong: tintedGlass(look.glassTint, Math.min(opacity + 28, 95)) }
    : OPAQUE;
  return {
    ...deriveAccentTokens(resolveAccentColor(look.accent)),
    ...glass,
    reducedMotion: look.motion === "reduced" || (look.motion === "system" && prefersReducedMotion()),
    radiusWidget: Math.round(24 * corners),
    radiusControl: Math.round(12 * corners),
    radiusChip: Math.round(9 * corners),
    font: UI_FONTS[look.uiFont].stack,
  };
}

/** The design plugins draw with, kept in step with the settings. */
export function useFrameTheme(): FrameTheme {
  const accent = useSettings((s) => s.accent);
  const transparency = useSettings((s) => s.transparency);
  const motion = useSettings((s) => s.motion);
  const glassOpacity = useSettings((s) => s.glassOpacity);
  const glassTint = useSettings((s) => s.glassTint);
  const cornerScale = useSettings((s) => s.cornerScale);
  const uiFont = useSettings((s) => s.uiFont);
  const backdropGradient = useSettings((s) => s.backdropGradient);
  const backdropImage = useSettings((s) => s.backdropImage);
  return useMemo(
    () => frameTheme({ accent, transparency, motion, glassOpacity, glassTint, cornerScale, uiFont, backdropGradient, backdropImage }),
    [accent, transparency, motion, glassOpacity, glassTint, cornerScale, uiFont, backdropGradient, backdropImage],
  );
}
