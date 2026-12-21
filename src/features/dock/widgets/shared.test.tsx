import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { dropWidgetData, flushWidgetData, forgetWidgetData, mustGoOn, setWidgetHost, useWidgetData } from "./runtime";

const native = vi.hoisted(() => ({ call: vi.fn(), heard: null as null | ((event: { payload: unknown }) => void) }));
vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), isDesktop: () => true, callNative: native.call }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (event: string, heard: (event: { payload: unknown }) => void) => {
    if (event === "dock://widget-data") native.heard = heard;
    return () => {};
  }),
}));

const told = (id: string, value: unknown, from: string) => act(() => native.heard!({ payload: { id, value: JSON.stringify(value), from } }));
const written = () => native.call.mock.calls.filter(([, args]) => (args as { value: string | null }).value !== null).map(([, args]) => (args as { value: string }).value);

beforeEach(() => {
  forgetWidgetData();
  native.call.mockReset();
  native.call.mockResolvedValue(null);
  setWidgetHost("desktop");
});

describe("one widget in the dock and on the desktop", () => {
  it("shows what the other window wrote, and not its own words again", async () => {
    const { result } = renderHook(() => useWidgetData("note-1", "leer"));
    await waitFor(() => expect(native.heard).not.toBeNull());
    told("note-1", "aus dem Dock", "dock");
    expect(result.current[0]).toBe("aus dem Dock");
    act(() => result.current[1]("hier weiter"));
    told("note-1", "hier", "desktop");
    expect(result.current[0]).toBe("hier weiter");
    // Nothing was written back: two windows would answer each other forever.
    expect(written()).toEqual(['"hier weiter"']);
  });

  it("never takes away what is being typed here and not saved yet", async () => {
    const { result } = renderHook(() => useWidgetData("note-1", "", true, 400));
    act(() => result.current[1]("Milch, Brot"));
    told("note-1", "Milch", "dock");
    expect(result.current[0]).toBe("Milch, Brot");
    act(() => flushWidgetData());
    expect(written()).toEqual(['"Milch, Brot"']);
    // Saved: now the newest word counts again.
    told("note-1", "Milch, Brot, Käse", "dock");
    expect(result.current[0]).toBe("Milch, Brot, Käse");
  });

  it("saves the last words of a removed widget, and reads them again when it comes back", async () => {
    const first = renderHook(() => useWidgetData("note-1", "", true, 400));
    act(() => first.result.current[1]("Milch, Brot"));
    act(() => dropWidgetData(["note-1"]));
    expect(written()).toEqual(['"Milch, Brot"']);
    first.unmount();
    native.call.mockResolvedValue('"Milch, Brot"');
    const again = renderHook(() => useWidgetData("note-1", "", true, 400));
    await waitFor(() => expect(again.result.current[0]).toBe("Milch, Brot"));
  });

  it("shows what Rust hands a new widget from the last one of its kind", async () => {
    const { result } = renderHook(() => useWidgetData("note-2", "leer"));
    await waitFor(() => expect(native.heard).not.toBeNull());
    told("note-2", "von vorhin", "");
    expect(result.current[0]).toBe("von vorhin");
  });

  it("leaves widgets alone that don't show here", () => {
    const { result } = renderHook(() => useWidgetData("note-1", "meins"));
    told("note-2", "fremd", "dock");
    expect(result.current[0]).toBe("meins");
    expect(native.call).not.toHaveBeenCalledWith("dock_widget_data", { id: "note-2", value: null });
  });
});

describe("the dock behind a game", () => {
  it("goes on only for what counts, runs or will ring", () => {
    expect(mustGoOn("screentime", undefined)).toBe(true);
    expect(mustGoOn("timer", { endsAt: 5, left: null, ringing: false })).toBe(true);
    expect(mustGoOn("timer", { endsAt: null, left: 4000, ringing: false })).toBe(false);
    expect(mustGoOn("focus", undefined)).toBe(false);
    expect(mustGoOn("alarm", { alarms: [{ on: false }, { on: true }] })).toBe(true);
    expect(mustGoOn("alarm", { alarms: [{ on: false }], snooze: null, ringing: null })).toBe(false);
    expect(mustGoOn("note", { endsAt: 5 })).toBe(false);
    // The brightness only while it follows the time of day.
    expect(mustGoOn("brightness", undefined, { auto: true })).toBe(true);
    expect(mustGoOn("brightness", undefined, { auto: false })).toBe(false);
  });
});
