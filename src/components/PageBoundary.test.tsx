import { fireEvent, render, screen } from "@testing-library/react";
import type { ComponentProps } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PageBoundary } from "./PageBoundary";

function Broken(): never {
  throw new Error("boom");
}

beforeEach(() => {
  sessionStorage.clear();
  vi.useFakeTimers();
  vi.spyOn(console, "error").mockImplementation(() => {});
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const show = (props: Partial<ComponentProps<typeof PageBoundary>> = {}) => {
  const reload = vi.fn();
  const onDown = vi.fn();
  render(
    <PageBoundary page="dock" text="Das Dock hat gerade ein Problem." reload={reload} onDown={onDown} {...props}>
      <Broken />
    </PageBoundary>,
  );
  return { reload, onDown };
};

describe("a page that fails", () => {
  it("loads again by itself the first time, without a word", () => {
    const { reload, onDown } = show();
    expect(reload).toHaveBeenCalledTimes(1);
    expect(onDown).not.toHaveBeenCalled();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("says so in one line when it fails again right away", () => {
    show();
    const { reload, onDown } = show();
    expect(reload).not.toHaveBeenCalled();
    expect(onDown).toHaveBeenCalledWith(screen.getByRole("alert"));
    expect(screen.getByRole("alert")).toHaveTextContent("Das Dock hat gerade ein Problem.");
    fireEvent.click(screen.getByRole("button", { name: "Neu laden" }));
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it("starts over when the last time is long ago", () => {
    show();
    vi.advanceTimersByTime(61_000);
    expect(show().reload).toHaveBeenCalledTimes(1);
  });

  it("tries again by itself where nobody could click", () => {
    show();
    const { reload } = show({ text: undefined, retryAfter: 60_000 });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(reload).not.toHaveBeenCalled();
    vi.advanceTimersByTime(60_000);
    expect(reload).toHaveBeenCalledTimes(1);
  });
});
