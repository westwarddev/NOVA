import { describe, expect, it } from "vitest";
import { placed } from "./wallpaper";

const display = { w: 1920, h: 1080 };
const all = { x: -1920, y: 0, w: 3840, h: 1080 };

describe("the wallpaper as Windows lays it on a display", () => {
  it("fills it and cuts what is too much", () => {
    expect(placed("fill", { w: 1000, h: 1000 }, display, all)).toEqual({ x: 0, y: -420, w: 1920, h: 1920 });
  });
  it("fits it in, with room at the sides", () => {
    expect(placed("fit", { w: 1000, h: 1000 }, display, all)).toEqual({ x: 420, y: 0, w: 1080, h: 1080 });
  });
  it("stretches it, or puts it in the middle as large as it is", () => {
    expect(placed("stretch", { w: 10, h: 10 }, display, all)).toEqual({ x: 0, y: 0, w: 1920, h: 1080 });
    expect(placed("center", { w: 1000, h: 500 }, display, all)).toEqual({ x: 460, y: 290, w: 1000, h: 500 });
  });
  it("runs on over all displays when it spans them", () => {
    // Seen from the right one of two: its left half lies on the other display.
    expect(placed("span", { w: 3840, h: 1080 }, display, all)).toEqual({ x: -1920, y: 0, w: 3840, h: 1080 });
  });
});
