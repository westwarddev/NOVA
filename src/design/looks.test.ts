import { beforeEach, describe, expect, it } from "vitest";
import { buildCommands } from "@/features/command-palette/commands";
import { defaultSettings, useSettings } from "@/stores/settings";
import { sanitizeGradient } from "./backdrop";
import { isHexColor } from "./color";
import { currentLook, LOOKS } from "./looks";

describe("looks", () => {
  beforeEach(() => useSettings.setState(defaultSettings()));

  it("recognizes NOVA as shipped as the classic look", () => {
    expect(currentLook(useSettings.getState())).toBe("classic");
  });

  it("dresses NOVA in a whole design at once, and knows it afterwards", () => {
    const nebelglas = LOOKS.find((look) => look.id === "nebelglas");
    expect(nebelglas).toBeDefined();
    useSettings.setState(nebelglas!.settings);
    const now = useSettings.getState();
    expect(currentLook(now)).toBe("nebelglas");
    expect(now.accent).toEqual({ kind: "custom", color: "#9dc1ff" });
    expect(now.wallpaperBackdrop).toBe(false);
    expect(now.glassTint).toBe("#7d8a93");
  });

  it("tells every look apart from the others", () => {
    for (const look of LOOKS) {
      useSettings.setState(look.settings);
      expect(currentLook(useSettings.getState())).toBe(look.id);
    }
  });

  it("is no look anymore once something is changed by hand", () => {
    useSettings.setState(LOOKS.find((look) => look.id === "nebelglas")!.settings);
    useSettings.getState().setCornerScale(80);
    expect(currentLook(useSettings.getState())).toBeNull();
  });

  it("only uses values the settings accept when they are loaded again", () => {
    for (const { settings } of LOOKS) {
      if (settings.backdropGradient) expect(sanitizeGradient(settings.backdropGradient)).toEqual(settings.backdropGradient);
      if (settings.glassTint) expect(isHexColor(settings.glassTint)).toBe(true);
      expect(settings.glassOpacity).toBeGreaterThanOrEqual(20);
      expect(settings.glassOpacity).toBeLessThanOrEqual(90);
      expect(settings.cornerScale).toBeLessThanOrEqual(150);
      expect(settings.backdropDim).toBeLessThanOrEqual(85);
    }
  });

  it("can be put on by its name from the command palette", () => {
    const command = buildCommands().find((entry) => entry.id === "appearance.look.graphit");
    expect(command?.title).toBe("Look: Graphit");
    command?.run();
    expect(currentLook(useSettings.getState())).toBe("graphit");
  });

  it("keeps everything outside the appearance untouched", () => {
    useSettings.setState({ displayName: "Mia", titleBarClock: "time" });
    useSettings.setState(LOOKS.find((look) => look.id === "nova2")!.settings);
    expect(useSettings.getState().displayName).toBe("Mia");
    expect(useSettings.getState().titleBarClock).toBe("time");
  });
});
