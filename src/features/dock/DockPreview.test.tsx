import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { type AppWindow, type DockPreviewNative, nudgeInside, PREVIEW_DELAY, PREVIEW_LINGER, PREVIEW_SWITCH, previewPages, type PreviewSlot, slotSize } from "./DockPreview";
import { DockView } from "./DockView";
import { SAMPLE_DOCK_APPS } from "./sampleApps";
import { DEFAULT_DOCK_LOOK, DEFAULT_DOCK_PREFS, type DockLook } from "./types";

// The dock's own window, for the order of its calls to Rust.
const calls: { command: string; args?: Record<string, unknown> }[] = [];
const answers: Record<string, (args: Record<string, unknown>) => unknown> = {};
const events = new Map<string, (event: { payload: unknown }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    events.set(name, handler);
    return () => {};
  }),
}));
vi.mock("@/features/nova-assistant/appearance", () => ({ useAssistantAppearance: () => {} }));
vi.mock("@/design/wallpaper", () => ({ useWallpaperBackdrop: () => null }));
vi.mock("@/lib/native", () => ({
  isDesktop: () => true,
  callNative: vi.fn(async (command: string, args: Record<string, unknown> = {}) => {
    calls.push({ command, args });
    return (await answers[command]?.(args)) ?? null;
  }),
}));

const win = (id: string, title: string, more: Partial<AppWindow> = {}): AppWindow => ({ id, title, minimized: false, active: false, width: 1600, height: 900, ...more });

/** Windows as a test wants them: what is open per app, and what the dock asked for. */
function fakeWindows(open: Record<string, AppWindow[]>) {
  return {
    open,
    windowsOf: vi.fn(async (id: string) => open[id] ?? []),
    show: vi.fn(async (slots: PreviewSlot[], _scale: number) => slots),
    hide: vi.fn(),
    focus: vi.fn(),
    close: vi.fn(),
  } satisfies DockPreviewNative & { open: Record<string, AppWindow[]> };
}

/** Time passes in small steps: React draws after each, as it would. */
async function wait(ms: number) {
  for (let left = ms; left > 0; left -= 20) await act(() => vi.advanceTimersByTimeAsync(Math.min(20, left)));
}
const dock = (native: DockPreviewNative | undefined, more: Partial<Parameters<typeof DockView>[0]> = {}) => (
  <QueryClientProvider client={new QueryClient()}>
    <DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} previews={native} onPin={() => {}} onLaunch={() => {}} {...more} />
  </QueryClientProvider>
);
const icon = (name: string) => screen.getByRole("button", { name });
const card = () => screen.queryByRole("dialog", { name: /^Fenster von/ });
const CHROME = [win("11", "Wetter heute"), win("12", "Rezept für Pizza", { active: true }), win("13", "Postfach", { minimized: true })];

describe("the windows over an icon: their places", () => {
  it("gives each picture its window's shape, within what looks good side by side", () => {
    expect(slotSize({ width: 1600, height: 900 }, false)).toEqual({ w: 210, h: 118 });
    expect(slotSize({ width: 400, height: 1200 }, false)).toEqual({ w: 112, h: 118 });
    expect(slotSize({ width: 3440, height: 600 }, false)).toEqual({ w: 232, h: 118 });
    // In a column all are equally wide.
    expect(slotSize({ width: 1600, height: 900 }, true)).toEqual({ w: 208, h: 117 });
    expect(slotSize({ width: 400, height: 1200 }, true)).toEqual({ w: 208, h: 148 });
    expect(slotSize({ width: 0, height: 0 }, false)).toEqual(slotSize({ width: 16, height: 10 }, false));
  });

  it("puts as many side by side as fit, five at most, the rest on further pages", () => {
    expect(previewPages([], 1000, 46)).toEqual([]);
    expect(previewPages([200, 200], 1000, 46)).toEqual([[0, 1]]);
    expect(previewPages(Array(5).fill(200), 1016, 46)).toEqual([[0, 1, 2, 3, 4]]);
    expect(previewPages(Array(7).fill(100), 5000, 46)).toEqual([[0, 1, 2, 3, 4], [5, 6]]);
    // Less room: the button for the rest counts too.
    expect(previewPages(Array(5).fill(200), 1015, 46)).toEqual([[0, 1, 2, 3], [4]]);
    // A tile wider than the room still gets a page, and every window is on exactly one.
    expect(previewPages([900, 100, 100], 400, 46)).toEqual([[0], [1, 2]]);
  });

  it("keeps the card inside the window", () => {
    expect(nudgeInside(500, 400, 1000)).toBe(0);
    expect(nudgeInside(100, 400, 1000)).toBe(108);
    expect(nudgeInside(950, 400, 1000)).toBe(-158);
    // Larger than the window: from its start.
    expect(nudgeInside(500, 1200, 1000)).toBe(108);
  });
});

