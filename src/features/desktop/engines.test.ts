import { describe, expect, it } from "vitest";
import { makeDesktopWidget } from "./catalog";
import { enginesOf, goesOn, pcNeeds } from "./engines";

const at = { x: 0, y: 0, w: 300, h: 200 };
const widgets = ["wall-clock", "timer", "note", "plant"].map((kind) => makeDesktopWidget(kind, at));

describe("what goes on by itself", () => {
  it("runs in one window only: the dock's, or one display's", () => {
    const runs = { timer: "main", plant: "main" };
    expect(enginesOf(widgets, { runs }, "main", true).map((w) => w.kind)).toEqual(["timer", "plant"]);
    expect(enginesOf(widgets, { runs }, "other", true)).toEqual([]);
    expect(enginesOf(widgets, { runs: { timer: "dock", plant: "dock" } }, "main", true)).toEqual([]);
  });

  it("while nobody can see the desktop only what must ring or count goes on", () => {
    expect(enginesOf(widgets, { runs: { timer: "main", plant: "main" } }, "main", false).map((w) => w.kind)).toEqual(["timer"]);
    expect(goesOn(widgets, { runs: { plant: "main" } }, "main")).toBe(false);
    expect(goesOn(widgets, { runs: { timer: "main" } }, "main")).toBe(true);
  });

  it("asks about the PC only for widgets that show it, and seldom", () => {
    expect(pcNeeds(["wall-clock", "note", "timer"])).toBeNull();
    expect(pcNeeds(["battery"])).toEqual({ apps: false, every: 8000 });
    expect(pcNeeds(["player"])).toEqual({ apps: true, every: 30_000 });
    expect(pcNeeds(["battery", "screentime"])).toEqual({ apps: true, every: 5000 });
  });
});
