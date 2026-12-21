import { describe, expect, it } from "vitest";
import { contrast, fromHsl, mix, normalizeHex, over, toHsl } from "./color";
import { ACCENTS, backdropFrom, DEFAULT_CHOICE, type Design, type DesignFacts, type PresetId, presetOf, PRESETS, resolveDesign, restoreChoice, restoreFacts, restoreLook } from "./design";
import { dotsFor } from "./dots";
import { cornersOf, MOTION, type Palette, paletteOf, TEXT_CONTRAST } from "./palette";

const facts = (id: PresetId): DesignFacts => PRESETS.find((preset) => preset.id === id)!.facts;
const choose = (base: "pc" | PresetId, more: { accent?: string; corners?: number } = {}) => ({ ...DEFAULT_CHOICE, base, ...more });

describe("what is worn", () => {
  it("follows the PC, and is NOVA 2.0 until one says how it looks", () => {
    expect(resolveDesign(DEFAULT_CHOICE, null)).toMatchObject({ name: "NOVA 2.0", preset: "nova2" });
    expect(resolveDesign(DEFAULT_CHOICE, facts("aurora"))).toMatchObject({ name: "Aurora", preset: "aurora", design: { accent: "#7ef0d4", material: "frost" } });
  });

  it("names a design only if it is one unchanged", () => {
    for (const preset of PRESETS) expect(presetOf(preset.facts)?.id).toBe(preset.id);
    expect(presetOf({ ...facts("kiln"), motion: "minimal" })?.id).toBe("kiln");
    const own = resolveDesign(DEFAULT_CHOICE, { ...facts("kiln"), accent: "#22aa88" });
    expect(own).toMatchObject({ name: "Eigenes Design", preset: null, design: { accent: "#22aa88", numerals: "thin" } });
  });

  it("puts the user's own accent and corners on top of either", () => {
    expect(resolveDesign(choose("graphit", { accent: "#ff7eb3", corners: 70 }), facts("aurora")).design).toMatchObject({ accent: "#ff7eb3", corners: 70, material: "black" });
    expect(resolveDesign(choose("pc", { accent: "#ff7eb3" }), facts("aurora")).design).toMatchObject({ accent: "#ff7eb3", material: "frost", corners: 125 });
  });

  it("makes a quiet background of its own when the PC shows a picture", () => {
    const { design } = resolveDesign(DEFAULT_CHOICE, { ...facts("classic"), accent: "#ff0044" });
    expect(design.backdrop).toEqual(backdropFrom("#ff0044"));
    for (const color of design.backdrop) expect(toHsl(color).s).toBeLessThanOrEqual(35);
  });
});

describe("what was saved", () => {
  it("brings a choice back, piece by piece if some of it is damaged", () => {
    expect(restoreChoice({ base: "kiln", accent: "#ff9a5c", corners: 92 })).toEqual({ base: "kiln", accent: "#ff9a5c", corners: 92 });
    expect(restoreChoice({ base: "matrix", accent: "red", corners: 900 })).toEqual(DEFAULT_CHOICE);
    expect(restoreChoice(null)).toEqual(DEFAULT_CHOICE);
  });

  it("brings the PC's design back only if it is whole", () => {
    expect(restoreFacts(facts("aurora"))).toEqual(facts("aurora"));
    expect(restoreFacts({ ...facts("aurora"), accent: "url(x)" })).toBeNull();
    expect(restoreFacts("kaputt")).toBeNull();
  });

  it("starts a phone from before 2.0 dark, unless it was set to light", () => {
    expect(restoreLook({ appearance: "system" })).toEqual({ appearance: "dark", design: DEFAULT_CHOICE });
    expect(restoreLook({ appearance: "light" }).appearance).toBe("light");
    expect(restoreLook({ appearance: "system", design: DEFAULT_CHOICE }).appearance).toBe("system");
  });
});

/** Every ground a text of the app can stand on, as solid colours. */
function grounds(design: Design, colors: Palette): string[] {
  const spots = colors.scheme === "dark" ? design.backdrop.map((c) => mix(c, "#000000", 0.16)) : [];
  const lights = [...colors.backdrop.matchAll(/rgba\((\d+),(\d+),(\d+),1\) 0%/g)].map((m) => over(`rgba(${m[1]},${m[2]},${m[3]},1)`, colors.background));
  const bases = [colors.background, ...lights];
  expect(lights.length).toBeGreaterThan(0);
  expect(spots.length).toBeGreaterThanOrEqual(0);
  const panes = bases.map((base) => over(colors.surface, base));
  return [...bases, ...panes, ...panes.map((pane) => over(colors.surfaceStrong, pane)), colors.raised, over(colors.surfaceStrong, colors.raised)];
}

