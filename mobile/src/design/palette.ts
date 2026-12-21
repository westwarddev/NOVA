// From a design to every value a screen draws with: colours, the ground, corners, type
// and motion. Pure, so the contrast promise below is tested for every design and any
// accent (design.test.ts), on dark and on light.
//
// Glass here is a see-through fill with light on its upper edge, over a ground that never
// moves. Nothing is blurred but what lies under the tab bar (ui/TabBar.tsx): on a
// mid-range Android every further blur costs frames while scrolling.

import { alpha, contrast, dimmed, fromHsl, luminance, mix, over, readable, toHsl } from "./color";
import type { Design, DesignMaterial, DesignMotion } from "./design";

export interface Tint {
  fg: string;
  bg: string;
}

export type TintName = "accent" | "neutral" | "green" | "amber" | "red";

export interface Palette {
  /** For the status bar, the keyboard and Android's own dialogs. */
  scheme: "dark" | "light";
  /** The ground as one colour: behind the first frame, between screens, under the status bar. */
  background: string;
  /** The ground with its light, as CSS gradients (React Native draws them itself, without a bitmap). */
  backdrop: string;
  /** Solid ground for things that must not show what is behind them (sheets, toasts). */
  raised: string;
  /** Glass: cards and rows. */
  surface: string;
  surfaceStrong: string;
  surfaceHigh: string;
  /** Text fields sit a step below the surface. */
  field: string;
  /** Light on the upper half of glass, as a CSS gradient. */
  sheen: string;
  border: string;
  /** The rim of light on the upper edge of glass. */
  borderTop: string;
  text: string;
  muted: string;
  subtle: string;
  /** The one accent colour, as a fill. */
  accent: string;
  /** Text and icons on it. */
  onAccent: string;
  /** The accent as text or icon on the ground and on glass. */
  accentText: string;
  /** The one main action of a screen. */
  primary: string;
  onPrimary: string;
  /** Amber: something waits for the user's yes. */
  confirm: string;
  onConfirm: string;
  /** Red as a fill: what can hardly be undone. */
  alarm: string;
  onAlarm: string;
  /** The user's own chat bubble. */
  bubble: string;
  onBubble: string;
  tabActive: string;
  onTabActive: string;
  success: string;
  warning: string;
  danger: string;
  /** The floating tab bar, over blur. */
  bar: string;
  /** The same without blur behind it (Android 11 and older, and while the chat scrolls under it). */
  barSolid: string;
  scrim: string;
  shadow: string;
  tints: Record<TintName, Tint>;
}

export interface Corners {
  sm: number;
  md: number;
  lg: number;
  xl: number;
  /** Buttons and fields: a pill from 100 % on, squarer below. */
  control: number;
  /** Small labels and chips. */
  chip: number;
  pill: number;
}

/** What text may stand on: the WCAG AA ratio for normal text. */
export const TEXT_CONTRAST = 4.5;

const LIGHT_INK = "#ffffff";
const DARK_INK = "#06070a";
const AMBER = "#ffb649";
const ALARM = "#ff7a6e";
const STATUS = { green: "#4ade9d", amber: "#ffc163", red: "#ff8a80" } as const;
const STATUS_LIGHT = { green: "#0b7a4b", amber: "#9a5b00", red: "#c22a22" } as const;

/** Black or white, whichever reads better on `fill`. */
function inkOn(fill: string): string {
  return contrast(LIGHT_INK, fill) >= contrast(DARK_INK, fill) ? LIGHT_INK : DARK_INK;
}

/** A soft round light on the ground: `rx`/`ry` and the place in percent of the screen. */
function glow(color: string, strength: number, rx: number, ry: number, x: number, y: number): string {
  return `radial-gradient(ellipse ${rx}% ${ry}% at ${x}% ${y}%, ${alpha(color, strength)} 0%, ${alpha(color, strength * 0.42)} 48%, ${alpha(color, 0)} 100%)`;
}

const brightest = (colors: readonly string[]) => colors.reduce((best, color) => (luminance(color) > luminance(best) ? color : best));
const darkest = (colors: readonly string[]) => colors.reduce((best, color) => (luminance(color) < luminance(best) ? color : best));

// How each material catches the light: sheen at the top edge, the rim, and how much more
// solid the pane is than on the PC (there it lies over a blurred picture, here it doesn't).
const GLASS: Record<DesignMaterial, { sheen: number; fade: number; rim: number; edge: number; solid: number }> = {
  glass: { sheen: 0.085, fade: 0.02, rim: 0.24, edge: 0.1, solid: 0 },
  frost: { sheen: 0.06, fade: 0.035, rim: 0.2, edge: 0.13, solid: 0.06 },
  black: { sheen: 0.04, fade: 0, rim: 0.13, edge: 0.09, solid: 0.2 },
};

