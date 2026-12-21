import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FLASH_MS, TIP_IN_MS, TIP_KEY, TIP_OUT_MS, TUCK_AFTER_MS, type TuckAlert, useTuck } from "./tuck";

function memory(seen = false) {
  const store = new Map<string, string>(seen ? [[TIP_KEY, "1"]] : []);
  return { getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => void store.set(key, value), store };
}

function render(storage: ReturnType<typeof memory>) {
  return renderHook(({ wanted, alert }: { wanted: boolean; alert: TuckAlert | null }) => useTuck(wanted, alert, storage), { initialProps: { wanted: false, alert: null as TuckAlert | null } });
}

describe("the island sliding into the edge", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("goes in a moment after a window lies under it, and comes out at once", () => {
    const { result, rerender } = render(memory(true));
    rerender({ wanted: true, alert: null });
    expect(result.current.tucked).toBe(false);
    act(() => void vi.advanceTimersByTime(TUCK_AFTER_MS));
    expect(result.current).toEqual({ tucked: true, tip: false, flash: null });
    rerender({ wanted: false, alert: null });
    expect(result.current.tucked).toBe(false);
  });

  it("the first time, says how to get it back before it goes in, and only once", () => {
    const storage = memory();
    const { result, rerender } = render(storage);
    rerender({ wanted: true, alert: null });
    act(() => void vi.advanceTimersByTime(TUCK_AFTER_MS));
    // Out, with the tip under it.
    expect(result.current).toMatchObject({ tucked: false, tip: true });
    expect(storage.store.get(TIP_KEY)).toBe("1");
    act(() => void vi.advanceTimersByTime(TIP_OUT_MS));
    // In, the tip still pointing at the lip.
    expect(result.current).toMatchObject({ tucked: true, tip: true });
    act(() => void vi.advanceTimersByTime(TIP_IN_MS));
    expect(result.current).toMatchObject({ tucked: true, tip: false });

    // The next start of the island knows it already.
    const again = render(storage);
    again.rerender({ wanted: true, alert: null });
    act(() => void vi.advanceTimersByTime(TUCK_AFTER_MS));
    expect(again.result.current).toMatchObject({ tucked: true, tip: false });
  });

  it("lights the lip up before a call or a notification brings it out, not when the pointer does", () => {
    const { result, rerender } = render(memory(true));
    rerender({ wanted: true, alert: null });
    act(() => void vi.advanceTimersByTime(TUCK_AFTER_MS));
    rerender({ wanted: false, alert: "call" });
    expect(result.current).toEqual({ tucked: true, tip: false, flash: "call" });
    act(() => void vi.advanceTimersByTime(FLASH_MS));
    expect(result.current).toEqual({ tucked: false, tip: false, flash: null });

    rerender({ wanted: true, alert: null });
    act(() => void vi.advanceTimersByTime(TUCK_AFTER_MS));
    rerender({ wanted: false, alert: null });
    expect(result.current).toEqual({ tucked: false, tip: false, flash: null });
  });

  it("never flashes for an island that was out anyway", () => {
    const { result, rerender } = render(memory(true));
    rerender({ wanted: false, alert: "notice" });
    expect(result.current.flash).toBeNull();
  });
});