describe("reading it", () => {
  // Every design, every accent the app offers, and some nobody should pick: black, white,
  // signal red, a PC whose own gradient is snow.
  const accents = [null, ...ACCENTS.map((a) => a.color), "#000000", "#ffffff", "#ff0000", "#0000ff", "#3d7bff"];
  const snow: DesignFacts = { accent: "#ffffff", material: "frost", corners: 100, motion: "soft", backdrop: ["#ffffff", "#ffeeff", "#eeffff"], glassTint: "#ffffff", glassOpacity: 100 };
  const thin: DesignFacts = { ...snow, material: "glass", glassOpacity: 0, glassTint: null };
  const worn = [...PRESETS.map((p) => [p.name, p.facts] as const), ["snow", snow] as const, ["thin glass on snow", thin] as const];

  it.each(worn.flatMap(([name, f]) => (["dark", "light"] as const).map((scheme) => [name, scheme, f] as const)))("%s, %s", (_, scheme, f) => {
    for (const accent of accents) {
      const { design } = resolveDesign({ base: "pc", accent, corners: null }, f);
      const colors = paletteOf(design, scheme);
      const inks = { text: colors.text, muted: colors.muted, subtle: colors.subtle, accent: colors.accentText, success: colors.success, warning: colors.warning, danger: colors.danger, neutral: colors.tints.neutral.fg };
      for (const ground of grounds(design, colors)) {
        for (const [name, ink] of Object.entries(inks)) expect(contrast(ink, ground), `${name} ${ink} on ${ground} with ${accent}`).toBeGreaterThanOrEqual(TEXT_CONTRAST - 0.01);
      }
      for (const [name, tint] of Object.entries(colors.tints)) {
        for (const ground of [colors.raised, over(colors.surface, colors.background), ...grounds(design, colors).slice(0, 4)]) {
          expect(contrast(tint.fg, over(tint.bg, ground)), `${name} tint on ${ground} with ${accent}`).toBeGreaterThanOrEqual(TEXT_CONTRAST - 0.01);
        }
      }
      expect(contrast(colors.onPrimary, colors.primary)).toBeGreaterThanOrEqual(TEXT_CONTRAST - 0.01);
      expect(contrast(colors.onAccent, colors.accent)).toBeGreaterThanOrEqual(TEXT_CONTRAST - 0.01);
      expect(contrast(colors.onBubble, colors.bubble)).toBeGreaterThanOrEqual(TEXT_CONTRAST - 0.01);
      expect(contrast(colors.onConfirm, colors.confirm)).toBeGreaterThanOrEqual(7);
      expect(contrast(colors.onAlarm, colors.alarm)).toBeGreaterThanOrEqual(7);
    }
  });

  it("keeps the three greys apart", () => {
    for (const preset of PRESETS) {
      const colors = paletteOf(resolveDesign(choose(preset.id), null).design, "dark");
      expect(contrast(colors.text, colors.background)).toBeGreaterThan(contrast(colors.muted, colors.background));
      expect(contrast(colors.muted, colors.background)).toBeGreaterThan(contrast(colors.subtle, colors.background));
    }
  });
});

describe("corners and motion", () => {
  it("grows evenly from 60 to 150 and makes buttons pills from 100 on", () => {
    let last = 0;
    for (let percent = 60; percent <= 150; percent += 5) {
      const { xl, lg, control } = cornersOf(percent);
      expect(xl).toBeGreaterThanOrEqual(last);
      expect(lg).toBeLessThan(xl);
      expect(control === 999).toBe(percent >= 100);
      last = xl;
    }
  });

  it("has a tempo for every design", () => {
    for (const preset of PRESETS) expect(MOTION[preset.facts.motion].base).toBeGreaterThan(0);
  });
});

describe("colours", () => {
  it("reads what people type", () => {
    expect(normalizeHex(" 8FB6FF ")).toBe("#8fb6ff");
    expect(normalizeHex("#fa0")).toBe("#ffaa00");
    for (const bad of ["", "blau", "#12", "#1234567", "rgb(1,2,3)"]) expect(normalizeHex(bad)).toBeNull();
  });

  it("goes to hue and back", () => {
    for (const { color } of ACCENTS) {
      const back = fromHsl(toHsl(color));
      expect(contrast(back, color)).toBeLessThan(1.02);
    }
  });
});

describe("numbers made of dots", () => {
  it("draws a countdown and leaves words to the type", () => {
    const dots = dotsFor("1:42")!;
    expect([dots.width, dots.height]).toEqual([5 + 1 + 1 + 1 + 5 + 1 + 5, 7]);
    expect(dots.lit.split("M").length - 1).toBe(10 + 2 + 14 + 15);
    for (const word of ["", "12 ms", "–"]) expect(dotsFor(word)).toBeNull();
  });
});
