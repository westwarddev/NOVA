import { describe, expect, it } from "vitest";
import { UI_FONTS } from "@/design/backdrop";
import { DESIGN_PRESETS } from "@/design/design";
import { frameTheme } from "./frameTheme";

const look = (id: string, changes: object = {}) => ({ ...DESIGN_PRESETS.find((preset) => preset.id === id)!.design.window, motion: "full" as const, ...changes });

describe("the design a plugin's frame gets", () => {
  it("is finished style values and nothing else: no picture, no wallpaper, no setting", () => {
    const image = "C:\\Users\\someone\\Pictures\\private.jpg";
    const theme = frameTheme(look("nova2", { backdropImage: image, backdropGradient: null }));
    expect(Object.keys(theme).sort()).toEqual(
      ["accent", "accentSecondary", "accentStrong", "accentText", "font", "glow", "onAccent", "radiusChip", "radiusControl", "radiusWidget", "reducedMotion", "soft", "surface", "surfaceStrong"].sort(),
    );
    expect(JSON.stringify(theme)).not.toContain("private");
  });

  it("follows the design: accent, glass, corners and font", () => {
    const nova = frameTheme(look("nova2"));
    const kiln = frameTheme(look("kiln"));
    expect(nova.accent.toLowerCase()).toBe("#8fb6ff");
    expect(kiln.accent.toLowerCase()).toBe("#ff9a5c");
    expect(nova.surface).toContain("#46525a");
    expect(kiln.surface).toContain("#120d0b");
    expect([nova.radiusWidget, nova.radiusControl, nova.radiusChip]).toEqual([27, 13, 10]);
    expect(kiln.radiusWidget).toBe(22);
    expect(nova.font).toBe(UI_FONTS.inter.stack);
  });

  it("is opaque without transparency effects", () => {
    const theme = frameTheme(look("nova2", { transparency: false }));
    expect([theme.surface, theme.surfaceStrong]).toEqual(["#151a28", "#1a2031"]);
  });

  it("has thicker glass over the user's own picture, which a frame can't blur", () => {
    const plain = frameTheme(look("nova2"));
    const photo = frameTheme(look("nova2", { backdropGradient: null, backdropImage: "picture.jpg" }));
    expect(plain.surface).toContain("54%");
    expect(photo.surface).toContain("80%");
  });

  it("says when motion is reduced", () => {
    expect(frameTheme(look("nova2")).reducedMotion).toBe(false);
    expect(frameTheme(look("nova2", { motion: "reduced" })).reducedMotion).toBe(true);
  });
});
