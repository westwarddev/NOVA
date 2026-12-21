import { describe, expect, it } from "vitest";
import { anchorOf, findSpace, GAP, inside, MARGIN, overlaps, type Rect, rebase, resized, resolve, roomFor, settle, snap } from "./layout";
import type { DesktopLayout, DesktopWidget } from "./types";

const widget = (id: string, x: number, y: number, w: number, h: number): DesktopWidget => ({ id, kind: "clock", style: "glass", size: "m", x, y, w, h, config: {} });
const layout = (w: number, h: number, ...widgets: DesktopWidget[]): DesktopLayout => ({ area: { w, h }, widgets });

/** Numbers that look random but are the same every run. */
function numbers(seed: number) {
  let state = seed;
  return (below: number) => {
    state = (state * 1103515245 + 12345) % 2147483648;
    return Math.floor((state / 2147483648) * below);
  };
}

describe("a layout on another screen", () => {
  const corners = layout(1600, 860, widget("lt", 24, 24, 300, 160), widget("rb", 1276, 676, 300, 160), widget("mid", 600, 350, 400, 160));

  it("stays as it was on the screen it was made on", () => {
    expect(resolve(corners, { w: 1600, h: 860 })).toMatchObject({ zoom: 1, widgets: [{ x: 24, y: 24 }, { x: 1276, y: 676 }, { x: 600, y: 350 }] });
  });

  it("keeps the distance to the edge each widget stands by on a larger one", () => {
    const { zoom, widgets } = resolve(corners, { w: 2560, h: 1392 });
    expect(zoom).toBe(1);
    expect(widgets.map(({ x, y }) => [x, y])).toEqual([
      [24, 24],
      [2560 - 324, 1392 - 184],
      [1080, 616],
    ]);
  });

  it("shrinks everything together on a smaller one, with the same corners", () => {
    const { zoom, area, widgets } = resolve(corners, { w: 1280, h: 672 });
    expect(zoom).toBeCloseTo(672 / 860, 4);
    const rb = widgets[1]!;
    expect((area.w - rb.x - rb.w) * zoom).toBeCloseTo(24 * zoom, 0);
    expect((rb.y + rb.h) * zoom).toBeLessThanOrEqual(672);
  });

  it("never leaves the screen and never starts to overlap, whatever the screen", () => {
    const next = numbers(7);
    for (let round = 0; round < 300; round++) {
      const area = { w: 1000 + next(2200), h: 560 + next(1200) };
      const widgets: DesktopWidget[] = [];
      for (let i = 0; i < 8; i++) {
        const w = 120 + next(400);
        const h = 80 + next(260);
        const spot: Rect = { x: next(Math.max(1, area.w - w)), y: next(Math.max(1, area.h - h)), w, h };
        if (widgets.every((other) => !overlaps(spot, other))) widgets.push(widget(`w${i}`, spot.x, spot.y, w, h));
      }
      const room = { w: 800 + next(3000), h: 500 + next(1600) };
      const { zoom, widgets: placed } = resolve({ area, widgets }, room);
      for (const [i, a] of placed.entries()) {
        // One pixel for rounding.
        expect(a.x).toBeGreaterThanOrEqual(0);
        expect(a.y).toBeGreaterThanOrEqual(0);
        expect((a.x + a.w) * zoom).toBeLessThanOrEqual(room.w + 1);
        expect((a.y + a.h) * zoom).toBeLessThanOrEqual(room.h + 1);
        for (const b of placed.slice(i + 1)) expect(overlaps({ ...a, w: a.w - 1, h: a.h - 1 }, b)).toBe(false);
      }
    }
  });

  it("keeps a column together, at the edge it starts from", () => {
    const column = layout(1536, 816, widget("note", 24, 24, 290, 272), widget("todo", 24, 312, 300, 380), widget("clock", 1260, 500, 252, 130), widget("player", 1042, 646, 470, 146));
    const { widgets } = resolve(column, { w: 1920, h: 1032 });
    // The one on top keeps to the top, and the next, although it stands in the middle, to it.
    expect(widgets.slice(0, 2).map((w) => [w.x, w.y])).toEqual([[24, 24], [24, 312]]);
    expect(widgets.slice(2).map((w) => w.y)).toEqual([500 + 216, 646 + 216]);
    // A card in that column grows downwards, not out of its middle.
    expect(roomFor(column.widgets[1]!, column.widgets, column.area)).toMatchObject({ grow: "start" });
    expect(resized(column.widgets[1]!, { w: 300, h: 300 }, [column.widgets[0]!], column.area)).toMatchObject({ x: 24, y: 312 });
  });

  it("comes back where it was when the old screen does", () => {
    const small = { w: 1280, h: 672 };
    const there = rebase(corners, small);
    const back = resolve(there, small).widgets;
    expect(back.map(({ x, y }) => [x, y])).toEqual(there.widgets.map(({ x, y }) => [x, y]));
    // Not changed there, the first layout is still the one that is kept.
    expect(resolve(corners, { w: 1600, h: 860 }).widgets[1]).toMatchObject({ x: 1276, y: 676 });
  });
});