describe("the windows over an icon", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("shows an open app's windows after a moment, and tells Rust where their pictures go", async () => {
    const native = fakeWindows({ browser: CHROME });
    const onBusy = vi.fn();
    render(dock(native, { onBusy }));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY - 20);
    expect(native.windowsOf).not.toHaveBeenCalled();
    expect(screen.getByRole("tooltip")).toHaveTextContent("Browser");
    await wait(40);
    expect(native.windowsOf).toHaveBeenCalledWith("browser");
    expect(card()).toHaveAccessibleName("Fenster von Browser");
    expect(screen.getByRole("button", { name: "Rezept für Pizza" })).toHaveAttribute("data-active");
    expect(screen.getByRole("button", { name: "Postfach, minimiert" })).toBeInTheDocument();
    // The name makes room for the card; the window keeps the pointer for it, as for a menu.
    expect(screen.queryByRole("tooltip")).toBeNull();
    expect(onBusy).toHaveBeenLastCalledWith(true);
    // Only once the card has grown into place.
    expect(native.show).not.toHaveBeenCalled();
    await wait(600);
    expect(native.show.mock.calls[0]![0].map((slot) => slot.id)).toEqual(["11", "12", "13"]);
    expect(native.show.mock.calls[0]![1]).toBe(window.devicePixelRatio);
    // Where a picture is, the card's pane is open.
    expect(screen.getByRole("button", { name: "Wetter heute" })).toHaveAttribute("data-live");
    expect(card()!.querySelector<HTMLElement>(".nova-dock-preview-pane")!.style.maskComposite).toBe("exclude");
  });

  it("stays on the way from the icon into the card, and closes when the pointer leaves both", async () => {
    const native = fakeWindows({ browser: CHROME });
    render(dock(native));
    const browser = icon("Browser, geöffnet");
    fireEvent.pointerEnter(browser);
    await wait(PREVIEW_DELAY + 400);
    fireEvent.pointerLeave(browser);
    await wait(PREVIEW_LINGER - 50);
    fireEvent.pointerEnter(card()!);
    await wait(3000);
    expect(card()).toBeInTheDocument();
    expect(native.hide).not.toHaveBeenCalled();
    fireEvent.pointerLeave(card()!);
    await wait(PREVIEW_LINGER + 10);
    expect(card()).toBeNull();
    expect(native.hide).toHaveBeenCalledOnce();
    // Closed, it asks Windows nothing more.
    native.windowsOf.mockClear();
    await wait(5000);
    expect(native.windowsOf).not.toHaveBeenCalled();
  });

  it("doesn't open for a pointer that only passes, an app that isn't open, or one without a window to see", async () => {
    const native = fakeWindows({ browser: CHROME });
    render(dock(native));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(200);
    fireEvent.pointerLeave(icon("Browser, geöffnet"));
    fireEvent.pointerEnter(icon("Dateien"));
    await wait(1000);
    expect(native.windowsOf).not.toHaveBeenCalled();
    fireEvent.pointerEnter(icon("Musik, geöffnet"));
    await wait(1000);
    expect(native.windowsOf).toHaveBeenCalledWith("music");
    expect(card()).toBeNull();
    expect(native.hide).not.toHaveBeenCalled();
  });

  it("goes over to the next app's windows sooner, the first one's pictures away before", async () => {
    const native = fakeWindows({ browser: CHROME, music: [win("21", "Nachtflug")] });
    render(dock(native));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 400);
    fireEvent.pointerLeave(icon("Browser, geöffnet"));
    fireEvent.pointerEnter(icon("Musik, geöffnet"));
    await wait(PREVIEW_SWITCH + 10);
    expect(card()).toHaveAccessibleName("Fenster von Musik");
    expect(native.hide).toHaveBeenCalledOnce();
    await wait(400);
    expect(native.show.mock.lastCall![0].map((slot) => slot.id)).toEqual(["21"]);
  });

  it("brings a clicked window up and closes itself, without taking its picture away before Rust used it", async () => {
    const native = fakeWindows({ browser: CHROME });
    const onLaunch = vi.fn();
    render(dock(native, { onLaunch }));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 400);
    fireEvent.click(screen.getByRole("button", { name: "Postfach, minimiert" }));
    expect(native.focus).toHaveBeenCalledExactlyOnceWith("13");
    expect(native.hide).not.toHaveBeenCalled();
    expect(native.close).not.toHaveBeenCalled();
    expect(onLaunch).not.toHaveBeenCalled();
    expect(card()).toBeNull();
  });

  it("closes windows by their × or a middle click; one that stays (it asks to save) comes back", async () => {
    const native = fakeWindows({ browser: [...CHROME] });
    render(dock(native));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 400);
    fireEvent.click(screen.getByRole("button", { name: "Wetter heute schließen" }));
    expect(native.close).toHaveBeenLastCalledWith("11");
    expect(native.focus).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Wetter heute" })).toBeNull();
    native.open.browser = native.open.browser!.filter((w) => w.id !== "11");
    // The card shrank away from under the pointer: there is time to come back to it.
    fireEvent.pointerLeave(card()!);
    await wait(PREVIEW_LINGER + 400);
    fireEvent.pointerEnter(card()!);
    fireEvent(screen.getByRole("button", { name: "Rezept für Pizza" }), new MouseEvent("auxclick", { bubbles: true, button: 1 }));
    expect(native.close).toHaveBeenLastCalledWith("12");
    // A right-click on a tile closes nothing and opens no menu of the bar.
    fireEvent(screen.getByRole("button", { name: "Postfach, minimiert" }), new MouseEvent("auxclick", { bubbles: true, button: 2 }));
    fireEvent.contextMenu(screen.getByRole("button", { name: "Postfach, minimiert" }));
    expect(native.close).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("menu")).toBeNull();
    // The pictures left are put in their new places, without the closed windows'.
    await wait(50);
    expect(native.show.mock.lastCall![0].map((slot) => slot.id)).toEqual(["13"]);
    await wait(3000);
    expect(screen.getByRole("button", { name: "Rezept für Pizza" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Wetter heute" })).toBeNull();
    // The last one closed: the card goes too.
    native.open.browser = [];
    await wait(1600);
    expect(card()).toBeNull();
    expect(native.hide).toHaveBeenCalledOnce();
  });

  it("shows further windows behind +N, by a click or the wheel", async () => {
    const many = Array.from({ length: 7 }, (_, i) => win(String(30 + i), `Fenster ${i + 1}`, { width: 400, height: 900 }));
    const native = fakeWindows({ browser: many });
    render(dock(native));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 400);
    expect(native.show.mock.lastCall![0]).toHaveLength(5);
    fireEvent.click(screen.getByRole("button", { name: "Weitere Fenster zeigen (2)" }));
    expect(screen.getByRole("button", { name: "Fenster 7" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Fenster 1" })).toBeNull();
    await wait(50);
    expect(native.show.mock.lastCall![0].map((slot) => slot.id)).toEqual(["35", "36"]);
    // The shorter page is as long as the first: five tiles (112 + 12 px), their gaps, the button and the pane's edge.
    expect(card()!.style.minWidth).toBe(`${5 * 124 + 5 * 4 + 46 + 12}px`);
    fireEvent.wheel(card()!, { deltaY: 100 });
    expect(screen.getByRole("button", { name: "Fenster 1" })).toBeInTheDocument();
  });

  it("makes way for a menu, a press on the icon, a press elsewhere and the pointer's end, and doesn't open under a menu", async () => {
    const native = fakeWindows({ browser: CHROME });
    const { rerender, unmount } = render(dock(native));
    const browser = icon("Browser, geöffnet");
    const open = async () => {
      fireEvent.pointerEnter(browser);
      await wait(PREVIEW_DELAY + 400);
      expect(card()).toBeInTheDocument();
      native.hide.mockClear();
    };
    const closed = () => {
      expect(card()).toBeNull();
      expect(native.hide).toHaveBeenCalledOnce();
    };
    await open();
    fireEvent.contextMenu(browser);
    closed();
    fireEvent.pointerEnter(browser);
    await wait(1000);
    expect(card()).toBeNull();
    fireEvent.keyDown(window, { key: "Escape" });
    await open();
    fireEvent.pointerDown(browser);
    closed();
    await open();
    fireEvent.pointerDown(document.body);
    closed();
    await open();
    rerender(dock(native, { pointerGone: 1 }));
    closed();
    await open();
    unmount();
    expect(native.hide).toHaveBeenCalledOnce();
  });

  it("closes when Rust took all pictures away (a fullscreen game hid the dock), but not where none could be shown", async () => {
    const native = fakeWindows({ browser: CHROME });
    native.show.mockResolvedValue([]);
    render(dock(native));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 4000);
    expect(card()).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Wetter heute" })).not.toHaveAttribute("data-live");
    native.show.mockImplementation(async (slots) => slots);
    await wait(1600);
    expect(screen.getByRole("button", { name: "Wetter heute" })).toHaveAttribute("data-live");
    native.show.mockResolvedValue([]);
    await wait(1600);
    expect(card()).toBeNull();
    native.windowsOf.mockClear();
    await wait(4000);
    expect(native.windowsOf).not.toHaveBeenCalled();
  });

  it("goes over to the next app even when the open card looks again just then", async () => {
    const native = fakeWindows({ browser: CHROME, music: [win("21", "Nachtflug")] });
    render(dock(native));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 1200);
    // The next app's windows take a moment; the open card's own look falls into it.
    native.windowsOf.mockImplementation((id: string) => new Promise((done) => setTimeout(() => done(native.open[id] ?? []), id === "music" ? 400 : 5)));
    fireEvent.pointerLeave(icon("Browser, geöffnet"));
    fireEvent.pointerEnter(icon("Musik, geöffnet"));
    await wait(PREVIEW_SWITCH + 460);
    expect(card()).toHaveAccessibleName("Fenster von Musik");
  });

  it("asks for no picture once the card is closed, not even in the same frame", async () => {
    const native = fakeWindows({ browser: CHROME });
    const order: string[] = [];
    native.show.mockImplementation(async (slots) => (order.push("show"), slots));
    native.hide.mockImplementation(() => void order.push("hide"));
    render(dock(native));
    const looks = () => native.windowsOf.mock.calls.length;
    const untilLook = async () => {
      for (const before = looks(); looks() === before; ) await act(() => vi.advanceTimersByTimeAsync(1));
    };
    // The pointer left so that the card closes right after one of its looks, before the next frame.
    for (const after of [2, 6, 10, 14]) {
      fireEvent.pointerEnter(icon("Browser, geöffnet"));
      await untilLook();
      await untilLook();
      await wait(1500 - PREVIEW_LINGER + after);
      fireEvent.pointerLeave(icon("Browser, geöffnet"));
      await untilLook();
      await act(() => vi.advanceTimersByTimeAsync(40));
      expect(card()).toBeNull();
      expect(order.at(-1)).toBe("hide");
    }
  });

  it("opens the card's pane only once a picture has appeared: never a view of what lies behind it", async () => {
    const native = fakeWindows({ browser: CHROME });
    let answered: number | null = null;
    native.show.mockImplementation(async (slots) => {
      answered ??= Date.now();
      return slots;
    });
    render(dock(native));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    const pane = () => card()!.querySelector<HTMLElement>(".nova-dock-preview-pane")!;
    while (answered === null) await wait(20);
    await wait(60);
    expect(pane().style.maskComposite).toBe("");
    expect(screen.getByRole("button", { name: "Wetter heute" })).not.toHaveAttribute("data-live");
    await wait(120);
    expect(pane().style.maskComposite).toBe("exclude");
    expect(screen.getByRole("button", { name: "Wetter heute" })).toHaveAttribute("data-live");
  });

  it("puts the pictures in place again when the bar moved under the open card", async () => {
    const watched: { of: Element; tell: () => void }[] = [];
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(private tell: () => void) {}
        observe(of: Element) {
          watched.push({ of, tell: this.tell });
        }
        disconnect() {}
      },
    );
    try {
      const native = fakeWindows({ browser: CHROME });
      const { container } = render(dock(native));
      fireEvent.pointerEnter(icon("Browser, geöffnet"));
      await wait(PREVIEW_DELAY + 500);
      const bar = container.querySelector<HTMLElement>(".nova-dock")!;
      const before = native.show.mock.calls.length;
      const tell = () => act(() => watched.filter((w) => w.of === bar).forEach((w) => w.tell()));
      // Nothing moved: nothing is asked.
      tell();
      await wait(40);
      expect(native.show).toHaveBeenCalledTimes(before);
      // Another song: the bar is longer, so it starts (and the card with it) further left.
      bar.getBoundingClientRect = () => ({ left: 80, top: 500, right: 980, bottom: 556, width: 900, height: 56, x: 80, y: 500 }) as DOMRect;
      tell();
      await wait(40);
      expect(native.show).toHaveBeenCalledTimes(before + 1);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("looks again at once when a window closed by itself", async () => {
    const native = fakeWindows({ browser: [...CHROME] });
    let lost: (() => void) | null = null;
    const onLost = vi.fn((look: () => void) => {
      lost = look;
      return () => void (lost = null);
    });
    render(dock({ ...native, onLost }));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 500);
    native.open.browser = [CHROME[1]!];
    await act(async () => lost!());
    expect(screen.queryByRole("button", { name: "Wetter heute" })).toBeNull();
    expect(screen.getByRole("button", { name: "Rezept für Pizza" })).toBeInTheDocument();
    // The app ended: the card goes, and nobody listens anymore.
    native.open.browser = [];
    await act(async () => lost!());
    expect(card()).toBeNull();
    expect(lost).toBeNull();
  });

  it("doesn't take an answer about the last page for the one it turned to", async () => {
    const many = Array.from({ length: 7 }, (_, i) => win(String(30 + i), `Fenster ${i + 1}`, { width: 400, height: 900 }));
    const native = fakeWindows({ browser: many });
    const answer: ((slots: PreviewSlot[]) => void)[] = [];
    native.show.mockImplementation(() => new Promise((done) => void answer.push(done)));
    render(dock(native));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 400);
    fireEvent.click(screen.getByRole("button", { name: "Weitere Fenster zeigen (2)" }));
    // The first page's pictures were put there just now; the second page's windows can't be shown.
    await act(async () => answer[0]!(many.slice(0, 5).map((w) => ({ id: w.id, x: 0, y: 0, w: 50, h: 50 }))));
    await wait(40);
    await act(async () => answer[1]!([]));
    expect(card()).toBeInTheDocument();
  });

  it("never shows in a picture of the dock (the Studio)", async () => {
    const native = fakeWindows({ browser: CHROME });
    const { container } = render(dock(native, { preview: true }));
    fireEvent.pointerEnter(container.querySelector('[data-id="browser"]')!);
    await wait(2000);
    expect(native.windowsOf).not.toHaveBeenCalled();
  });

  it("puts the windows below each other beside a dock at the side", async () => {
    const native = fakeWindows({ browser: CHROME });
    const look: DockLook = { ...DEFAULT_DOCK_LOOK, position: "left" };
    render(dock(native, { look }));
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 10);
    expect(card()!.style.getPropertyValue("--nudge-y")).not.toBe("");
    expect(card()!.style.getPropertyValue("--nudge-x")).toBe("");
  });
});

