// Small, dependency-free colour math for the design system. The same formulas as on the
// PC (src/design/color.ts there), so a colour reads the same on both.

export interface Rgb {
  r: number;
  g: number;
  b: number;
}

const HEX = /^#[0-9a-f]{6}$/;

/** "#RGB", "rrggbb" or "#RRGGBB" as "#rrggbb"; `null` for anything else. */
export function normalizeHex(value: string): string | null {
  const text = value.trim().toLowerCase().replace(/^#/, "");
  if (!/^([0-9a-f]{3}|[0-9a-f]{6})$/.test(text)) return null;
  return `#${text.length === 3 ? [...text].map((c) => c + c).join("") : text}`;
}

export function isHex(value: unknown): value is string {
  return typeof value === "string" && HEX.test(value);
}

export function parseHex(hex: string): Rgb {
  const n = Number.parseInt(hex.slice(1), 16);
  return { r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255 };
}

export function toHex({ r, g, b }: Rgb): string {
  const channel = (v: number) => Math.round(Math.min(255, Math.max(0, v))).toString(16).padStart(2, "0");
  return `#${channel(r)}${channel(g)}${channel(b)}`;
}

/** `a` with `share` (0 to 1) of `b` in it. */
export function mix(a: string, b: string, share: number): string {
  const [x, y] = [parseHex(a), parseHex(b)];
  return toHex({ r: x.r + (y.r - x.r) * share, g: x.g + (y.g - x.g) * share, b: x.b + (y.b - x.b) * share });
}

/** The colour with an opacity, as Android and the styles want it. */
export function alpha(hex: string, opacity: number): string {
  const { r, g, b } = parseHex(hex);
  return `rgba(${r},${g},${b},${Math.round(opacity * 1000) / 1000})`;
}

/** What `rgba()` from `alpha` looks like on a solid ground. */
export function over(color: string, ground: string): string {
  if (isHex(color)) return color;
  const parts = /^rgba\((\d+),(\d+),(\d+),([\d.]+)\)$/.exec(color);
  if (!parts) throw new Error(`not a colour: ${color}`);
  return mix(ground, toHex({ r: Number(parts[1]), g: Number(parts[2]), b: Number(parts[3]) }), Number(parts[4]));
}

export interface Hsl {
  /** Degrees, 0 to 360. */
  h: number;
  /** 0 to 100. */
  s: number;
  /** 0 to 100. */
  l: number;
}

export function toHsl(hex: string): Hsl {
  const { r, g, b } = parseHex(hex);
  const [rn, gn, bn] = [r / 255, g / 255, b / 255];
  const max = Math.max(rn, gn, bn);
  const d = max - Math.min(rn, gn, bn);
  const l = max - d / 2;
  if (d === 0) return { h: 0, s: 0, l: l * 100 };
  const h = max === rn ? ((gn - bn) / d) % 6 : max === gn ? (bn - rn) / d + 2 : (rn - gn) / d + 4;
  return { h: (h * 60 + 360) % 360, s: (d / (1 - Math.abs(2 * l - 1))) * 100, l: l * 100 };
}

export function fromHsl({ h, s, l }: Hsl): string {
  const sn = Math.min(100, Math.max(0, s)) / 100;
  const ln = Math.min(100, Math.max(0, l)) / 100;
  const hn = ((h % 360) + 360) % 360;
  const c = (1 - Math.abs(2 * ln - 1)) * sn;
  const x = c * (1 - Math.abs(((hn / 60) % 2) - 1));
  const m = ln - c / 2;
  const [r, g, b] = hn < 60 ? [c, x, 0] : hn < 120 ? [x, c, 0] : hn < 180 ? [0, c, x] : hn < 240 ? [0, x, c] : hn < 300 ? [x, 0, c] : [c, 0, x];
  return toHex({ r: (r + m) * 255, g: (g + m) * 255, b: (b + m) * 255 });
}

/** WCAG 2 relative luminance, 0 (black) to 1 (white). */
export function luminance(hex: string): number {
  const { r, g, b } = parseHex(hex);
  const linear = (v: number) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
}

/** WCAG contrast, 1 to 21. */
export function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** `color` made lighter (on dark) or darker (on light) until it reads on `ground`; the hue stays. */
export function readable(color: string, ground: string, ratio: number): string {
  if (contrast(color, ground) >= ratio) return color;
  const lighten = luminance(ground) < 0.18;
  const hsl = toHsl(color);
  for (let l = hsl.l; lighten ? l <= 100 : l >= 0; l += lighten ? 1 : -1) {
    const candidate = fromHsl({ ...hsl, l });
    if (contrast(candidate, ground) >= ratio) return candidate;
  }
  return lighten ? "#ffffff" : "#000000";
}

/** The colour, darkened towards black until it is no brighter than `most`. */
export function dimmed(color: string, most: number): string {
  let result = color;
  for (let step = 0; step < 40 && luminance(result) > most; step++) result = mix(result, "#000000", 0.08);
  return result;
}