function dark(design: Design): Palette {
  const glass = GLASS[design.material];
  // As on the PC the background is dimmed a little. However bright the user's own
  // gradient is there, here it stays dark enough for light text.
  const spots = design.backdrop.map((color) => dimmed(mix(color, "#000000", 0.16), 0.052));
  const [first, second, third, last] = [spots[0]!, spots[1]!, spots[2] ?? spots[0]!, spots[3] ?? spots[1]!];
  const background = dimmed(darkest(spots), 0.006);
  const brightSpot = brightest([...spots, background]);

  const pane = dimmed(design.glassTint ? mix("#171a22", design.glassTint, 0.3) : "#1c1f2a", 0.04);
  const density = Math.min(0.94, Math.max(0.34, design.glassOpacity / 100) + glass.solid);
  const surface = alpha(pane, density);
  const raised = mix(mix(background, pane, 0.62), "#ffffff", 0.025);

  // The brightest thing text can lie on: glass over the brightest light, with the sheen as
  // strong as it is where the first line starts, and one more layer on top. What reads there reads everywhere.
  const lit = brightest([raised, brightSpot, over(alpha("#ffffff", glass.sheen * 0.7), over(surface, brightSpot))]);
  const worst = over(alpha("#ffffff", 0.08), lit);
  const ink = (color: string, ratio = TEXT_CONTRAST) => readable(color, worst, ratio);
  const accentText = ink(design.accent);
  // A label on its own tint: the tint itself is one more layer under the text.
  const tint = (color: string, bg = alpha(color, 0.14)): Tint => ({ fg: readable(ink(color), over(bg, lit), TEXT_CONTRAST), bg });
  const primary = design.plain ? "#f5f6fb" : design.accent;

  return {
    scheme: "dark",
    background,
    backdrop: [glow(first, 1, 130, 52, 12, -2), glow(third, 0.85, 110, 44, 100, 100), `linear-gradient(180deg, ${mix(background, second, 0.8)} 0%, ${mix(background, last, 0.8)} 100%)`].join(", "),
    raised,
    surface,
    surfaceStrong: alpha("#ffffff", 0.07),
    surfaceHigh: alpha("#ffffff", 0.14),
    field: alpha("#000000", 0.26),
    sheen: `linear-gradient(180deg, ${alpha("#ffffff", glass.sheen)} 0%, ${alpha("#ffffff", glass.fade)} 46%, ${alpha("#ffffff", glass.fade * 0.4)} 100%)`,
    border: alpha("#ffffff", glass.edge),
    borderTop: alpha("#ffffff", glass.rim),
    text: "#f5f7fa",
    muted: ink(mix("#a9b0ba", pane, 0.06), 5.2),
    subtle: ink(mix("#8d95a1", pane, 0.06)),
    accent: design.accent,
    onAccent: inkOn(design.accent),
    accentText,
    primary,
    onPrimary: inkOn(primary),
    confirm: AMBER,
    onConfirm: "#1d1203",
    alarm: ALARM,
    onAlarm: "#1f0603",
    // Tinted glass, not a block of colour: the accent stays for what can be tapped.
    bubble: design.plain ? design.accent : dimmed(mix(pane, design.accent, 0.3), 0.15),
    onBubble: design.plain ? inkOn(design.accent) : "#f5f7fa",
    tabActive: alpha("#ffffff", 0.13),
    onTabActive: "#ffffff",
    success: ink(STATUS.green),
    warning: ink(STATUS.amber),
    danger: ink(STATUS.red),
    bar: alpha(mix(background, pane, 0.5), 0.78),
    barSolid: alpha(mix(background, pane, 0.6), 0.975),
    scrim: alpha("#020306", 0.68),
    shadow: "#000000",
    tints: {
      accent: tint(design.accent),
      neutral: tint("#c3cad4", alpha("#ffffff", 0.08)),
      green: tint(STATUS.green),
      amber: tint(STATUS.amber),
      red: tint(STATUS.red),
    },
  };
}

