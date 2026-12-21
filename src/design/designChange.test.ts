import { describe, expect, it } from "vitest";
import { DEFAULT_DOCK_LOOK } from "@/features/dock/types";
import { accentOf, cornersOf, DESIGN_PRESETS, materialOf, sameDesign } from "./design";
import { applyDesignChange, describeDesign, DOCK_RULES, widgetChange } from "./designChange";

const START = DESIGN_PRESETS.find((p) => p.id === "nova2")!.design;

describe("a change in plain terms", () => {
  it("reaches every surface with the shared choices", () => {
    const next = applyDesignChange(START, { accent: "#FF8800", material: "black", corners: 70, motion: "minimal", background: { colors: ["#221100", "#000000"], style: "linear", angle: 90, dim: 10 } });
    expect(accentOf(next)).toBe("#ff8800");
    expect(materialOf(next)).toBe("black");
    expect(cornersOf(next)).toBe(70);
    expect(next.island.motion.style).toBe("minimal");
    expect(next.window.backdropGradient).toEqual({ colors: ["#221100", "#000000"], style: "linear", angle: 90, presetId: null });
    expect(next.window.backdropDim).toBe(10);
  });

  it("lets a wish for one surface have the last word", () => {
    const next = applyDesignChange(START, { dock: { material: "frost", iconSize: 34 }, corners: 100, material: "black", island: { theme: "white" } });
    expect(next.dock.material).toBe("frost");
    expect(next.dock.iconSize).toBe(34);
    expect(next.island.theme).toBe("white");
  });

  it("keeps values within the sliders and leaves out what it doesn't know", () => {
    const next = applyDesignChange(START, { corners: 9000, font: "papyrus", accent: "orange", dock: { iconSize: 500, form: "round", shadow: 3, hack: true }, island: { scale: -5, border: "thick" }, glass: { opacity: 0 }, background: { colors: ["red"] } });
    expect(cornersOf(next)).toBe(150);
    expect(next.dock.iconSize).toBe(56);
    expect(next.dock).not.toHaveProperty("hack");
    expect([next.dock.form, next.dock.shadow, next.island.look.border, next.window.uiFont]).toEqual([START.dock.form, START.dock.shadow, START.island.look.border, START.window.uiFont]);
    expect(next.island.look.scale).toBe(80);
    expect(next.window.glassOpacity).toBe(20);
    expect(next.window.backdropGradient).toEqual(START.window.backdropGradient);
    for (const nothing of [null, undefined, "dark", 3, [], {}]) expect(sameDesign(applyDesignChange(START, nothing), START)).toBe(true);
  });

  it("starts from a preset but keeps the dock where the user has it", () => {
    const mine = { ...START, dock: { ...START.dock, position: "left" as const, search: !START.dock.search } };
    const next = applyDesignChange(mine, { preset: "kiln", accent: "#ff0000" });
    expect(next.dock.position).toBe("left");
    expect(next.dock.search).toBe(mine.dock.search);
    expect(next.dock.indicator).toBe("glow");
    expect(accentOf(next)).toBe("#ff0000");
  });

  it("describes a design so that putting the description on changes nothing", () => {
    for (const preset of DESIGN_PRESETS) {
      const described = describeDesign(preset.design);
      const again = applyDesignChange(preset.design, { ...described, material: undefined });
      // A gradient from a preset loses only the note which preset it was.
      const plain = (design: typeof again) => ({ ...design, window: { ...design.window, backdropGradient: design.window.backdropGradient && { ...design.window.backdropGradient, presetId: null } } });
      expect(sameDesign(plain(again), plain(preset.design)), preset.id).toBe(true);
    }
  });

  it("knows every option of the dock, with limits that allow its defaults", () => {
    expect(Object.keys(DOCK_RULES).sort()).toEqual(Object.keys(DEFAULT_DOCK_LOOK).sort());
    expect(applyDesignChange(START, { dock: DEFAULT_DOCK_LOOK }).dock).toEqual(DEFAULT_DOCK_LOOK);
  });

  it("takes only widgets that exist, once each", () => {
    expect(widgetChange({ dockWidgets: { add: ["timer", "timer", "nope", 4], remove: "timer" } }, new Set(["timer", "note"]))).toEqual({ add: ["timer"], remove: [] });
    expect(widgetChange(null, new Set())).toEqual({ add: [], remove: [] });
  });
});
