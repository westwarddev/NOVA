// NOVA Live's state in every window: what Rust sends is made safe, a level alone renders
// nothing, a new action is told from an old one, and the commands are the contract's.

import { beforeEach, describe, expect, it, vi } from "vitest";

const handlers = new Map<string, (event: { payload: unknown }) => void>();
const unlisten = vi.fn();
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler);
    return unlisten;
  }),
}));
vi.mock("@/lib/native", () => ({ callNative: vi.fn(), isDesktop: () => true }));

const native = await import("@/lib/native");
const { cleanLive, freshDid, LIVE_EVENT, LIVE_OFF, liveStatus, startLive, stopLive, useLive, watchLive } = await import("./live");
const callNative = vi.mocked(native.callNative);

const { level: _level, ...OFF } = LIVE_OFF;
const on = (patch: Partial<typeof LIVE_OFF> = {}) => ({ ...LIVE_OFF, on: true, phase: "listening" as const, since: 1000, ...patch });

beforeEach(() => {
  handlers.clear();
  callNative.mockReset();
  unlisten.mockClear();
  useLive.setState({ view: OFF, level: 0, didAt: null, handedAt: null });
});

describe("what Rust sends", () => {
  it("is taken as it is when it is sound", () => {
    const state = on({ phase: "hearing", heard: "Öffne Pin", final: false, level: 0.4 });
    expect(cleanLive(state)).toEqual(state);
  });

  it("is made safe when it isn't", () => {
    expect(cleanLive(null)).toEqual(LIVE_OFF);
    expect(cleanLive({ on: "yes", phase: "doing", level: 3 })).toMatchObject({ on: false, phase: "off", level: 0 });
    // On is never "off", an unknown phase is plain listening, the level stays within 0–1.
    expect(cleanLive({ on: true, phase: "off", level: 7 })).toMatchObject({ phase: "listening", level: 1 });
    expect(cleanLive({ on: true, phase: "dancing", level: -2 })).toMatchObject({ phase: "listening", level: 0 });
    expect(cleanLive({ on: true, heard: "  Öffne \n Pinterest ", did: "  ", problem: 4, since: "x" })).toMatchObject({ heard: "Öffne Pinterest", did: null, problem: null, since: null, final: true });
    // Older states don't say it, and nothing is written down once Live is off.
    expect(cleanLive({ on: true, dictating: true }).dictating).toBe(true);
    expect(cleanLive({ on: false, dictating: true }).dictating).toBe(false);
    // Why Live stopped stays worth saying after it has stopped.
    expect(cleanLive({ on: false, problem: "Das Mikrofon ist nicht mehr da." }).problem).toBe("Das Mikrofon ist nicht mehr da.");
  });
});

