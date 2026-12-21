import { describe, expect, it } from "vitest";
import { approvalMode, approvalPatch } from "./approval";

describe("when NOVA asks", () => {
  it("reads the mode from the saved switches", () => {
    expect(approvalMode(null)).toBe("manual");
    expect(approvalMode({ autoMode: false, balanced: true })).toBe("balanced");
    expect(approvalMode({ autoMode: true, balanced: false })).toBe("auto");
  });

  it("returns from auto to how it was before", () => {
    expect(approvalPatch("auto")).toEqual({ autoMode: true });
    expect(approvalPatch("balanced")).toEqual({ autoMode: false, balanced: true });
    expect(approvalPatch("manual")).toEqual({ autoMode: false, balanced: false });
  });
});
