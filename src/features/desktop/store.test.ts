import { beforeEach, describe, expect, it, vi } from "vitest";
import { makeDesktopWidget } from "./catalog";
import { arrange, editDesktop, forgetDesktop, layoutOf, reload, step, switchDesktop, useDesktopLayer } from "./store";
import type { DesktopLayout, DesktopStatus } from "./types";

const native = vi.hoisted(() => ({ desktop: false, call: vi.fn() }));
vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), isDesktop: () => native.desktop, callNative: native.call }));
vi.mock("@/features/notifications/store", () => ({ notifyError: vi.fn() }));

const layout = (...kinds: string[]): DesktopLayout => ({ area: { w: 1536, h: 816 }, widgets: kinds.map((kind, i) => makeDesktopWidget(kind, { x: 24, y: 24 + i * 200, w: 300, h: 150 })) });
const kinds = () => layoutOf(useDesktopLayer.getState().status, "main").widgets.map((w) => w.kind);

beforeEach(() => {
  native.desktop = false;
  native.call.mockReset();
  forgetDesktop();
});

describe("what is on the desktop", () => {
  it("is off and empty at first", async () => {
    await reload();
    const { status, ready } = useDesktopLayer.getState();
    expect(ready).toBe(true);
    expect(status.prefs.enabled).toBe(false);
    expect(kinds()).toEqual([]);
  });

  it("goes back and forth in the preview too", async () => {
    await arrange("main", layout("wall-clock"));
    await arrange("main", layout("wall-clock", "note"));
    await step(true);
    expect(kinds()).toEqual(["wall-clock"]);
    await step(true);
    expect(kinds()).toEqual([]);
    expect(useDesktopLayer.getState().status.canUndo).toBe(false);
    await step(false);
    expect(kinds()).toEqual(["wall-clock"]);
    await switchDesktop(true);
    expect(useDesktopLayer.getState().status.mode).toBe("on");
  });

  it("shows a change at once, and an older answer doesn't take a newer one back", async () => {
    native.desktop = true;
    const answers: ((status: DesktopStatus) => void)[] = [];
    native.call.mockImplementation(() => new Promise((done) => answers.push(done)));
    const start = useDesktopLayer.getState().status;
    const first = arrange("main", layout("wall-clock"));
    const second = arrange("main", layout("wall-clock", "note"));
    expect(kinds()).toEqual(["wall-clock", "note"]);
    // The second waits for the first, or Rust might keep them in the wrong order.
    await vi.waitFor(() => expect(answers).toHaveLength(1));
    expect(native.call).toHaveBeenCalledTimes(1);
    // The answer to the first knows nothing of the second.
    answers[0]!({ ...start, prefs: { ...start.prefs, displays: { main: layout("wall-clock") } } });
    await first;
    expect(kinds()).toEqual(["wall-clock", "note"]);
    const both: DesktopStatus = { ...start, prefs: { ...start.prefs, displays: { main: layout("wall-clock", "note") } }, canUndo: true };
    await vi.waitFor(() => expect(answers).toHaveLength(2));
    answers[1]!(both);
    await second;
    // Once all are in, what Rust has is read.
    await vi.waitFor(() => expect(native.call).toHaveBeenLastCalledWith("desktop_layer_status"));
    answers[2]!(both);
    await vi.waitFor(() => expect(useDesktopLayer.getState().status).toBe(both));
  });

  it("takes back what could not be kept, and says so", async () => {
    native.desktop = true;
    const { notifyError } = await import("@/features/notifications/store");
    const start = useDesktopLayer.getState().status;
    native.call.mockImplementation((command: string) => (command === "desktop_layer_status" ? Promise.resolve(start) : Promise.reject(new Error("nein"))));
    expect(await editDesktop("main")).toBe(false);
    expect(await arrange("main", layout("note"))).toBe(false);
    expect(notifyError).toHaveBeenCalledTimes(2);
    await vi.waitFor(() => expect(kinds()).toEqual([]));
  });
});