describe("the dock's window and Windows", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("takes the pictures away only after they were put there: none stays behind a closed card", async () => {
    const { DockWindow } = await import("./DockWindow");
    calls.length = 0;
    const pin = { id: "pin-1", name: "Browser", icon: null, running: true, active: false, pinned: true };
    answers.dock_ready = () => ({ prefs: DEFAULT_DOCK_PREFS, apps: [pin], mode: "replace", system: null, tucked: false });
    answers.dock_windows_of = () => CHROME;
    let shown: (slots: unknown) => void = () => {};
    answers.dock_preview_show = () => new Promise((done) => (shown = done));
    render(
      <QueryClientProvider client={new QueryClient()}>
        <DockWindow />
      </QueryClientProvider>,
    );
    await wait(50);
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 400);
    const asked = () => calls.map((c) => c.command).filter((c) => c.startsWith("dock_preview") || c.startsWith("dock_window"));
    expect(calls).toContainEqual({ command: "dock_windows_of", args: { appId: "pin-1" } });
    expect(asked()).toEqual(["dock_windows_of", "dock_preview_show"]);
    // Rust is still at it when the card closes.
    fireEvent.pointerDown(document.body);
    await wait(50);
    expect(card()).toBeNull();
    expect(asked()).not.toContain("dock_preview_hide");
    shown([]);
    await wait(50);
    expect(asked()).toEqual(["dock_windows_of", "dock_preview_show", "dock_preview_hide"]);
  });

  it("looks again when Rust says a picture went by itself, only while a card is open", async () => {
    const { DockWindow } = await import("./DockWindow");
    calls.length = 0;
    const pin = { id: "pin-1", name: "Browser", icon: null, running: true, active: false, pinned: true };
    answers.dock_ready = () => ({ prefs: DEFAULT_DOCK_PREFS, apps: [pin], mode: "replace", system: null, tucked: false });
    answers.dock_windows_of = () => CHROME;
    answers.dock_preview_show = (args) => args.slots;
    render(
      <QueryClientProvider client={new QueryClient()}>
        <DockWindow />
      </QueryClientProvider>,
    );
    await wait(50);
    const lost = () => act(async () => events.get("dock://previews")!({ payload: null }));
    const looks = () => calls.filter((c) => c.command === "dock_windows_of").length;
    await lost();
    expect(looks()).toBe(0);
    fireEvent.pointerEnter(icon("Browser, geöffnet"));
    await wait(PREVIEW_DELAY + 400);
    expect(looks()).toBe(1);
    answers.dock_windows_of = () => [];
    await lost();
    expect(looks()).toBe(2);
    expect(card()).toBeNull();
    await lost();
    expect(looks()).toBe(2);
  });
});