describe("dragging", () => {
  const area = { w: 1600, h: 860 };
  const other: Rect = { x: 400, y: 200, w: 300, h: 200 };

  it("pulls to the margins and the middle, and shows the line", () => {
    const near = snap({ x: 29, y: 500, w: 200, h: 100 }, [], area);
    expect(near.x).toBe(MARGIN);
    expect(near.guides).toContainEqual({ axis: "x", at: MARGIN, from: 0, to: area.h });
    expect(snap({ x: 704, y: 500, w: 200, h: 100 }, [], area).x).toBe(700);
  });

  it("lines up with the others and keeps the gap to them", () => {
    const beside = snap({ x: 712, y: 205, w: 200, h: 100 }, [other], area);
    expect([beside.x, beside.y]).toEqual([700 + GAP, 200]);
    expect(beside.guides).toHaveLength(2);
    const line = beside.guides.find((g) => g.axis === "y")!;
    expect([line.from, line.to]).toEqual([400, 916]);
  });

  it("falls onto the grid elsewhere, or exactly where it is with Alt", () => {
    expect(snap({ x: 1001, y: 611, w: 200, h: 100 }, [], area)).toEqual({ x: 1000, y: 608, guides: [] });
    expect(snap({ x: 1001, y: 611, w: 200, h: 100 }, [], area, true)).toEqual({ x: 1001, y: 611, guides: [] });
  });

  it("stays on the screen", () => {
    expect(snap({ x: -80, y: 2000, w: 200, h: 100 }, [], area)).toMatchObject({ x: 0, y: 760 });
    expect(inside({ x: 1590, y: -5, w: 200, h: 100 }, area)).toMatchObject({ x: 1400, y: 0 });
  });

  it("moves beside a widget it was dropped on, to the nearest free place", () => {
    const placed = settle({ x: 640, y: 240, w: 200, h: 100 }, [other], area)!;
    expect(placed).toMatchObject({ x: 716, y: 240 });
    expect(settle({ x: 900, y: 240, w: 200, h: 100 }, [other], area)).toMatchObject({ x: 900, y: 240 });
  });

  it("says so when there is no room at all", () => {
    expect(settle({ x: 0, y: 0, w: 300, h: 300 }, [{ x: 0, y: 0, w: 400, h: 400 }], { w: 400, h: 400 })).toBeNull();
    expect(findSpace({ w: 300, h: 300 }, [{ x: 0, y: 0, w: 400, h: 400 }], { w: 400, h: 400 })).toBeNull();
  });
});

describe("adding and resizing", () => {
  const area = { w: 1600, h: 860 };

  it("starts at the top right and goes on below, then to the left", () => {
    const placed: Rect[] = [];
    for (let i = 0; i < 4; i++) placed.push(findSpace({ w: 300, h: 360 }, placed, area)!);
    expect(placed.map((r) => [r.x, r.y])).toEqual([
      [1276, 24],
      [1276, 400],
      [1276 - 316, 24],
      [1276 - 316, 400],
    ]);
  });

  it("keeps the corner it stands by when its size changes", () => {
    expect(resized({ x: 1276, y: 676, w: 300, h: 160 }, { w: 400, h: 220 }, [], area)).toEqual({ x: 1176, y: 616, w: 400, h: 220 });
    expect(resized({ x: 24, y: 24, w: 300, h: 160 }, { w: 400, h: 220 }, [], area)).toEqual({ x: 24, y: 24, w: 400, h: 220 });
  });

  it("knows which third it is in", () => {
    expect(anchorOf(24, 300, 1600)).toBe("start");
    expect(anchorOf(650, 300, 1600)).toBe("center");
    expect(anchorOf(1276, 300, 1600)).toBe("end");
  });

  it("lets a card grow up to the next widget, upwards at the bottom", () => {
    const top: Rect = { x: 24, y: 24, w: 300, h: 200 };
    const next: Rect = { x: 100, y: 500, w: 300, h: 100 };
    expect(roomFor(top, [top, next], area)).toEqual({ grow: "start", height: 500 - GAP / 2 - 24 });
    const bottom: Rect = { x: 24, y: 636, w: 300, h: 200 };
    expect(roomFor(bottom, [next], area)).toEqual({ grow: "end", height: 836 - 608 });
    // Never less than it has.
    expect(roomFor(top, [{ x: 24, y: 225, w: 300, h: 50 }], area).height).toBe(200);
  });
});
