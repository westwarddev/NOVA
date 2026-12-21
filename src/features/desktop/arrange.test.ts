import { describe, expect, it } from "vitest";
import { addWidget, configWidget, current, liveRect, moveWidget, nudgeWidget, placeText, removeWidget, sizeNear, sizeWidget, styleWidget } from "./arrange";
import { ARRANGEMENTS } from "./arrangements";
import { boxOf, CARD_WIDGETS, DESKTOP_KINDS, desktopKind, findDesktopKinds, newDesktopId } from "./catalog";
import { MARGIN, overlaps, resolve } from "./layout";
import { type DesktopLayout, EMPTY_LAYOUT } from "./types";

const room = { w: 1536, h: 816 };
const add = (layout: DesktopLayout, kind: string, change = {}) => addWidget(layout, kind, change)!;

describe("the desktop's widgets", () => {
  it("come with the dock's whole catalogue and some made for the wall", () => {
    expect(CARD_WIDGETS.length).toBeGreaterThanOrEqual(69);
    expect(DESKTOP_KINDS.filter((k) => k.category === "wall").map((k) => k.kind)).toEqual(["wall-clock", "wall-day", "wall-month", "wall-playing", "wall-greeting"]);
    expect(new Set(DESKTOP_KINDS.map((k) => k.kind)).size).toBe(DESKTOP_KINDS.length);
    expect(desktopKind("clipboard")).toBeNull();
    expect(findDesktopKinds("wortuhr", null)[0]!.kind).toBe("wall-clock");
  });

  it("have ids Rust takes", () => {
    for (const { kind } of DESKTOP_KINDS) expect(newDesktopId(kind)).toMatch(/^[A-Za-z0-9_-]{3,40}$/);
  });
});

describe("ready-made desktops", () => {
  it.each(ARRANGEMENTS.map((a) => [a.name, a] as const))("%s fits every screen without overlaps", (_, arrangement) => {
    const layout = arrangement.build();
    expect(layout.widgets.length).toBeGreaterThan(0);
    for (const size of [room, { w: 1280, h: 672 }, { w: 1920, h: 1032 }, { w: 2560, h: 1392 }, { w: 3440, h: 1392 }, { w: 1080, h: 1872 }]) {
      const { widgets, area } = resolve(layout, size);
      for (const [i, widget] of widgets.entries()) {
        expect(desktopKind(widget.kind)).not.toBeNull();
        expect(widget.x).toBeGreaterThanOrEqual(0);
        expect(widget.y).toBeGreaterThanOrEqual(0);
        expect(widget.x + widget.w).toBeLessThanOrEqual(area.w + 1);
        expect(widget.y + widget.h).toBeLessThanOrEqual(area.h + 1);
        for (const other of widgets.slice(i + 1)) expect(overlaps(widget, other)).toBe(false);
        // The Island's place, in the middle of the top edge, stays free.
        expect(overlaps(widget, { x: area.w / 2 - 190, y: 0, w: 380, h: 60 })).toBe(false);
      }
    }
  });
});

describe("arranging", () => {
  it("puts a new widget into the first free place, each card once", () => {
    const one = add(EMPTY_LAYOUT, "wall-month");
    const month = one.layout.widgets[0]!;
    expect([month.x + month.w, month.y]).toEqual([room.w - MARGIN, MARGIN]);
    const two = add(one.layout, "note");
    expect(overlaps(two.layout.widgets[1]!, month)).toBe(false);
    expect(addWidget(two.layout, "note")).toBeNull();
    // A second clock is fine: another face, another corner.
    expect(addWidget(add(two.layout, "wall-clock").layout, "wall-clock")).not.toBeNull();
  });

  it("takes a smaller size when only that fits, and says when nothing does", () => {
    const small = { area: { w: 420, h: 300 }, widgets: [] };
    expect(add(small, "wall-clock", { size: "xl" }).layout.widgets[0]!.size).toBe("m");
    expect(addWidget({ area: { w: 120, h: 80 }, widgets: [] }, "wall-month")).toBeNull();
  });

  it("moves, and steps with the arrow keys up to a neighbour", () => {
    const { layout, id } = add(EMPTY_LAYOUT, "wall-month");
    const moved = moveWidget(layout, id, 100, 120)!;
    expect(moved.widgets[0]).toMatchObject({ x: 100, y: 120 });
    expect(nudgeWidget(moved, id, 8, 0)!.widgets[0]).toMatchObject({ x: 108, y: 120 });
    expect(nudgeWidget(moveWidget(layout, id, 0, 0)!, id, -8, 0)).toBeNull();
    const blocked = { ...moved, widgets: [...moved.widgets, { ...moved.widgets[0]!, id: "d-x", x: 100 + moved.widgets[0]!.w, y: 120 }] };
    expect(nudgeWidget(blocked, id, 8, 0)).toBeNull();
  });

  it("changes size, style and settings, and the room they need", () => {
    const { layout, id } = add(EMPTY_LAYOUT, "wall-clock");
    const large = sizeWidget(layout, id, "l", {})!.widgets[0]!;
    expect(large.w).toBe(boxOf({ kind: "wall-clock", size: "l", config: {} }).w);
    expect(large.x + large.w).toBe(room.w - MARGIN);
    const ring = configWidget(layout, id, { face: "ring" }, {})!.widgets[0]!;
    expect([ring.w, ring.h]).toEqual([320, 320]);
    expect(configWidget(configWidget(layout, id, { _accent: "#ff0000" }, {})!, id, { _accent: null }, {})!.widgets[0]!.config).toEqual({});
    expect(styleWidget(layout, id, "kiln").widgets[0]!.style).toBe("kiln");
    expect(removeWidget(layout, id).widgets).toEqual([]);
    expect(sizeNear(layout.widgets[0]!, 900)).toBe("xl");
    expect(sizeNear(layout.widgets[0]!, 60)).toBe("s");
  });

  it("lets a card be as tall as it is, from the edge it stands by", () => {
    const { layout, id } = add(EMPTY_LAYOUT, "note");
    const low = moveWidget(layout, id, 24, 816 - 24 - 250)!.widgets[0]!;
    expect(liveRect(low, [], room, { [id]: 180 })).toMatchObject({ y: 816 - 24 - 180, h: 180 });
    expect(liveRect(low, [], room, { [id]: 2000 }).h).toBeLessThanOrEqual(816);
    // Changed further, it is kept as it really is.
    expect(current({ ...layout, widgets: [low] }, room, { [id]: 180 }).widgets[0]).toMatchObject({ y: 612, h: 180 });
  });

  it("says where a widget is", () => {
    expect(placeText({ x: 1200, y: 24, w: 300, h: 100 }, room)).toBe("Oben rechts");
    expect(placeText({ x: 620, y: 700, w: 300, h: 100 }, room)).toBe("Unten in der Mitte");
    expect(placeText({ x: 620, y: 350, w: 300, h: 100 }, room)).toBe("In der Mitte");
    expect(placeText({ x: 24, y: 350, w: 300, h: 100 }, room)).toBe("Mitte links");
  });
});
