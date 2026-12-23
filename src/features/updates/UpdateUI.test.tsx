import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LIVE_OFF, useLive } from "@/features/nova-live/live";
import { useConsentPrompt } from "@/features/telemetry/api";
import * as native from "@/lib/native";
import { useUpdates } from "./store";
import { UpdateBanner } from "./UpdateUI";

vi.mock("@/features/tour/store", () => ({ useTourHoldsUpdate: () => false }));

const live = (on: boolean) => act(() => useLive.getState().apply({ ...LIVE_OFF, on, phase: on ? "listening" : "off", since: on ? 1 : null }));

describe("an update that installs itself", () => {
  let call: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("__TAURI_INTERNALS__", { transformCallback: () => 1 });
    vi.spyOn(native, "isDesktop").mockReturnValue(false);
    call = vi.spyOn(native, "callNative").mockResolvedValue(undefined);
    useConsentPrompt.setState({ open: false });
    useUpdates.setState({ status: "available", info: { version: "2.0.2", currentVersion: "2.0.1", notes: null }, error: null, installFailed: false, countdown: 15, postponed: false });
  });
  afterEach(() => {
    cleanup();
    live(false);
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("waits until NOVA Live is over instead of ending NOVA in the middle of it", async () => {
    live(true);
    render(<UpdateBanner />);
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(call).not.toHaveBeenCalledWith("update_install", expect.anything());
    expect(screen.getByText(/sobald NOVA Live aus ist/)).toBeTruthy();

    live(false);
    expect(screen.getByText(/Wird in 15 s installiert/)).toBeTruthy();
    await act(() => vi.advanceTimersByTimeAsync(16_000));
    expect(call).toHaveBeenCalledWith("update_install", expect.anything());
  });

  it("stops counting when NOVA Live begins meanwhile", async () => {
    render(<UpdateBanner />);
    await act(() => vi.advanceTimersByTimeAsync(10_000));
    live(true);
    await act(() => vi.advanceTimersByTimeAsync(30_000));
    expect(useUpdates.getState()).toMatchObject({ status: "available", countdown: 5 });
  });
});
