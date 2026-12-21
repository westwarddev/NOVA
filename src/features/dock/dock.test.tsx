import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import defaults from "./default-prefs.json";
import { type DockFindings, type DockFound, forgetDockFind } from "./DockFind";
import { DockView, dropIndex, magnification, moved } from "./DockView";
import { LEAVE_MS } from "./Leaving";
import { SAMPLE_DOCK_APPS, SAMPLE_DOCK_SYSTEM } from "./sampleApps";
import { clampDockLook, DEFAULT_DOCK_LOOK, DEFAULT_DOCK_PREFS, type DockWidget } from "./types";

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const NOTHING: DockFindings = { apps: [], places: [], files: [], recent: false };
const widget = (id: string, kind: string, config: Record<string, unknown> = {}): DockWidget => ({ id, kind, size: "s", zone: "tail", index: 0, config });
/** As on the desktop: closed popups fade out (tests otherwise drop them at once). */
async function withFading(test: () => Promise<void>) {
  vi.stubEnv("MODE", "development");
  try {
    await test();
  } finally {
    vi.unstubAllEnvs();
  }
}
const fadeOut = () => act(() => new Promise<void>((done) => setTimeout(done, LEAVE_MS + 60)));

describe("the dock", () => {
  it("takes its defaults from the file Rust tests against", () => {
    expect(DEFAULT_DOCK_PREFS).toEqual(defaults);
    expect(DEFAULT_DOCK_PREFS.enabled).toBe(false);
  });

  it("keeps a look within what it can show", () => {
    expect(clampDockLook({ ...DEFAULT_DOCK_LOOK, iconSize: 200, magnify: -5, radius: 1, spacing: Number.NaN })).toMatchObject({ iconSize: 56, magnify: 0, radius: 6, spacing: 2 });
  });

  it("grows the icon under the pointer most and its neighbours less", () => {
    const centers = [20, 68, 116, 212];
    const grown = magnification(centers, 68, { iconSize: 40, magnify: 40 });
    expect(grown[1]!.scale).toBeCloseTo(1.4);
    expect(grown[0]!.scale).toBeGreaterThan(1);
    expect(grown[0]!.scale).toBeLessThan(grown[1]!.scale);
    expect(grown[3]!.scale).toBe(1);
    expect(grown[1]!.lift).toBeGreaterThan(0);
    // Away from the row, or with magnification off, nothing grows.
    expect(magnification(centers, null, { iconSize: 40, magnify: 40 }).every((g) => g.scale === 1)).toBe(true);
    expect(magnification(centers, 68, { iconSize: 40, magnify: 0 }).every((g) => g.scale === 1)).toBe(true);
  });

  it("shows NOVA or Windows on the Start button, as chosen", () => {
    const onStart = vi.fn();
    const { container, rerender } = render(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} onStart={onStart} />);
    expect(screen.getByRole("button", { name: "Start" })).toHaveAttribute("data-icon", "nova");
    expect(container.querySelector(".nova-dock-windows")).toBeNull();
    rerender(<DockView look={{ ...DEFAULT_DOCK_LOOK, startIcon: "windows" }} apps={SAMPLE_DOCK_APPS} onStart={onStart} />);
    expect(container.querySelector(".nova-dock-windows")).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    expect(onStart).toHaveBeenCalledOnce();
  });

  it("finds where a dragged icon lands, and the order after it", () => {
    // Icons 48 px apart: half a step rounds to the next place, never past the ends.
    expect(dropIndex(1, 30, 48, 5)).toBe(2);
    expect(dropIndex(1, 20, 48, 5)).toBe(1);
    expect(dropIndex(0, -200, 48, 5)).toBe(0);
    expect(dropIndex(3, 500, 48, 5)).toBe(4);
    expect(moved(["a", "b", "c", "d"], 0, 2)).toEqual(["b", "c", "a", "d"]);
    expect(moved(["a", "b", "c", "d"], 3, 1)).toEqual(["a", "d", "b", "c"]);
  });

  it("drags a pinned app into a new place, and up off the dock", () => {
    const onReorder = vi.fn();
    const onPin = vi.fn();
    const onLaunch = vi.fn();
    render(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} onReorder={onReorder} onPin={onPin} onLaunch={onLaunch} />);
    const files = screen.getByRole("button", { name: "Dateien" });
    // jsdom lays nothing out: the icons count as one step (42 + 6 px) apart.
    fireEvent.pointerDown(files, { button: 0, clientX: 100, clientY: 100, pointerId: 1 });
    fireEvent.pointerMove(files, { clientX: 200, clientY: 100, pointerId: 1, buttons: 1 });
    expect(files).toHaveAttribute("data-dragged");
    fireEvent.pointerUp(files, { clientX: 200, clientY: 100, pointerId: 1 });
    fireEvent.click(files);
    expect(onLaunch).not.toHaveBeenCalled();
    expect(onReorder).toHaveBeenCalledWith(["browser", "music", "code", "files", "games", "mail", "notes"]);

    fireEvent.pointerDown(files, { button: 0, clientX: 100, clientY: 100, pointerId: 2 });
    fireEvent.pointerMove(files, { clientX: 100, clientY: 20, pointerId: 2, buttons: 1 });
    expect(screen.getByText("Lösen")).toBeInTheDocument();
    fireEvent.pointerUp(files, { clientX: 100, clientY: 20, pointerId: 2 });
    expect(onPin).toHaveBeenCalledWith(expect.objectContaining({ id: "files" }), false);
  });

  it("never lets a drop swallow the next click, and ends a drag whose button came up unheard", () => {
    const onLaunch = vi.fn();
    const onBusy = vi.fn();
    render(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} onReorder={vi.fn()} onLaunch={onLaunch} onBusy={onBusy} />);
    const files = screen.getByRole("button", { name: "Dateien" });
    // A drag whose click never comes (the browser moved the button): the next press counts.
    fireEvent.pointerDown(files, { button: 0, clientX: 100, clientY: 100, pointerId: 1 });
    fireEvent.pointerMove(files, { clientX: 200, clientY: 100, pointerId: 1, buttons: 1 });
    fireEvent.pointerUp(files, { clientX: 200, clientY: 100, pointerId: 1 });
    const mail = screen.getByRole("button", { name: "Mail" });
    fireEvent.pointerDown(mail, { button: 0, clientX: 300, clientY: 100, pointerId: 2 });
    fireEvent.pointerUp(mail, { clientX: 300, clientY: 100, pointerId: 2 });
    fireEvent.click(mail);
    expect(onLaunch).toHaveBeenCalledWith(expect.objectContaining({ id: "mail" }));

    // The button came up where the dock didn't hear it: the next move ends the drag.
    fireEvent.pointerDown(files, { button: 0, clientX: 100, clientY: 100, pointerId: 3 });
    fireEvent.pointerMove(files, { clientX: 200, clientY: 100, pointerId: 3, buttons: 1 });
    expect(onBusy).toHaveBeenLastCalledWith(true);
    fireEvent.pointerMove(files, { clientX: 210, clientY: 100, pointerId: 3, buttons: 0 });
    expect(files).not.toHaveAttribute("data-dragged");
    expect(onBusy).toHaveBeenLastCalledWith(false);
  });

  it("keeps open apps that are not pinned out of a drag, after the pinned ones", () => {
    const onReorder = vi.fn();
    render(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} onReorder={onReorder} />);
    const chat = screen.getByRole("button", { name: "Chat, geöffnet" });
    expect(chat).toHaveAttribute("data-first-open");
    fireEvent.pointerDown(chat, { button: 0, clientX: 100, clientY: 100, pointerId: 1 });
    fireEvent.pointerMove(chat, { clientX: 0, clientY: 100, pointerId: 1, buttons: 1 });
    expect(chat).not.toHaveAttribute("data-dragged");
  });

  it("shows the system corner as a picture without buttons, and only when the look wants it", () => {
    const { container, rerender } = render(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} system={SAMPLE_DOCK_SYSTEM} preview />);
    expect(container.querySelector(".nova-dock-status")).not.toBeNull();
    expect(container.querySelectorAll(".nova-dock-status button")).toHaveLength(0);
    rerender(<DockView look={{ ...DEFAULT_DOCK_LOOK, status: false }} apps={SAMPLE_DOCK_APPS} system={SAMPLE_DOCK_SYSTEM} preview />);
    expect(container.querySelector(".nova-dock-status")).toBeNull();
  });

  it("shows apps, what is open, the clock and the search as its look says", () => {
    const onLaunch = vi.fn();
    const { container, rerender } = render(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} now={new Date(2026, 11, 10, 9, 5)} onLaunch={onLaunch} />);
    expect(screen.getByRole("button", { name: "Browser, geöffnet" })).toHaveAttribute("data-active");
    expect(screen.getByRole("button", { name: "Dateien" })).not.toHaveAttribute("data-running");
    expect(screen.getByLabelText(/^09:05 Uhr/)).toBeInTheDocument();
    expect(screen.getByText("Suchen")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Dateien" }));
    expect(onLaunch).toHaveBeenCalledWith(expect.objectContaining({ id: "files" }));
    expect(screen.getByRole("button", { name: "Dateien" })).toHaveAttribute("data-hopping");

    rerender(<DockView look={{ ...DEFAULT_DOCK_LOOK, form: "edge", material: "black", search: false, clock: false, indicator: "line" }} apps={SAMPLE_DOCK_APPS} />);
    const dock = container.querySelector<HTMLElement>(".nova-dock")!;
    expect(dock.dataset).toMatchObject({ form: "edge", material: "black", indicator: "line" });
    expect(container.querySelectorAll(".nova-dock-ear")).toHaveLength(2);
    expect(screen.queryByText("Suchen")).toBeNull();
    expect(screen.queryByLabelText(/Uhr/)).toBeNull();
  });

  it("shows its magnification by itself while it is being set, and a letter for an app without icon", () => {
    const apps = [...SAMPLE_DOCK_APPS.slice(0, 4), { id: "x", name: "zeta", icon: null, running: false }];
    const { container } = render(<DockView look={{ ...DEFAULT_DOCK_LOOK, magnify: 60 }} apps={apps} demo />);
    expect(screen.getByText("Z")).toBeInTheDocument();
    const grows = [...container.querySelectorAll<HTMLElement>(".nova-dock-icon")].map((icon) => Number(icon.style.getPropertyValue("--grow") || 1));
    // jsdom lays nothing out, so every icon sits at 0 and all grow alike: the demo is on.
    expect(grows.every((g) => g > 1)).toBe(true);
  });

  it("as a picture, takes no keyboard focus", () => {
    const { container } = render(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} preview />);
    expect(container.querySelector(".nova-dock")).toHaveAttribute("aria-hidden", "true");
    expect(container.querySelectorAll("button")).toHaveLength(0);
  });
  it("lets an app that flashed for attention glow until it is in front, and shows the desktop from the bar’s end", () => {
    const onShowDesktop = vi.fn();
    const apps = SAMPLE_DOCK_APPS.map((app) => (app.id === "files" ? { ...app, running: true, attention: true } : app));
    const { rerender } = render(<DockView look={DEFAULT_DOCK_LOOK} apps={apps} onShowDesktop={onShowDesktop} />);
    expect(screen.getByRole("button", { name: "Dateien, möchte Aufmerksamkeit" })).toHaveAttribute("data-attention");
    fireEvent.click(screen.getByRole("button", { name: "Desktop anzeigen" }));
    expect(onShowDesktop).toHaveBeenCalledOnce();

    // In front now: the glow is over, even before Rust says so.
    rerender(<DockView look={DEFAULT_DOCK_LOOK} apps={apps.map((app) => (app.id === "files" ? { ...app, active: true } : app))} onShowDesktop={onShowDesktop} />);
    expect(screen.getByRole("button", { name: "Dateien, geöffnet" })).not.toHaveAttribute("data-attention");
    // As a picture (the Studio), there is no strip to click.
    rerender(<DockView look={DEFAULT_DOCK_LOOK} apps={apps} onShowDesktop={onShowDesktop} preview />);
    expect(screen.queryByRole("button", { name: "Desktop anzeigen" })).toBeNull();
  });

  it("lets the search keep the keyboard that a card gives up only once it has faded out", () =>
    withFading(async () => {
      const onKeyboard = vi.fn();
      const { container } = render(wrap(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} widgets={[widget("calc-keys", "calc")]} onWidgets={vi.fn()} onKeyboard={onKeyboard} onFind={async () => NOTHING} onFindOpen={vi.fn()} />));
      fireEvent.click(screen.getByRole("button", { name: "Rechner" }));
      fireEvent.pointerDown(container.querySelector(".nova-w-calc")!);
      expect(onKeyboard).toHaveBeenLastCalledWith(true, true);
      // Straight on to the search: the card fades out and lets go of the keyboard when it is gone.
      fireEvent.click(screen.getByRole("button", { name: "Suchen" }));
      expect(container.querySelector('.nova-dock-leaving[data-leaving] .nova-dock-card[data-kind="calc"]')).not.toBeNull();
      await fadeOut();
      expect(container.querySelector('.nova-dock-card[data-kind="calc"]')).toBeNull();
      expect(screen.getByRole("dialog", { name: "Suchen" })).toBeInTheDocument();
      expect(onKeyboard).not.toHaveBeenCalledWith(false, expect.anything());
    }));

  it("opens the search afresh when it comes back while it still fades out", () =>
    withFading(async () => {
      const onKeyboard = vi.fn();
      render(wrap(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} onKeyboard={onKeyboard} onFind={async () => NOTHING} onFindOpen={vi.fn()} />));
      const toggle = screen.getByRole("button", { name: "Suchen" });
      fireEvent.click(toggle);
      fireEvent.change(screen.getByRole("combobox", { name: "Suchen" }), { target: { value: "alt" } });
      fireEvent.click(toggle);
      expect(onKeyboard).toHaveBeenLastCalledWith(false, true);
      // Again within the fade: a new search, which asks for the keyboard again.
      fireEvent.click(toggle);
      expect(onKeyboard).toHaveBeenLastCalledWith(true, true);
      expect(screen.getByRole("combobox", { name: "Suchen" })).toHaveValue("");
      await fadeOut();
      expect(screen.getAllByRole("combobox", { name: "Suchen" })).toHaveLength(1);
    }));

  it("leaves Escape to the search where it goes back a step", async () => {
    forgetDockFind();
    const app = (id: string, name: string): DockFound => ({ kind: "app", id, name, detail: "App", tag: "", icon: null });
    const more = { home: async () => ({ name: null, pinned: [app("a1", "Edge")], recent: [], all: [app("a1", "Edge"), app("a2", "Blender")], power: null }), icons: async () => ({}) };
    render(wrap(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} onFind={async () => NOTHING} onFindOpen={vi.fn()} findMore={more} />));
    fireEvent.click(screen.getByRole("button", { name: "Suchen" }));
    fireEvent.click(await screen.findByRole("button", { name: /Alle Apps/ }));
    const field = screen.getByRole("combobox", { name: "Suchen" });
    // From all apps back to the start: the search stays open.
    fireEvent.keyDown(field, { key: "Escape" });
    expect(screen.getByRole("dialog", { name: "Suchen" })).toBeInTheDocument();
    expect(screen.getByRole("listbox", { name: "Angeheftet" })).toBeInTheDocument();
    fireEvent.keyDown(field, { key: "Escape" });
    expect(screen.queryByRole("dialog", { name: "Suchen" })).toBeNull();
    forgetDockFind();
  });

  it("turns a stack one widget further per swipe of the wheel, not through all of it", async () => {
    const stacked = [widget("st-timer", "timer", { _stack: "s1" }), widget("st-calc", "calc", { _stack: "s1" })];
    const { container } = render(wrap(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} widgets={stacked} />));
    const stack = container.querySelector<HTMLElement>("[data-stacked]")!;
    const shown = () => [...stack.querySelectorAll(".nova-dock-stack-dots i")].findIndex((dot) => dot.hasAttribute("data-on"));
    expect(shown()).toBe(0);
    // A touchpad's swipe: many small steps at once.
    for (let i = 0; i < 6; i++) fireEvent.wheel(stack, { deltaY: 8 });
    expect(shown()).toBe(1);
    await act(() => new Promise<void>((done) => setTimeout(done, 300)));
    fireEvent.wheel(container.querySelector("[data-stacked]")!, { deltaY: 100 });
    expect(shown()).toBe(0);
  });
});