// Light keeps each design's temperature and turns the glass to milk: white panes on a
// ground that carries a breath of the design's colour, and the accent deep enough to read.
function light(design: Design): Palette {
  const mood = design.backdrop[0] ?? design.accent;
  const background = mix("#f3f3f2", mood, 0.07);
  const shade = mix("#f3f3f2", mix(mood, design.accent, 0.35), 0.2);
  const surface = alpha("#ffffff", design.material === "black" ? 0.82 : 0.7);
  // The darkest thing text can lie on.
  const lit = darkest([background, shade, over(surface, shade)]);
  const worst = over(alpha("#14171d", 0.05), lit);
  const ink = (color: string, ratio = TEXT_CONTRAST) => readable(color, worst, ratio);
  // A pastel pill on paper would fade away, and the same hue merely darkened would shout:
  // the accent gets deep enough for white text and calmer on the way.
  const hue = toHsl(design.accent);
  const fill = readable(fromHsl({ ...hue, s: Math.min(hue.s, 52) }), "#ffffff", 5);
  const accentText = ink(fill);
  const primary = design.plain ? "#15161c" : fill;
  const tint = (color: string, bg = alpha(color, 0.11)): Tint => ({ fg: readable(ink(color), over(bg, lit), TEXT_CONTRAST), bg });

  return {
    scheme: "light",
    background,
    backdrop: [glow(shade, 1, 130, 50, 8, -2), glow(mix(shade, "#ffffff", 0.3), 0.9, 110, 44, 100, 100), `linear-gradient(180deg, ${background} 0%, ${background} 100%)`].join(", "),
    raised: "#ffffff",
    surface,
    surfaceStrong: alpha("#14171d", 0.05),
    surfaceHigh: alpha("#14171d", 0.09),
    field: alpha("#14171d", 0.045),
    sheen: `linear-gradient(180deg, ${alpha("#ffffff", 0.6)} 0%, ${alpha("#ffffff", 0.1)} 60%, ${alpha("#ffffff", 0)} 100%)`,
    border: alpha("#14171d", 0.08),
    borderTop: alpha("#ffffff", 1),
    text: "#14171d",
    muted: ink("#545b67", 5.2),
    subtle: ink("#666d79"),
    accent: fill,
    onAccent: inkOn(fill),
    accentText,
    primary,
    onPrimary: inkOn(primary),
    confirm: AMBER,
    onConfirm: "#1d1203",
    alarm: ALARM,
    onAlarm: "#1f0603",
    bubble: design.plain ? primary : mix("#ffffff", fill, 0.18),
    onBubble: design.plain ? inkOn(primary) : "#14171d",
    tabActive: alpha("#14171d", 0.08),
    onTabActive: "#14171d",
    success: ink(STATUS_LIGHT.green),
    warning: ink(STATUS_LIGHT.amber),
    danger: ink(STATUS_LIGHT.red),
    bar: alpha("#ffffff", 0.78),
    barSolid: alpha("#ffffff", 0.975),
    scrim: alpha("#14171d", 0.4),
    shadow: "#2a3040",
    tints: {
      accent: tint(fill),
      neutral: tint("#49505c", alpha("#14171d", 0.06)),
      green: tint(STATUS_LIGHT.green),
      amber: tint(STATUS_LIGHT.amber),
      red: tint(STATUS_LIGHT.red),
    },
  };
}

export function paletteOf(design: Design, scheme: "dark" | "light"): Palette {
  return scheme === "light" ? light(design) : dark(design);
}

/** Corners in percent of NOVA's own (60 to 150). */
export function cornersOf(percent: number): Corners {
  const scale = percent / 100;
  const r = (base: number, most: number) => Math.min(most, Math.round(base * scale));
  // A button is a pill at 100 % and straightens evenly to a soft rectangle at 60 %.
  const below = Math.max(0, Math.min(1, (percent - 60) / 40));
  const control = percent >= 100 ? 999 : Math.round(12 + below * 16);
  return { sm: r(10, 16), md: r(15, 22), lg: r(21, 30), xl: r(27, 38), control, chip: percent >= 100 ? 999 : Math.round(7 + below * 7), pill: 999 };
}

export interface Motion {
  pressScale: number;
  press: { damping: number; stiffness: number; mass: number };
  spring: { damping: number; stiffness: number; mass: number };
  /** Timed fades, in milliseconds. */
  quick: number;
  base: number;
}

/** Presses and markers are springs: they follow the finger and settle, as lively as the design. */
export const MOTION: Record<DesignMotion, Motion> = {
  springy: { pressScale: 0.965, press: { damping: 20, stiffness: 420, mass: 0.6 }, spring: { damping: 17, stiffness: 230, mass: 0.9 }, quick: 140, base: 220 },
  soft: { pressScale: 0.98, press: { damping: 26, stiffness: 300, mass: 0.7 }, spring: { damping: 26, stiffness: 170, mass: 1 }, quick: 180, base: 300 },
  minimal: { pressScale: 0.99, press: { damping: 34, stiffness: 520, mass: 0.6 }, spring: { damping: 36, stiffness: 380, mass: 0.8 }, quick: 110, base: 160 },
};
