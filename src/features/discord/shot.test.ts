import { describe, expect, it } from "vitest";
import { areaBetween, growArea, meant, moveArea, pauseLeft, pullCorner, screenName, sentSize, takenAgo } from "./shot";

const close = (area: object, expected: Record<string, number>) => {
  for (const [key, value] of Object.entries(expected)) expect((area as Record<string, number>)[key]).toBeCloseTo(value, 6);
};

describe("areas in the picture", () => {
  it("can be drawn in any direction and stay inside", () => {
    close(areaBetween({ x: 0.6, y: 0.5 }, { x: 0.2, y: 0.1 }), { x: 0.2, y: 0.1, width: 0.4, height: 0.4 });
    close(areaBetween({ x: 0.9, y: 0.9 }, { x: 1.7, y: -2 }), { x: 0.9, y: 0, width: 0.1, height: 0.9 });
  });

  it("stop at the edges when moved, and keep their size", () => {
    const area = { x: 0.7, y: 0.1, width: 0.2, height: 0.3 };
    close(moveArea(area, 0.5, -0.5), { x: 0.8, y: 0, width: 0.2, height: 0.3 });
  });

  it("grow by keyboard, but never beyond the picture or to nothing", () => {
    const area = { x: 0.7, y: 0.1, width: 0.2, height: 0.3 };
    close(growArea(area, 0.5, 0.1), { width: 0.3, height: 0.4 });
    close(growArea(area, -1, -1), { width: 0.01, height: 0.01 });
  });

  it("keep the opposite corner while one is pulled, also past it", () => {
    const area = { x: 0.2, y: 0.2, width: 0.4, height: 0.4 };
    close(pullCorner(area, "se", { x: 0.9, y: 0.7 }), { x: 0.2, y: 0.2, width: 0.7, height: 0.5 });
    close(pullCorner(area, "nw", { x: 0.1, y: 0.3 }), { x: 0.1, y: 0.3, width: 0.5, height: 0.3 });
    close(pullCorner(area, "nw", { x: 0.8, y: 0.8 }), { x: 0.6, y: 0.6, width: 0.2, height: 0.2 });
  });

  it("tells a drawn area from a click that slipped", () => {
    expect(meant({ x: 0, y: 0, width: 0.004, height: 0.006 }, { width: 1000, height: 500 })).toBe(false);
    expect(meant({ x: 0, y: 0, width: 0.3, height: 0 }, { width: 1000, height: 500 })).toBe(false);
    // One line of small text on a picture of all screens.
    expect(meant({ x: 0, y: 0, width: 0.3, height: 0.006 }, { width: 1000, height: 500 })).toBe(true);
    expect(meant({ x: 0, y: 0, width: 0.02, height: 0.02 }, { width: 1000, height: 500 })).toBe(true);
  });
});

describe("words and numbers", () => {
  it("says how big the picture goes out", () => {
    expect(sentSize({ width: 2560, height: 1440 }, null)).toEqual({ width: 2560, height: 1440 });
    expect(sentSize({ width: 2560, height: 1440 }, { x: 0, y: 0, width: 0.5, height: 0.25 })).toEqual({ width: 1280, height: 360 });
  });

  it("counts the relay's pause down from what the relay said, else from this PC's clock", () => {
    expect(pauseLeft({ seconds: 600, at: 1_000_000 }, null, 1_060_000)).toBe(540);
    expect(pauseLeft({ seconds: 10, at: 1_000_000 }, 12, 1_060_000)).toBe(0);
    expect(pauseLeft({ seconds: 0, at: 1_000_000 }, null, 999_000)).toBe(0);
    expect(pauseLeft(null, 12, 0)).toBe(720);
    expect(pauseLeft(null, null, 0)).toBe(0);
  });

  it("names screens and times", () => {
    expect(screenName(0, 1)).toBe("Dein Bildschirm");
    expect(screenName(1, 3)).toBe("Bildschirm 2");
    const now = new Date(2026, 11, 16, 12).getTime();
    expect(takenAgo(now - 10_000, now)).toBe("gerade eben");
    expect(takenAgo(now - 5 * 60_000, now)).toBe("vor 5 Min");
    expect(takenAgo(now - 3 * 3_600_000, now)).toBe("vor 3 Std");
    expect(takenAgo(now - 30 * 3_600_000, now)).toBe("gestern");
    expect(takenAgo(now - 5 * 24 * 3_600_000, now)).toBe("am 11.12.");
  });
});
