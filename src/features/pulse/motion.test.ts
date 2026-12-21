import { describe, expect, it } from "vitest";
import { ACCENT_PRESETS } from "@/design/accent";
import { SETTINGS_STORAGE_KEY } from "@/stores/settings";
import { colorsOf, DEFAULT_COLORS, SETTINGS_KEY } from "./colors";
import { demoFrame } from "./demo";
import { BANDS, blades, breath, CAP, clamp01, cleanBands, follow, grain, hit, type Kick, levelAt, REST, settle, SIDE, spikeCount, spikeLength, stepKick, surge } from "./motion";

/** Lets a spring run and returns every value on the way, one per 4 ms. */
function swing(kick: Kick, ms: number): number[] {
  const values: number[] = [];
  let state = kick;
  for (let passed = 0; passed < ms; passed += 4) {
    state = stepKick(state, 4);
    values.push(state.value);
  }
  return values;
}

describe("what arrives from the desktop app", () => {
  it("is always forty-eight levels between 0 and 1, whatever was sent", () => {
    expect(cleanBands([0.5, 2, -1, Number.NaN, "x"]).slice(0, 6)).toEqual([0.5, 1, 0, 0, 0, 0]);
    expect(cleanBands(undefined)).toHaveLength(BANDS);
    expect(cleanBands(Array.from({ length: 200 }, () => 0.3))).toHaveLength(BANDS);
    expect(clamp01(Number.POSITIVE_INFINITY)).toBe(0);
  });
});

describe("following the sound", () => {
  it("rises fast and falls softly", () => {
    const up = follow(0, 1, 16);
    const down = 1 - follow(1, 0, 16);
    expect(up).toBeGreaterThan(0.4);
    expect(down).toBeLessThan(0.1);
    expect(up).toBeGreaterThan(down * 4);
  });

  it("moves the same in one long picture as in several short ones", () => {
    const once = follow(0, 1, 48);
    const thrice = follow(follow(follow(0, 1, 16), 1, 16), 1, 16);
    expect(once).toBeCloseTo(thrice, 6);
    expect(follow(0.3, 0.3, 16)).toBe(0.3);
    expect(follow(0.2, 1, 0)).toBe(0.2);
  });
});

describe("where the sound sits along an edge", () => {
  const levels = Array.from({ length: BANDS }, (_, index) => index / (BANDS - 1));

  it("puts the low sound in the middle and the high sound at both ends", () => {
    expect(levelAt(levels, 0.5)).toBeCloseTo(0);
    expect(levelAt(levels, 0)).toBeCloseTo(1);
    expect(levelAt(levels, 1)).toBeCloseTo(1);
  });

  it("is the same above and below the middle, and blends neighbours", () => {
    expect(levelAt(levels, 0.2)).toBeCloseTo(levelAt(levels, 0.8), 6);
    expect(levelAt(levels, 0.25)).toBeCloseTo(0.5, 6);
    expect(levelAt([], 0.3)).toBe(0);
    expect(levelAt(levels, 7)).toBeCloseTo(1);
  });
});

describe("the jump on a bass hit", () => {
  it("throws the spikes out within a tenth of a second and brings them back", () => {
    const values = swing(hit(REST, 1), 1500);
    const top = Math.max(...values);
    expect(top).toBeGreaterThan(0.8);
    expect(top).toBeLessThan(1.3);
    expect(values.indexOf(top) * 4).toBeLessThan(130);
    expect(Math.abs(values.at(-1)!)).toBeLessThan(0.01);
  });

  it("swings back a little past rest: it springs, it doesn't just fade", () => {
    const low = Math.min(...swing(hit(REST, 1), 1500));
    expect(low).toBeLessThan(-0.03);
    expect(low).toBeGreaterThan(-0.4);
  });

  it("is harder for a harder hit, adds up, and comes to rest exactly", () => {
    expect(Math.max(...swing(hit(REST, 1), 400))).toBeGreaterThan(Math.max(...swing(hit(REST, 0.4), 400)) * 2);
    expect(Math.max(...swing(hit(hit(REST, 1), 1), 400))).toBeGreaterThan(Math.max(...swing(hit(REST, 1), 400)) * 1.5);
    expect(stepKick(REST, 16)).toBe(REST);
    let state = hit(REST, 1);
    for (let passed = 0; passed < 4000; passed += 16) state = stepKick(state, 16);
    expect(state).toBe(REST);
  });

  it("survives a picture that took far too long", () => {
    const after = stepKick(hit(REST, 1), 5000);
    expect(Number.isFinite(after.value)).toBe(true);
    expect(Math.abs(after.value)).toBeLessThan(2);
  });
});

describe("how long a spike is", () => {
  it("grows with the sound and takes a fifth of the screen at full level", () => {
    expect(spikeLength(0, 0, 1920, SIDE)).toBe(0);
    expect(spikeLength(0.5, 0, 1920, SIDE)).toBeCloseTo(192);
    expect(spikeLength(1, 0, 1920, SIDE)).toBeCloseTo(384);
    expect(spikeLength(7, 0, 1920, SIDE)).toBeCloseTo(384);
  });

  it("jumps towards the middle on a hit, the loud spikes furthest and the silent ones too", () => {
    const loud = spikeLength(1, 1, 1920, SIDE) - spikeLength(1, 0, 1920, SIDE);
    const quiet = spikeLength(0.1, 1, 1920, SIDE) - spikeLength(0.1, 0, 1920, SIDE);
    expect(loud).toBeGreaterThan(250);
    expect(quiet).toBeGreaterThan(60);
    expect(loud).toBeGreaterThan(quiet);
    expect(spikeLength(0, 1, 1920, SIDE)).toBeGreaterThan(40);
    // Both sides at their furthest still leave the middle of the screen free.
    expect(spikeLength(1, 1.2, 1920, SIDE)).toBeLessThan(1920 * 0.42);
  });

  it("is a little shorter on the swing back, and never negative", () => {
    expect(spikeLength(0.8, -0.2, 1920, SIDE)).toBeLessThan(spikeLength(0.8, 0, 1920, SIDE));
    expect(spikeLength(0.8, -50, 1920, SIDE)).toBeGreaterThan(0);
    expect(spikeLength(0, -1, 1920, SIDE)).toBe(0);
  });

  it("keeps top and bottom quiet", () => {
    expect(spikeLength(1, 1, 1080, CAP)).toBeLessThan(spikeLength(1, 1, 1920, SIDE) / 3);
  });
});

