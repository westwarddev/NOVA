import { describe, expect, it } from "vitest";
import { DEFAULT_DOCK_LOOK } from "@/features/dock/types";
import { DEFAULT_LOOK } from "@/features/island/types";
import { accentFollowsWallpaper, accentOf, cornersOf, DESIGN_PRESETS, materialOf, motionOf, type NovaDesign, presetOf, sameDesign, surprise, wearDesign, withAccent, withCorners, withMaterial, withMotion, withWallpaperAccent } from "./design";

const NOVA2: NovaDesign = DESIGN_PRESETS.find((p) => p.id === "nova2")!.design;

/** Numbers that repeat, for a surprise that is the same every run. */
function seeded(values: number[]) {
  let i = 0;
  return () => values[i++ % values.length]!;
}

describe("one design for every surface", () => {
  it("puts on a design's look but leaves the dock where and as the user has it", () => {
    const graphit = DESIGN_PRESETS.find((p) => p.id === "graphit")!.design;
    const mine = { ...DESIGN_PRESETS[0]!.design, dock: { ...DEFAULT_DOCK_LOOK, position: "left" as const, weather: true, seconds: true } };
    const worn = wearDesign(mine, graphit);
    expect(worn.dock).toMatchObject({ material: "black", form: "edge", position: "left", weather: true, seconds: true });
    // Still recognised as that preset, the setup aside; and keys in another order are the same design.
    expect(presetOf(worn)?.id).toBe("graphit");
    const shuffled = { ...worn, dock: Object.fromEntries(Object.entries(worn.dock).reverse()) as typeof worn.dock };
    expect(sameDesign(shuffled, worn)).toBe(true);
    // A look saved before the workshop lacks its new options: they get their defaults.
    const old = { ...graphit, dock: { material: "glass" } as unknown as typeof graphit.dock };
    expect(wearDesign(graphit, old).dock).toMatchObject({ material: "glass", position: "bottom", opacity: 100 });
  });


  it("gives the accent to the window and lets island and dock follow it", () => {
    const design = withAccent({ ...NOVA2, island: { ...NOVA2.island, look: { ...DEFAULT_LOOK, accent: "#ff0000" } } }, "#7ef0d4");
    expect(accentOf(design)).toBe("#7ef0d4");
    expect(design.island.look.accent).toBeNull();
  });

  it("can let the accent follow the wallpaper, starting from the color it has", () => {
    const design = withWallpaperAccent(NOVA2, "#8fb6ff");
    expect(accentFollowsWallpaper(design)).toBe(true);
    expect(accentOf(design)).toBe("#8fb6ff");
    expect(accentFollowsWallpaper(withAccent(design, "#ffffff"))).toBe(false);
  });

  it("puts one material on all three, each as it can wear it", () => {
    const black = withMaterial(NOVA2, "black");
    expect([materialOf(black), black.island.theme, black.window.glassOpacity]).toEqual(["black", "black", 88]);
    const frost = withMaterial(NOVA2, "frost");
    expect([frost.dock.material, frost.island.theme]).toEqual(["frost", "glass"]);
    expect(frost.window.glassOpacity).toBeGreaterThan(NOVA2.window.glassOpacity);
  });

  it("rounds every corner together and keeps each within its limits", () => {
    const round = withCorners(NOVA2, 140);
    expect(cornersOf(round)).toBe(140);
    expect(round.island.look.radius).toBe(Math.min(30, Math.round((DEFAULT_LOOK.radius * 140) / 100)));
    expect(round.dock.radius).toBe(28);
    const extreme = withCorners(NOVA2, 400);
    expect([extreme.window.cornerScale, extreme.island.look.radius, extreme.dock.radius]).toEqual([150, 30, 30]);
  });

  it("moves calmer with less magnification on the dock", () => {
    expect(withMotion(NOVA2, "minimal").dock.magnify).toBe(0);
    expect(withMotion(NOVA2, "soft").dock.magnify).toBeLessThan(DEFAULT_DOCK_LOOK.magnify);
    expect(motionOf(withMotion(NOVA2, "soft"))).toBe("soft");
  });

  it("knows a preset again, and no longer once something changed", () => {
    for (const preset of DESIGN_PRESETS) expect(presetOf(preset.design)?.id).toBe(preset.id);
    expect(presetOf(withCorners(NOVA2, 95))).toBeNull();
    expect(new Set(DESIGN_PRESETS.map((p) => p.id)).size).toBe(DESIGN_PRESETS.length);
  });

  it("surprises with a design that holds together and isn't the same accent again", () => {
    const next = surprise(NOVA2, seeded([0.1, 0.7, 0.3, 0.9, 0.5, 0.2, 0.8]));
    expect(sameDesign(next, NOVA2)).toBe(false);
    expect(accentOf(next)).not.toBe(accentOf(NOVA2));
    expect(next.window.backdropGradient?.colors).toHaveLength(4);
    expect(next.window.cornerScale).toBeGreaterThanOrEqual(85);
    expect(next.window.cornerScale).toBeLessThanOrEqual(130);
    // The island follows the window's accent, the dock only sits on the edge in black.
    expect(next.island.look.accent).toBeNull();
    if (next.dock.form === "edge") expect(next.dock.material).toBe("black");
  });
});
