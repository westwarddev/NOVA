import { beforeEach, describe, expect, it, vi } from "vitest";
import * as native from "@/lib/native";
import { islandDown } from "./down";
import { DEFAULT_ISLAND_PREFS, type IslandPrefs } from "./types";

describe("the island's page is down", () => {
  let prefs: IslandPrefs;
  let call: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    prefs = { ...DEFAULT_ISLAND_PREFS };
    call = vi.spyOn(native, "callNative").mockImplementation(async (command: string) => (command === "island_ready" ? { prefs, calls: [] } : null) as never);
  });

  const line = () => {
    const element = document.createElement("div");
    element.style.left = "50%";
    element.getBoundingClientRect = () => ({ width: 300, height: 45 }) as DOMRect;
    return element;
  };

  it("puts its line where the island is, and lets clicks reach it", async () => {
    const center = line();
    await islandDown(center);
    expect(center.style.left).toBe("50%");
    expect(call).toHaveBeenLastCalledWith("island_resize", { width: 300, height: 45 });
    prefs = { ...prefs, anchor: "right", look: { ...prefs.look, scale: 125 } };
    const right = line();
    await islandDown(right);
    expect([right.style.left, right.style.right]).toEqual(["auto", "10px"]);
    expect(call).toHaveBeenLastCalledWith("island_resize", { width: 240, height: 36 });
  });

  it("says so too where the island is switched off and NOVA was called", async () => {
    await islandDown(line());
    expect(call).not.toHaveBeenCalledWith("island_shown", expect.anything());
    prefs = { ...prefs, enabled: false };
    await islandDown(line());
    expect(call).toHaveBeenLastCalledWith("island_shown", { shown: true });
  });

  it("has nothing to do without a line", async () => {
    await islandDown(null);
    expect(call).not.toHaveBeenCalled();
  });
});
