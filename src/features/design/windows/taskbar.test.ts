import { describe, expect, it } from "vitest";
import { SAMPLE_DOCK_APPS } from "@/features/dock/sampleApps";
import { changesTo, colourOf, lookOf, looksFor, TASKBAR_LOOKS, togetherWith, WINDOWS_DEFAULTS, withColour } from "./taskbar";
import { fittingApps } from "./TaskbarMini";

const look = (id: string) => TASKBAR_LOOKS.find((one) => one.id === id)!;

describe("Windows' taskbar: what is changed", () => {
  it("sends only what differs and can be set", () => {
    const state = { values: WINDOWS_DEFAULTS, locked: { size: "notYet" } as const };
    expect(changesTo(state, look("bare").values)).toEqual({ search: "hidden", taskView: false, badges: false });
    expect(changesTo(state, look("windows").values)).toEqual({});
  });

  it("knows the look the taskbar wears, also where a part of it is locked", () => {
    expect(lookOf({ values: WINDOWS_DEFAULTS, locked: {} })?.id).toBe("windows");
    for (const one of TASKBAR_LOOKS) expect(lookOf({ values: { ...WINDOWS_DEFAULTS, ...one.values }, locked: {} })?.id).toBe(one.id);
    expect(lookOf({ values: { ...WINDOWS_DEFAULTS, ...look("bare").values, size: "normal" }, locked: { size: "notYet" } })?.id).toBe("bare");
    expect(lookOf({ values: { ...WINDOWS_DEFAULTS, seconds: true }, locked: {} })).toBeNull();
  });

  it("leaves out looks that live from something locked, and never touches the colour", () => {
    expect(looksFor({ position: "dock", autoHide: "dock" }).map((one) => one.id)).toEqual(["tidy", "classic", "bare", "windows"]);
    for (const one of TASKBAR_LOOKS) expect(Object.keys(one.values)).not.toEqual(expect.arrayContaining(["light"]));
  });

  it("keeps hiding and the side apart, as Windows does", () => {
    const hiding = { ...WINDOWS_DEFAULTS, autoHide: true };
    expect(togetherWith(hiding, { position: "left" })).toEqual({ position: "left", autoHide: false });
    expect(togetherWith(hiding, { position: "bottom" })).toEqual({ position: "bottom" });
    expect(togetherWith({ ...WINDOWS_DEFAULTS, position: "top" }, { autoHide: true })).toEqual({ autoHide: true, position: "bottom" });
  });

  it("never asks for the accent colour on a light bar", () => {
    for (const colour of ["dark", "light", "accent"] as const) expect(colourOf(withColour(colour))).toBe(colour);
    expect(withColour("light").accent).toBe(false);
  });
});

describe("Windows' taskbar: the picture", () => {
  const many = Array.from({ length: 30 }, (_, index) => ({ ...SAMPLE_DOCK_APPS[0]!, id: `app-${index}`, running: index < 3 }));

  it("shows as many apps as fit, fewer with names", () => {
    const plain = fittingApps(WINDOWS_DEFAULTS, many).length;
    expect(plain).toBeGreaterThan(3);
    expect(plain).toBeLessThan(30);
    expect(fittingApps({ ...WINDOWS_DEFAULTS, labels: "show" }, many).length).toBeLessThan(plain);
    expect(fittingApps({ ...WINDOWS_DEFAULTS, search: "hidden", taskView: false }, many).length).toBeGreaterThan(plain);
    expect(fittingApps({ ...WINDOWS_DEFAULTS, position: "left" }, many).length).toBeGreaterThan(0);
  });
});
