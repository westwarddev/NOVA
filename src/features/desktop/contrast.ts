import type { Rect } from "./layout";

// Text on any wallpaper: what lies behind a widget decides whether its ink is light or dark,
// and how much of a soft shade it needs so that it reads (WCAG's 4.5 to 1).

/** The wallpaper's brightness in a coarse grid, 0 (black) to 1 (white), as the eye's sRGB grey. */
export interface LightMap {
  columns: number;
  rows: number;
  light: Float32Array;
}

export interface Readable {
  ink: "light" | "dark";
  /** How strong the shade behind the text is at its middle (0: none needed). */
  shade: number;
  /** How dark the fog of a glass panel must be for light text. */
  fog: number;
}

export const CONTRAST = 4.5;
const linear = (grey: number) => (grey <= 0.04045 ? grey / 12.92 : ((grey + 0.055) / 1.055) ** 2.4);
const grey = (light: number) => (light <= 0.0031308 ? light * 12.92 : 1.055 * light ** (1 / 2.4) - 0.055);

/** WCAG's contrast between two greys (0 to 1, sRGB). */
export function contrast(a: number, b: number): number {
  const [high, low] = [Math.max(linear(a), linear(b)), Math.min(linear(a), linear(b))];
  return (high + 0.05) / (low + 0.05);
}

/** The inks (the greys of `--nd-ink` in desktop.css). */
export const LIGHT_INK = 1;
export const DARK_INK = 0.05;
/** The brightest ground light ink still reads on, and the darkest one for dark ink. */
const BRIGHTEST = grey((linear(LIGHT_INK) + 0.05) / CONTRAST - 0.05);
const DARKEST = grey((linear(DARK_INK) + 0.05) * CONTRAST - 0.05);
/** A glass panel's own tint (the fog's grey) and how much of it there is at least. */
const FOG = 0.075;
const LEAST_FOG = 0.46;

export function lightMap(pixels: Uint8ClampedArray, columns: number, rows: number): LightMap {
  const light = new Float32Array(columns * rows);
  for (let i = 0; i < light.length; i++) {
    const at = i * 4;
    light[i] = grey(0.2126 * linear(pixels[at]! / 255) + 0.7152 * linear(pixels[at + 1]! / 255) + 0.0722 * linear(pixels[at + 2]! / 255));
  }
  return { columns, rows, light };
}

/** The dark and the bright end of what lies behind `rect` (parts of the display, 0 to 1): the tenth and the ninetieth percentile. */
export function behind(map: LightMap, rect: Rect): { dark: number; bright: number } {
  const cut = (from: number, length: number, cells: number): [number, number] => {
    const first = Math.min(cells - 1, Math.max(0, Math.floor(from * cells)));
    return [first, Math.min(cells, Math.max(first + 1, Math.ceil((from + length) * cells)))];
  };
  const [x0, x1] = cut(rect.x, rect.w, map.columns);
  const [y0, y1] = cut(rect.y, rect.h, map.rows);
  const values: number[] = [];
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) values.push(map.light[y * map.columns + x]!);
  values.sort((a, b) => a - b);
  const at = (share: number) => values[Math.round(share * (values.length - 1))]!;
  return { dark: at(0.1), bright: at(0.9) };
}

/** The ink that needs the least help here (light when in doubt: it is NOVA's), and that help.
 * `light`: light ink whatever lies behind (the dock's cards know no other). */
export function readable({ dark, bright }: { dark: number; bright: number }, light = false): Readable {
  // A black shade of strength s turns a grey g into g(1 - s); a white one into g + (1 - g)s.
  const forLight = bright <= BRIGHTEST ? 0 : 1 - BRIGHTEST / bright;
  const forDark = dark >= DARKEST ? 0 : (DARKEST - dark) / (1 - dark);
  // On a busy picture light ink on a shade looks calmer than dark ink on a milky one.
  const busy = Math.max(0, bright - dark - 0.3) * 0.6;
  const ink = light || forLight <= forDark + 0.12 + busy ? "light" : "dark";
  const fog = bright <= BRIGHTEST ? LEAST_FOG : Math.max(LEAST_FOG, (bright - BRIGHTEST) / (bright - FOG));
  return { ink, shade: ink === "light" ? forLight : forDark, fog: Math.min(0.94, fog) };
}

/** The ground the text ends up on (for the tests, and to say how well it reads). */
export function ground(bright: number, dark: number, how: Readable): number {
  return how.ink === "light" ? bright * (1 - how.shade) : dark + (1 - dark) * how.shade;
}

export function fogged(bright: number, fog: number): number {
  return bright * (1 - fog) + FOG * fog;
}
