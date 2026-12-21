import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const handlers = new Map<string, (event: { payload: unknown }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(name, handler);
    return () => handlers.delete(name);
  }),
}));
vi.mock("@/features/nova-assistant/appearance", () => ({ useAssistantAppearance: () => {} }));
vi.mock("@/design/wallpaper", () => ({ useWallpaperBackdrop: () => null }));

const calls: { command: string; args?: unknown }[] = [];
const boot = { mode: "replace" as string };
vi.mock("@/lib/native", () => ({
  isDesktop: () => true,
  callNative: vi.fn(async (command: string, args?: unknown) => {
    calls.push({ command, args });
    if (command === "dock_ready") {
      const { DEFAULT_DOCK_PREFS } = await import("./types");
      return {
        prefs: DEFAULT_DOCK_PREFS,
        mode: boot.mode,
        tucked: false,
        system: { network: { kind: "wifi", name: "Zuhause", bars: 5, internet: true }, volume: { level: 0.5, muted: false }, battery: null },
        apps: [
          { id: "pin-1", name: "Spotify", icon: null, running: true, active: false, pinned: true },
          { id: "pin-2", name: "Visual Studio Code", icon: null, running: false, active: false, pinned: true },
          { id: "open-1", name: "Discord", icon: null, running: true, active: false, pinned: false },
        ],
      };
    }
    if (command === "media_volume_set") return { level: (args as { level: number | null }).level ?? 0.5, muted: (args as { muted: boolean | null }).muted ?? false };
    return null;
  }),
}));

const { DockWindow, inOrder } = await import("./DockWindow");

describe("the dock on the desktop", () => {
  it("draws the pinned apps, then the open ones, says where its bar is, and starts what is clicked", async () => {
    calls.length = 0;
    boot.mode = "replace";
    const { container } = render(<QueryClientProvider client={new QueryClient()}><DockWindow /></QueryClientProvider>);
    expect(await screen.findByRole("button", { name: "Spotify, geöffnet" })).toBeInTheDocument();
    // Discord is open without being pinned: after the pinned ones.
    expect(screen.getByRole("button", { name: "Discord, geöffnet" })).toHaveAttribute("data-first-open");
    await waitFor(() => expect(calls.some((c) => c.command === "dock_bounds")).toBe(true));
    fireEvent.click(screen.getByRole("button", { name: "Visual Studio Code" }));
    expect(calls).toContainEqual({ command: "dock_launch", args: { id: "pin-2" } });
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    expect(calls.some((c) => c.command === "dock_start")).toBe(true);
    // No arrow that hides the dock to show the real taskbar for a moment, and no separators.
    expect(screen.queryByRole("button", { name: "Windows-Taskleiste kurz zeigen" })).toBeNull();
    expect(container.querySelector(".nova-dock-peek, .nova-dock-sep")).toBeNull();
    // Rust makes way for a window: the bar slides away.
    act(() => handlers.get("dock://tucked")?.({ payload: true }));
    expect(container.querySelector(".dock-stage")).toHaveAttribute("data-tucked");
  });

  it("follows what Rust says: other apps and NOVA's activity", async () => {
    boot.mode = "preview";
    const { container } = render(<QueryClientProvider client={new QueryClient()}><DockWindow /></QueryClientProvider>);
    expect(await screen.findByRole("button", { name: "Spotify, geöffnet" })).toBeInTheDocument();
    act(() => handlers.get("dock://apps")?.({ payload: [{ id: "pin-3", name: "Opera", icon: null, running: true, active: true, pinned: true }] }));
    expect(screen.getByRole("button", { name: "Opera, geöffnet" })).toHaveAttribute("data-active");
    act(() => handlers.get("assistant://activity")?.({ payload: { state: "listening", level: 0.6 } }));
    expect(container.querySelector(".nova-dock")).toHaveAttribute("data-nova", "listening");
    act(() => handlers.get("assistant://activity")?.({ payload: { state: "idle", level: 0 } }));
    expect(container.querySelector(".nova-dock")).not.toHaveAttribute("data-nova");
  });

  it("opens a menu on a right-click: keep an open app, close it, and takes the whole window for it", async () => {
    calls.length = 0;
    boot.mode = "replace";
    render(<QueryClientProvider client={new QueryClient()}><DockWindow /></QueryClientProvider>);
    fireEvent.contextMenu(await screen.findByRole("button", { name: "Discord, geöffnet" }));
    const menu = screen.getByRole("menu", { name: "Discord" });
    expect(menu).toBeInTheDocument();
    // While it is open, clicks must reach the whole window, not only the bar.
    await waitFor(() => expect(calls.filter((c) => c.command === "dock_bounds").at(-1)?.args).toMatchObject({ x: 0, y: 0 }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Im Dock behalten" }));
    expect(calls).toContainEqual({ command: "dock_pin", args: { id: "open-1", pinned: true } });
    expect(screen.queryByRole("menu")).toBeNull();

    fireEvent.contextMenu(screen.getByRole("button", { name: "Spotify, geöffnet" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Schließen" }));
    expect(calls).toContainEqual({ command: "dock_close_app", args: { id: "pin-1" } });
    fireEvent.contextMenu(screen.getByRole("button", { name: "Visual Studio Code" }));
    expect(screen.getByRole("menuitem", { name: "Vom Dock lösen" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Schließen" })).toBeNull();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("says when something on it must go on behind a game", async () => {
    calls.length = 0;
    render(<QueryClientProvider client={new QueryClient()}><DockWindow /></QueryClientProvider>);
    const rings = () => (calls.filter((c) => c.command === "dock_bounds").at(-1)?.args as { rings: boolean } | undefined)?.rings;
    await waitFor(() => expect(rings()).toBe(false));
    const { DEFAULT_DOCK_PREFS } = await import("./types");
    act(() => handlers.get("dock://prefs")?.({ payload: { ...DEFAULT_DOCK_PREFS, widgets: [{ id: "screentime-1", kind: "screentime", size: "s", zone: "tail", index: 0, config: {} }] } }));
    await waitFor(() => expect(rings()).toBe(true));
  });

  it("sets the volume from its corner and shows the network", async () => {
    calls.length = 0;
    render(<QueryClientProvider client={new QueryClient()}><DockWindow /></QueryClientProvider>);
    expect(await screen.findByRole("button", { name: "Netzwerk: Zuhause, verbunden" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Lautstärke 50 %" }));
    fireEvent.change(screen.getByRole("slider", { name: "Lautstärke" }), { target: { value: "80" } });
    expect(calls).toContainEqual({ command: "media_volume_set", args: { level: 0.8, muted: null } });
    // One call at a time: muting goes once the level is set.
    fireEvent.click(screen.getByRole("button", { name: "Stumm schalten" }));
    await waitFor(() => expect(calls).toContainEqual({ command: "media_volume_set", args: { level: null, muted: true } }));
  });

  it("puts dragged apps in their new order at once, open ones stay behind", () => {
    const app = (id: string, pinned: boolean) => ({ id, name: id, icon: null, running: false, active: false, pinned });
    const now = [app("a", true), app("b", true), app("c", true), app("x", false)];
    expect(inOrder(now, ["c", "a"]).map((a) => a.id)).toEqual(["c", "a", "b", "x"]);
  });
});
