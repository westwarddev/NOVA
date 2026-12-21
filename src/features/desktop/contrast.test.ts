import { describe, expect, it } from "vitest";
import { behind, CONTRAST, contrast, DARK_INK, fogged, ground, LIGHT_INK, lightMap, readable } from "./contrast";

const flat = (r: number, g: number, b: number, columns = 8, rows = 4) => {
  const pixels = new Uint8ClampedArray(columns * rows * 4);
  for (let i = 0; i < columns * rows; i++) pixels.set([r, g, b, 255], i * 4);
  return lightMap(pixels, columns, rows);
};

describe("text on any wallpaper", () => {
  it("reads at 4.5 to 1 wherever it stands", () => {
    for (let dark = 0; dark <= 1.0001; dark += 0.05) {
      for (let bright = dark; bright <= 1.0001; bright += 0.05) {
        const how = readable({ dark, bright });
        const ink = how.ink === "light" ? LIGHT_INK : DARK_INK;
        expect(contrast(ink, ground(bright, dark, how))).toBeGreaterThanOrEqual(CONTRAST - 0.01);
        expect(contrast(LIGHT_INK, fogged(bright, how.fog))).toBeGreaterThanOrEqual(CONTRAST - 0.01);
      }
    }
  });

  it("stays light on dark pictures without any shade, and turns dark on bright ones", () => {
    expect(readable({ dark: 0.05, bright: 0.3 })).toMatchObject({ ink: "light", shade: 0 });
    expect(readable({ dark: 0.8, bright: 0.95 })).toMatchObject({ ink: "dark", shade: 0 });
  });

  it("looks only at what lies behind the widget", () => {
    const pixels = new Uint8ClampedArray(8 * 4 * 4);
    // Black on the left half, white on the right.
    for (let i = 0; i < 32; i++) pixels.set(i % 8 < 4 ? [0, 0, 0, 255] : [255, 255, 255, 255], i * 4);
    const map = lightMap(pixels, 8, 4);
    expect(behind(map, { x: 0, y: 0, w: 0.4, h: 1 }).bright).toBeCloseTo(0, 5);
    expect(behind(map, { x: 0.6, y: 0.2, w: 0.3, h: 0.3 }).dark).toBeCloseTo(1, 5);
    const both = behind(map, { x: 0, y: 0, w: 1, h: 1 });
    expect([both.dark, both.bright].map(Math.round)).toEqual([0, 1]);
    // Partly off the display: the nearest part counts.
    expect(behind(map, { x: 0.98, y: 0.98, w: 0.5, h: 0.5 }).dark).toBeCloseTo(1, 5);
  });

  it("weighs colours as the eye does", () => {
    const of = (map: ReturnType<typeof flat>) => behind(map, { x: 0, y: 0, w: 1, h: 1 }).bright;
    expect(of(flat(0, 255, 0))).toBeGreaterThan(of(flat(0, 0, 255)));
    expect(of(flat(128, 128, 128))).toBeCloseTo(128 / 255, 2);
  });
});
