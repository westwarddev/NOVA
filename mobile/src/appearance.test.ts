import { beforeEach, describe, expect, it, vi } from "vitest";
import { type Look, setLook, setVeil, showWanted, useAppearance } from "./appearance";
import { DEFAULT_CHOICE, PRESETS } from "./design/design";

const first: Look = { mode: "dark", choice: DEFAULT_CHOICE, pc: null };
const shown = () => useAppearance.getState().shown;
const aurora = PRESETS.find((preset) => preset.id === "aurora")!.facts;

describe("changing the look", () => {
  const veil = vi.fn();

  beforeEach(() => {
    veil.mockReset();
    setVeil(null);
    useAppearance.setState({ wanted: first, shown: first });
  });

  it("changes at once while nothing can soften it", () => {
    setLook({ mode: "light" });
    expect(shown().mode).toBe("light");
  });

  it("hands another design, brightness or PC design to the veil and waits for it", () => {
    setVeil(veil);
    for (const change of [{ choice: { ...DEFAULT_CHOICE, base: "kiln" as const } }, { mode: "light" as const }, { choice: DEFAULT_CHOICE }, { pc: aurora }]) {
      const before = shown();
      setLook(change);
      expect(shown()).toBe(before);
      showWanted();
      expect(shown()).toMatchObject(change);
    }
    expect(veil).toHaveBeenCalledTimes(4);
  });

  it("follows the finger for the user's own accent and corners", () => {
    setVeil(veil);
    setLook({ choice: { ...DEFAULT_CHOICE, accent: "#ff7eb3", corners: 80 } });
    expect(shown().choice.accent).toBe("#ff7eb3");
    expect(veil).not.toHaveBeenCalled();
  });

  it("keeps the PC's news to itself while another design is worn", () => {
    setVeil(veil);
    setLook({ choice: { ...DEFAULT_CHOICE, base: "kiln" } });
    showWanted();
    veil.mockReset();
    setLook({ pc: aurora });
    expect(veil).not.toHaveBeenCalled();
    expect(shown().pc).toEqual(aurora);
  });

  it("does nothing when nothing changed, and starts without a fade", () => {
    setVeil(veil);
    setLook({ choice: { ...DEFAULT_CHOICE } });
    expect(veil).not.toHaveBeenCalled();
    setLook({ choice: { ...DEFAULT_CHOICE, base: "aurora" }, pc: aurora }, "now");
    expect(shown().choice.base).toBe("aurora");
    expect(veil).not.toHaveBeenCalled();
  });
});