describe("the mark of the furthest reach", () => {
  it("stays out while the spike falls back, sinks steadily and never goes below the spike", () => {
    expect(settle(300, 100, 16, 1920)).toBeCloseTo(300 - 1920 * 0.2 * 0.016);
    expect(settle(300, 100, 16, 1920)).toBeGreaterThan(290);
    expect(settle(300, 100, 5000, 1920)).toBe(100);
    expect(settle(100, 250, 16, 1920)).toBe(250);
  });
});

describe("the entrance and the quiet", () => {
  it("shoots in once: full after a sixth of a second, gone after a second and a half", () => {
    expect(surge(0)).toBe(0);
    expect(surge(-1)).toBe(0);
    expect(surge(0.16)).toBeCloseTo(1);
    expect(surge(0.08)).toBeLessThan(1);
    expect(surge(1.5)).toBeLessThan(0.01);
  });

  it("breathes within bounds and differently along the edge", () => {
    for (let step = 0; step < 200; step++) {
      const value = breath(step / 200, step * 0.37);
      expect(value).toBeGreaterThanOrEqual(0);
      expect(value).toBeLessThanOrEqual(1);
    }
    expect(breath(0.1, 3)).not.toBeCloseTo(breath(0.6, 3), 3);
  });

  it("gives a spike the same grain every time", () => {
    expect(grain(17)).toBe(grain(17));
    expect(grain(17)).not.toBe(grain(18));
    for (let index = 0; index < 100; index++) expect(grain(index)).toBeGreaterThanOrEqual(0);
    for (let index = 0; index < 100; index++) expect(grain(index)).toBeLessThan(1);
  });
});

describe("the shape of an edge", () => {
  it("has as many spikes as fit, within sane bounds", () => {
    expect(spikeCount(1080, 13)).toBe(83);
    expect(spikeCount(100, 13)).toBe(24);
    expect(spikeCount(100_000, 13)).toBe(260);
  });

  it("is a row of separate blades: each stands in the middle of its slot with a gap beside it", () => {
    const points = blades([10, 40, 0], 300, 0.8);
    expect(Array.from(points)).toEqual([10, 10, 50, 90, 110, 40, 150, 190, 210, 0, 250, 290]);
    // Without a gap the bases touch; a share outside 0..1 is cut to it.
    expect(Array.from(blades([5, 6], 100, 1))).toEqual([0, 5, 25, 50, 50, 6, 75, 100]);
    expect(Array.from(blades([5], 100, 9))).toEqual([0, 5, 50, 100]);
  });

  it("reuses a buffer of the right size and replaces a wrong one", () => {
    const buffer = new Float32Array(2 * 4);
    expect(blades([5, 6], 100, 0.8, buffer)).toBe(buffer);
    expect(blades([5, 6, 7], 100, 0.8, buffer)).not.toBe(buffer);
  });
});

describe("the colours", () => {
  it("reads the settings where the main window keeps them", () => {
    expect(SETTINGS_KEY).toBe(SETTINGS_STORAGE_KEY);
  });

  it("takes the user's accent, preset or own", () => {
    const cyan = ACCENT_PRESETS.find((preset) => preset.id === "cyan")!.color;
    expect(colorsOf(JSON.stringify({ state: { accent: { kind: "preset", id: "cyan" } } })).accent).toBe(cyan);
    const own = colorsOf(JSON.stringify({ state: { accent: { kind: "custom", color: "#FF3DF0" } } }));
    expect(own.accent).toBe("#ff3df0");
    expect(own.companion).not.toBe(own.accent);
    expect(colorsOf(JSON.stringify({ state: { accent: { kind: "wallpaper", color: "#336699" } } })).accent).toBe("#336699");
  });

  it("falls back to NOVA's own colour for anything it can't read", () => {
    for (const stored of [null, "", "not json", "{}", JSON.stringify({ state: {} }), JSON.stringify({ state: { accent: { kind: "custom", color: "red" } } }), JSON.stringify({ state: { accent: 7 } })]) {
      expect(colorsOf(stored), String(stored)).toEqual(DEFAULT_COLORS);
    }
  });
});

describe("the made-up sound of the preview", () => {
  it("is a valid frame with a beat exactly when a new beat begins", () => {
    const beat = 60_000 / 128;
    const frame = demoFrame(beat * 4 + 5, beat * 4 - 5);
    expect(frame.beat).toBe(true);
    expect(frame.bands).toHaveLength(BANDS);
    expect(frame.bands.every((level) => level >= 0 && level <= 1)).toBe(true);
    expect(frame.bass).toBeGreaterThan(0.9);
    expect(demoFrame(beat * 4 + 40, beat * 4 + 24).beat).toBe(false);
    // Low sound right after the kick, far less half a beat later.
    expect(demoFrame(beat * 4 + 5, beat * 4).bands[0]!).toBeGreaterThan(demoFrame(beat * 4.5, beat * 4.5 - 16).bands[0]! * 3);
  });
});
