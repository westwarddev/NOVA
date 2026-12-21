import { describe, expect, it } from "vitest";
import { bestCut, deskOf } from "./cut";
import { DEFAULT_TILE, type DeskIcon, type DeskScan, outcomeText, partOf, planState, sameTile, withColour } from "./icons";

const icon = (id: string, kind: DeskIcon["kind"] = "own", more: Partial<DeskIcon> = {}): DeskIcon => ({ id, name: id, kind, dressed: false, x: null, y: null, ...more });
const scan = (more: Partial<DeskScan> = {}): DeskScan => ({ screen: null, items: [], look: DEFAULT_TILE, skipped: [], auto: false, shared: false, applied: false, arrows: { state: "shown", pending: false }, folders: {}, ...more });

describe("which icons take part", () => {
  const items = [icon("a"), icon("b"), icon("bin", "system"), icon("all", "shared"), icon("folder", "folder"), icon("text", "other")];
  it("takes the user's own ones, and those of all accounts only when asked to", () => {
    expect(partOf(items, ["b"], false).map((i) => i.id)).toEqual(["a", "bin"]);
    expect(partOf(items, ["b"], true).map((i) => i.id)).toEqual(["a", "bin", "all"]);
  });

  it("knows what there is to do", () => {
    const plan = { look: DEFAULT_TILE, skipped: [], shared: false };
    expect(planState(scan({ items }), plan)).toBe("new");
    const applied = scan({ items: items.map((i) => ({ ...i, dressed: i.kind === "own" || i.kind === "system" })), applied: true });
    expect(planState(applied, plan)).toBe("done");
    expect(planState(applied, { ...plan, look: { ...DEFAULT_TILE, corners: 10 } })).toBe("change");
    expect(planState(applied, { ...plan, shared: true })).toBe("change");
    expect(planState(applied, { ...plan, skipped: ["a"] })).toBe("change");
    // An icon that was switched off and is gone by now is no change.
    expect(planState(applied, { ...plan, skipped: ["gone"] })).toBe("done");
    expect(planState({ ...applied, items: [...applied.items, icon("new")] }, plan)).toBe("rest");
  });
});

describe("the colour in the glass", () => {
  it("follows NOVA's accent or the wallpaper, and only counts where it shows", () => {
    expect(withColour({ ...DEFAULT_TILE, tint: "accent" }, "#FF8800", "#112233").color).toBe("#ff8800");
    expect(withColour({ ...DEFAULT_TILE, tint: "wallpaper" }, "#ff8800", "#112233").color).toBe("#112233");
    expect(withColour({ ...DEFAULT_TILE, tint: "wallpaper" }, "#ff8800", null).color).toBe("#ff8800");
    expect(withColour(DEFAULT_TILE, "#ff8800", null)).toBe(DEFAULT_TILE);
    expect(sameTile(DEFAULT_TILE, { ...DEFAULT_TILE, color: "#000000" })).toBe(true);
    expect(sameTile({ ...DEFAULT_TILE, tint: "accent" }, { ...DEFAULT_TILE, tint: "accent", color: "#000000" })).toBe(false);
    expect(sameTile({ ...DEFAULT_TILE, tint: "none" }, { ...DEFAULT_TILE, tint: "none", strength: 5 })).toBe(true);
  });
});

describe("how it went", () => {
  it("says it in a sentence", () => {
    const left = [{ name: "A", reason: "x" }, { name: "B", reason: "y" }];
    expect(outcomeText({ dressed: 23, back: 0, left, asked: null })).toBe("23 Icons angepasst, 2 übersprungen.");
    expect(outcomeText({ dressed: 0, back: 1, left: [], asked: null })).toBe("1 Icon wieder im Original.");
    expect(outcomeText({ dressed: 0, back: 0, left: [], asked: null })).toBe("Es gab nichts zu ändern.");
    expect(outcomeText({ dressed: 0, back: 0, left: [], asked: "cancelled" })).toMatch(/^Die Icons für alle Konten bleiben/);
  });
});

describe("the piece of desktop in the preview", () => {
  const screen = { width: 1920, height: 1080, icon: 48, scale: 1 };
  it("is where most icons are, whole ones, and never beyond the screen", () => {
    const alone = icon("alone", "own", { x: 1836, y: 2 });
    const many = [0, 1, 2].flatMap((c) => [0, 1].map((r) => icon(`${c}${r}`, "own", { x: 876 + c * 120, y: 102 + r * 100 })));
    const desk = deskOf({ screen, items: [alone, ...many] });
    const cut = bestCut(desk, 348, 220);
    for (const item of many) {
      expect(item.x!).toBeGreaterThan(cut.x);
      expect(item.x! + 48).toBeLessThan(cut.x + 348);
      expect(item.y!).toBeGreaterThan(cut.y);
      expect(item.y! + 48).toBeLessThan(cut.y + 220);
    }
    const corner = bestCut(deskOf({ screen, items: [alone] }), 348, 220);
    expect(corner).toEqual({ x: 1920 - 348, y: 0 });
    // A preview as large as the screen shows all of it.
    expect(bestCut(desk, 1920, 1080)).toEqual({ x: 0, y: 0 });
  });

  it("lines the icons up when Windows doesn't show them", () => {
    const desk = deskOf({ screen: null, items: [icon("a"), icon("b")] });
    expect(desk.items.map((i) => [i.x, i.y])).toEqual([[30, 8], [30, 112]]);
  });
});
