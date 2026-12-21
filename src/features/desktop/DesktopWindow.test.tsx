import { QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { calmQueries } from "./calm";
import { makeDesktopWidget } from "./catalog";
import { panelSpot } from "./DesktopEditing";
import { DesktopWindow } from "./DesktopWindow";
import { forgetDesktop } from "./store";
import type { DesktopStatus } from "./types";

const native = vi.hoisted(() => ({ call: vi.fn(), listeners: new Map<string, (event: { payload: unknown }) => void>() }));
vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), isDesktop: () => true, callNative: native.call }));
vi.mock("@tauri-apps/api/event", () => ({
  emit: vi.fn(async () => {}),
  listen: vi.fn(async (event: string, heard: (event: { payload: unknown }) => void) => {
    native.listeners.set(event, heard);
    return () => {};
  }),
}));
vi.mock("./wallpaper", async (original) => ({ ...(await original<typeof import("./wallpaper")>()), useWall: () => ({ url: "blob:wall", light: { columns: 1, rows: 1, light: new Float32Array([0.2]) } }) }));

const clock = makeDesktopWidget("wall-clock", { x: 24, y: 24, w: 352, h: 226 });
const timer = makeDesktopWidget("timer", { x: 700, y: 300, w: 290, h: 300 });
const status = (change: Partial<DesktopStatus> = {}): DesktopStatus => ({
  prefs: { enabled: true, displays: { main: { area: { w: 1536, h: 816 }, widgets: [clock, timer] } } },
  displays: [{ key: "main", name: "Hauptbildschirm", primary: true, width: 1536, height: 864, free: { x: 0, y: 0, w: 1536, h: 816 } }],
  mode: "on",
  editing: null,
  canUndo: false,
  canRedo: false,
  data: {},
  runs: { timer: "main" },
  material: "glass",
  ...change,
});
const sent = (command: string) => native.call.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, unknown>);
const hear = (event: string, payload: unknown) => act(() => native.listeners.get(event)?.({ payload }));

let now = status();
const show = () =>
  render(
    <QueryClientProvider client={calmQueries()}>
      <DesktopWindow label="desktop" />
    </QueryClientProvider>,
  );

beforeEach(() => {
  now = status();
  forgetDesktop();
  native.listeners.clear();
  native.call.mockReset();
  native.call.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === "desktop_layer_arrange") now = { ...now, canUndo: true, prefs: { ...now.prefs, displays: { main: args!.layout as DesktopStatus["prefs"]["displays"][string] } } };
    if (command === "desktop_layer_edit") now = { ...now, editing: args!.display as string | null };
    return command.startsWith("desktop_layer_") && !/bounds|keyboard|pc/.test(command) ? now : null;
  });
});
afterEach(() => vi.useRealTimers());

describe("a display's window on the desktop", () => {
  it("draws its widgets and says where clicks are for them", async () => {
    show();
    expect(await screen.findByRole("img", { name: /\d\d:\d\d Uhr/ })).toBeInTheDocument();
    await waitFor(() => expect(sent("desktop_layer_bounds").at(-1)?.widgets).toHaveLength(2));
    expect(sent("desktop_layer_bounds").at(-1)).toMatchObject({ rings: true, widgets: [{ x: 24, y: 24, w: 352, h: 226 }, {}] });
    // Nothing of the edit mode is there while the desktop rests.
    expect(screen.queryByRole("toolbar")).toBeNull();
  });

  it("is empty while nobody can see it, but a running timer goes on", async () => {
    const { container } = show();
    await screen.findByRole("img", { name: /Uhr/ });
    const asked = sent("desktop_layer_bounds").length;
    hear("desktop://awake", false);
    expect(screen.queryByRole("img", { name: /Uhr/ })).toBeNull();
    expect(container.querySelectorAll(".nd-widget")).toHaveLength(0);
    expect(container.querySelectorAll("span[hidden]")).toHaveLength(1);
    // It doesn't tell Rust that there is nothing to click: that would hide the window for good.
    expect(sent("desktop_layer_bounds")).toHaveLength(asked);
    hear("desktop://awake", true);
    expect(await screen.findByRole("img", { name: /Uhr/ })).toBeInTheDocument();
  });

  it("says that a timer must ring even when it was put to sleep before it had drawn", async () => {
    show();
    hear("desktop://awake", false);
    await waitFor(() => expect(sent("desktop_layer_bounds").at(-1)).toMatchObject({ rings: true }), { timeout: 3000 });
    expect(sent("desktop_layer_bounds")).toHaveLength(1);
    // The dock has the timer now: the page may rest.
    now = status({ runs: { timer: "dock" } });
    hear("desktop://state", now);
    await waitFor(() => expect(sent("desktop_layer_bounds").at(-1)).toMatchObject({ rings: false }));
    expect(sent("desktop_layer_bounds")).toHaveLength(2);
  });

  it("is arranged with the keyboard, and Escape ends it step by step", async () => {
    now = status({ editing: "main" });
    show();
    const bar = await screen.findByRole("toolbar", { name: "Desktop anordnen" });
    expect(bar).toHaveTextContent("Fertig");
    const widget = screen.getByRole("button", { name: /^Große Uhr, .*Pfeiltasten/ });
    fireEvent.keyDown(widget, { key: "ArrowRight" });
    await waitFor(() => expect(sent("desktop_layer_arrange")).toHaveLength(1));
    const moved = (sent("desktop_layer_arrange")[0]!.layout as { widgets: { x: number; y: number }[] }).widgets[0]!;
    expect(moved.x).toBeGreaterThan(24);
    expect(moved.y).toBe(24);
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await waitFor(() => expect(sent("desktop_layer_step")).toEqual([{ back: true }]));
    // Enter opens its settings; Escape closes them first, then the edit mode.
    fireEvent.keyDown(screen.getByRole("button", { name: /^Große Uhr, / }), { key: "Enter" });
    const settings = await screen.findByRole("group", { name: "Große Uhr einstellen" });
    fireEvent.click(within(settings).getByRole("radio", { name: "Wortuhr" }));
    await waitFor(() => expect((sent("desktop_layer_arrange").at(-1)!.layout as { widgets: { config: unknown }[] }).widgets[0]!.config).toMatchObject({ face: "worte" }));
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("group", { name: "Große Uhr einstellen" })).toBeNull());
    expect(sent("desktop_layer_edit")).toHaveLength(0);
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(sent("desktop_layer_edit").at(-1)).toEqual({ display: null }));
  });

  it("puts a widget's settings beside it, inside the screen", () => {
    const room = { w: 1536, h: 816 };
    expect(panelSpot({ x: 24, y: 24, w: 300, h: 200 }, room)).toEqual({ left: 342, top: 116 });
    const right = panelSpot({ x: 1200, y: 600, w: 312, h: 200 }, room);
    expect(right.left + 344).toBeLessThanOrEqual(1200);
    expect(right.top + 556).toBeLessThanOrEqual(816);
    expect(panelSpot({ x: 10, y: 300, w: 1500, h: 200 }, room).left).toBeGreaterThanOrEqual(12);
  });
});