describe("a new action", () => {
  it("is a new `did`, or the same one again after a command ran", () => {
    const { level: _l, ...before } = on({ did: "Runter" });
    expect(freshDid(before, { ...before, did: "Pinterest geöffnet" })).toBe(true);
    expect(freshDid(before, before)).toBe(false);
    expect(freshDid({ ...before, phase: "doing" }, before)).toBe(true);
    expect(freshDid({ ...before, phase: "hearing" }, before)).toBe(false);
    expect(freshDid(before, { ...before, did: null })).toBe(false);
    expect(freshDid(before, { ...before, on: false, did: "Neuer Tab" })).toBe(false);
  });

  it("is noted with its time; a level alone changes nothing that renders", () => {
    const { apply } = useLive.getState();
    apply(on({ phase: "hearing", heard: "Neuer", final: false }), 10);
    const view = useLive.getState().view;
    apply(on({ phase: "hearing", heard: "Neuer", final: false, level: 0.7 }), 20);
    expect(useLive.getState().view).toBe(view);
    expect(useLive.getState().level).toBe(0.7);
    apply(on({ phase: "doing", heard: "Neuer Tab", did: "Neuer Tab" }), 30);
    expect(useLive.getState().didAt).toBe(30);
    apply(on({ heard: "Neuer Tab", did: "Neuer Tab" }), 40);
    expect(useLive.getState().didAt).toBe(40);
    // Words of the next phrase don't make the old action new.
    apply(on({ phase: "hearing", heard: "Lau", final: false, did: "Neuer Tab" }), 50);
    expect(useLive.getState().didAt).toBe(40);
    apply(LIVE_OFF, 60);
    expect(useLive.getState()).toMatchObject({ view: OFF, didAt: null });
  });

  it("can also be that something didn't work, the same twice in a row too", () => {
    const { apply } = useLive.getState();
    const problem = "Der Cursor steht in keinem Textfeld.";
    apply(on({ phase: "doing", heard: "Tippe Hallo", did: "Neuer Tab" }), 10);
    apply(on({ heard: "Tippe Hallo", problem }), 20);
    expect(useLive.getState().didAt).toBe(20);
    apply(on({ phase: "hearing", heard: "Tippe", final: false, problem }), 30);
    expect(useLive.getState().didAt).toBe(20);
    apply(on({ phase: "doing", heard: "Tippe Hallo", problem }), 40);
    apply(on({ heard: "Tippe Hallo", problem }), 50);
    expect(useLive.getState().didAt).toBe(50);
  });

  it("notes when a phrase went to NOVA AI, also though Rust listens on at once", () => {
    const { apply } = useLive.getState();
    apply(on({ phase: "thinking", heard: "Zeichne ein Haus" }), 10);
    apply(on({ heard: "Zeichne ein Haus" }), 11);
    expect(useLive.getState().handedAt).toBe(10);
    apply(on({ phase: "hearing", heard: "Lau", final: false }), 30);
    expect(useLive.getState().handedAt).toBe(10);
    apply(LIVE_OFF, 40);
    expect(useLive.getState().handedAt).toBeNull();
  });
});

describe("the commands", () => {
  it("are the contract's, and their answer is what every window shows", async () => {
    callNative.mockResolvedValueOnce(on({ phase: "starting" }));
    await expect(startLive()).resolves.toMatchObject({ on: true, phase: "starting" });
    expect(callNative).toHaveBeenLastCalledWith("nova_live_start");
    expect(useLive.getState().view.phase).toBe("starting");
    callNative.mockResolvedValueOnce(LIVE_OFF);
    await stopLive();
    expect(callNative).toHaveBeenLastCalledWith("nova_live_stop");
    expect(useLive.getState().view.on).toBe(false);
    callNative.mockResolvedValueOnce(on());
    await liveStatus();
    expect(callNative).toHaveBeenLastCalledWith("nova_live_status");
  });

  it("pass Rust's reason on when Live can't start", async () => {
    callNative.mockRejectedValueOnce(new Error("Für NOVA Live fehlt das Offline-Gehör."));
    await expect(startLive()).rejects.toThrow("Offline-Gehör");
    expect(useLive.getState().view.on).toBe(false);
  });
});

describe("watching", () => {
  const settle = async () => {
    for (let i = 0; i < 5; i++) await Promise.resolve();
  };

  it("asks once how things stand, then follows Rust's event, with one subscription however many watch", async () => {
    callNative.mockResolvedValue(on({ heard: "Lauter" }));
    const first = watchLive();
    const second = watchLive();
    await settle();
    expect(callNative).toHaveBeenCalledTimes(1);
    expect(callNative).toHaveBeenCalledWith("nova_live_status");
    expect(useLive.getState().view.heard).toBe("Lauter");
    handlers.get(LIVE_EVENT)?.({ payload: on({ phase: "hearing", heard: "Lei", final: false }) });
    expect(useLive.getState().view).toMatchObject({ phase: "hearing", heard: "Lei", final: false });
    first();
    expect(unlisten).not.toHaveBeenCalled();
    second();
    await settle();
    expect(unlisten).toHaveBeenCalledOnce();
  });

  it("keeps an event that came before the answer to the question asked earlier", async () => {
    let answer: (value: unknown) => void = () => {};
    callNative.mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
    const stop = watchLive();
    await settle();
    handlers.get(LIVE_EVENT)?.({ payload: on({ did: "Neuer Tab" }) });
    answer(LIVE_OFF);
    await settle();
    expect(useLive.getState().view).toMatchObject({ on: true, did: "Neuer Tab" });
    stop();
  });
});
