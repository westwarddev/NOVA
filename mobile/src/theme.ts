// NOVA's design system on the phone (2.0). One theme object, made from the design in use
// (src/design/): colours and the ground, corners, type, shadows and motion. Screens and
// components read it through `useTheme` and `themed` and never name a colour, a radius or
// a font themselves, so a new design reaches every screen at once.
import { type ImageStyle, StyleSheet, type TextStyle, useColorScheme, type ViewStyle } from "react-native";
import { type Appearance, type Look, useAppearance } from "./appearance";
import { type Design, type PresetId, resolveDesign } from "./design/design";
import { type Corners, cornersOf, MOTION, type Motion, type Palette, paletteOf, type TintName } from "./design/palette";

export type { Corners, Motion, Palette, TintName };

/** One scale for every gap and padding. */
export const space = { xs: 4, sm: 8, md: 12, lg: 16, xl: 20, xxl: 28, page: 18 } as const;

/** Nothing a finger has to hit is smaller than this (Android's own minimum is 48 dp, Apple's 44 pt). */
export const TOUCH = 48;

/** Room screens leave at the bottom for the floating tab bar. */
export const TAB_BAR_ROOM = 106;

// Inter, loaded once at start (app/_layout.tsx) under these names. One family name per
// weight and no `fontWeight` beside it: Android would thicken the face a second time.
export const fonts = {
  thin: "Inter_200ExtraLight",
  light: "Inter_300Light",
  regular: "Inter_400Regular",
  medium: "Inter_500Medium",
  semibold: "Inter_600SemiBold",
} as const;

export type TypeVariant = "number" | "display" | "title" | "headline" | "body" | "bodyStrong" | "callout" | "footnote" | "caption";

/**
 * The type scale: big and light at the top, calm in the middle, small labels never
 * shouted in capitals. Sizes scale with Android's font size setting, line heights follow.
 */
export const type: Record<TypeVariant, TextStyle> = {
  number: { fontFamily: fonts.thin, fontSize: 46, lineHeight: 52, letterSpacing: -1.8, fontVariant: ["tabular-nums"] },
  display: { fontFamily: fonts.light, fontSize: 33, lineHeight: 40, letterSpacing: -1.1 },
  title: { fontFamily: fonts.medium, fontSize: 21.5, lineHeight: 28, letterSpacing: -0.5 },
  headline: { fontFamily: fonts.semibold, fontSize: 16, lineHeight: 22, letterSpacing: -0.2 },
  body: { fontFamily: fonts.regular, fontSize: 15.5, lineHeight: 22.5, letterSpacing: -0.1 },
  bodyStrong: { fontFamily: fonts.semibold, fontSize: 15.5, lineHeight: 22, letterSpacing: -0.1 },
  callout: { fontFamily: fonts.regular, fontSize: 14, lineHeight: 20.5 },
  footnote: { fontFamily: fonts.regular, fontSize: 12.5, lineHeight: 18 },
  caption: { fontFamily: fonts.medium, fontSize: 13, lineHeight: 18 },
};

/** Before 2.0 titles were bold: "Klassisch" keeps them a good deal heavier. */
const classicType: Record<TypeVariant, TextStyle> = {
  ...type,
  number: { ...type.number, fontFamily: fonts.light },
  display: { ...type.display, fontFamily: fonts.semibold, fontSize: 30, lineHeight: 37 },
  title: { ...type.title, fontFamily: fonts.semibold },
};

/** How far fixed-size chrome (tab labels, badges) may grow with the system font size. */
export const CHROME_FONT_SCALE = 1.12;
/** The big numbers and titles are large already; at 1.3 they would push everything else off a small phone. */
export const BIG_FONT_SCALE = 1.15;

/** Blur under the tab bar, the only one in the app (expo-blur's 1 to 100). */
export const blur = { bar: 42 } as const;

export interface Theme {
  /** The design and the brightness it was made from; equal keys look equal. */
  key: string;
  name: string;
  preset: PresetId | null;
  design: Design;
  colors: Palette;
  radius: Corners;
  type: Record<TypeVariant, TextStyle>;
  motion: Motion;
  /** Shadows by height: cards lie flat on the ground, bars and sheets float. */
  elevation: Record<"none" | "floating", ViewStyle>;
}

const made = new Map<string, Theme>();

/** The theme for a look; made once, so styles made from it are reused. */
export function themeFor(look: Pick<Look, "choice" | "pc">, scheme: "dark" | "light"): Theme {
  const { design, name, preset } = resolveDesign(look.choice, look.pc);
  const key = JSON.stringify([scheme, design]);
  const known = made.get(key);
  if (known) return known;
  const colors = paletteOf(design, scheme);
  const theme: Theme = {
    key,
    name,
    preset,
    design,
    colors,
    radius: cornersOf(design.corners),
    type: design.plain ? classicType : type,
    motion: MOTION[design.motion],
    elevation: {
      none: {},
      floating: { elevation: 14, shadowColor: colors.shadow, shadowOpacity: scheme === "dark" ? 0.45 : 0.2, shadowRadius: 18, shadowOffset: { width: 0, height: 8 } },
    },
  };
  // Dragging the corners or a colour makes a theme per step; the old ones can go.
  if (made.size > 48) made.clear();
  made.set(key, theme);
  return theme;
}

export function useScheme(mode: Appearance): "dark" | "light" {
  const system = useColorScheme();
  return mode === "system" ? (system === "light" ? "light" : "dark") : mode;
}

/** The theme in use: the user's design, or the PC's. */
export function useTheme(): Theme {
  const shown = useAppearance((s) => s.shown);
  return themeFor(shown, useScheme(shown.mode));
}

/**
 * Styles that depend on the theme, made once per theme. Use like StyleSheet.create:
 * `const useStyles = themed((t) => ({ card: { backgroundColor: t.colors.surface } }))`.
 */
export function themed<T extends Record<string, ViewStyle | TextStyle | ImageStyle>>(factory: (theme: Theme) => T): () => T {
  const cache = new WeakMap<Theme, T>();
  return () => {
    const theme = useTheme();
    let styles = cache.get(theme);
    if (!styles) {
      styles = StyleSheet.create(factory(theme)) as T;
      cache.set(theme, styles);
    }
    return styles;
  };
}
