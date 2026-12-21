import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { withCorners } from "@/design/design";
import { DOCK_PREFS_KEY } from "@/features/dock/api";
import { DEFAULT_DOCK_PREFS, type DockPrefs } from "@/features/dock/types";
import { ISLAND_STATUS_KEY } from "@/features/island/api";
import { DEFAULT_ISLAND_PREFS, type IslandPrefs } from "@/features/island/types";
import { callNative } from "@/lib/native";
import { defaultSettings, useSettings } from "@/stores/settings";
import { forgetDesignMemory, useDesign } from "./useDesign";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), isDesktop: () => true, callNative: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

/** What Rust has saved. */
let island: IslandPrefs;
let dock: DockPrefs;
let client: QueryClient;

beforeEach(() => {
  island = { ...DEFAULT_ISLAND_PREFS, enabled: false };
  dock = { ...DEFAULT_DOCK_PREFS, enabled: false };
  vi.mocked(callNative).mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === "island_configure") island = args!.prefs as IslandPrefs;
    if (command === "dock_configure") dock = args!.prefs as DockPrefs;
    return command.startsWith("island_") ? { prefs: island } : dock;
  });
  useSettings.setState(defaultSettings());
  forgetDesignMemory();
  client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
});
afterEach(() => vi.clearAllMocks());

const wrapper = ({ children }: { children: ReactNode }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>;
async function studio() {
  const hook = renderHook(() => useDesign(), { wrapper });
  await waitFor(() => expect(hook.result.current.ready).toBe(true));
  return hook;
}

/** The setup over the Design page switches things on. */
function elsewhere(change: { enabled: boolean }) {
  island = { ...island, ...change };
  dock = { ...dock, ...change };
  act(() => {
    client.setQueryData(ISLAND_STATUS_KEY, { prefs: island });
    client.setQueryData(DOCK_PREFS_KEY, dock);
  });
}

describe("what the Design Studio saves", () => {
  it("is the design alone: what was switched on elsewhere meanwhile stays on", async () => {
    const { result, unmount } = await studio();
    act(() => result.current.apply((now) => withCorners(now, 140)));
    await waitFor(() => expect(dock.look.radius).not.toBe(DEFAULT_DOCK_PREFS.look.radius));
    await waitFor(() => expect(island.look.radius).not.toBe(DEFAULT_ISLAND_PREFS.look.radius));

    elsewhere({ enabled: true });
    await waitFor(() => expect(result.current.dock.enabled).toBe(true));
    expect(result.current.island.enabled).toBe(true);

    act(() => result.current.apply((now) => withCorners(now, 80)));
    const before = vi.mocked(callNative).mock.calls.length;
    // Leaving saves what is still waiting, and nothing a second time.
    unmount();
    await waitFor(() => expect(island.look.radius).toBeLessThan(DEFAULT_ISLAND_PREFS.look.radius));
    await waitFor(() => expect(dock.look.radius).toBeLessThan(DEFAULT_DOCK_PREFS.look.radius));
    expect(island.enabled && dock.enabled).toBe(true);
    const sent = vi.mocked(callNative).mock.calls.slice(before).map(([command]) => command);
    expect(sent.filter((command) => command.endsWith("_configure"))).toHaveLength(2);
    expect(client.getQueryData<DockPrefs>(DOCK_PREFS_KEY)?.look.radius).toBe(dock.look.radius);
  });

  it("doesn't save again on leaving what is saved already", async () => {
    const { result, unmount } = await studio();
    act(() => result.current.apply((now) => withCorners(now, 140)));
    await waitFor(() => expect(island.look.radius).not.toBe(DEFAULT_ISLAND_PREFS.look.radius));
    await waitFor(() => expect(dock.look.radius).not.toBe(DEFAULT_DOCK_PREFS.look.radius));
    // The dock is switched on somewhere this page doesn't hear of.
    dock = { ...dock, enabled: true };
    const before = vi.mocked(callNative).mock.calls.length;
    unmount();
    await act(async () => {});
    expect(vi.mocked(callNative).mock.calls.length).toBe(before);
    expect(dock.enabled).toBe(true);
  });

  it("takes a look along that still waited when the dock is switched on", async () => {
    const { result } = await studio();
    act(() => {
      result.current.apply((now) => withCorners(now, 140));
      result.current.setDockEnabled(true);
    });
    await waitFor(() => expect(dock.enabled).toBe(true));
    expect(dock.look.radius).not.toBe(DEFAULT_DOCK_PREFS.look.radius);
  });
});
