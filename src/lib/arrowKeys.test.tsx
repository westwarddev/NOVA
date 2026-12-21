import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installArrowKeys } from "./arrowKeys";

function Group({ onPick = () => {}, focusOnly = false }: { onPick?: (value: string) => void; focusOnly?: boolean }) {
  const [value, setValue] = useState("a");
  return (
    <div role="radiogroup" aria-label="Farbe" data-arrows={focusOnly ? "focus" : undefined}>
      {["a", "b", "c", "d"].map((name) => (
        <button
          key={name}
          type="button"
          role="radio"
          aria-checked={value === name}
          disabled={name === "c"}
          onClick={() => {
            setValue(name);
            onPick(name);
          }}
        >
          {name}
        </button>
      ))}
    </div>
  );
}

describe("arrow keys for every group", () => {
  let stop = () => {};
  beforeEach(() => {
    stop = installArrowKeys();
  });
  afterEach(() => stop());

  const radio = (name: string) => screen.getByRole("radio", { name });

  it("moves and chooses, goes round, and passes by what can't be chosen", () => {
    render(<Group />);
    radio("a").focus();
    fireEvent.keyDown(radio("a"), { key: "ArrowRight" });
    expect(radio("b")).toHaveFocus();
    expect(radio("b")).toBeChecked();
    fireEvent.keyDown(radio("b"), { key: "ArrowDown" });
    expect(radio("d")).toBeChecked();
    fireEvent.keyDown(radio("d"), { key: "ArrowRight" });
    expect(radio("a")).toBeChecked();
    fireEvent.keyDown(radio("a"), { key: "End" });
    expect(radio("d")).toHaveFocus();
    fireEvent.keyDown(radio("d"), { key: "Home" });
    expect(radio("a")).toHaveFocus();
  });

  it("only moves the focus where choosing has consequences", () => {
    const onPick = vi.fn();
    render(<Group onPick={onPick} focusOnly />);
    radio("a").focus();
    fireEvent.keyDown(radio("a"), { key: "ArrowRight" });
    expect(radio("b")).toHaveFocus();
    expect(radio("a")).toBeChecked();
    expect(onPick).not.toHaveBeenCalled();
  });

  it("heeds a mark around the group: only the focus, or not at all – the nearest counts", () => {
    const onPick = vi.fn();
    const { rerender } = render(
      <div data-arrows="off">
        <Group onPick={onPick} />
      </div>,
    );
    radio("a").focus();
    // The arrow is left to whoever it belongs to there.
    expect(fireEvent.keyDown(radio("a"), { key: "ArrowRight" })).toBe(true);
    expect(radio("a")).toHaveFocus();
    rerender(
      <div data-arrows="focus">
        <Group onPick={onPick} />
      </div>,
    );
    fireEvent.keyDown(radio("a"), { key: "ArrowRight" });
    expect(radio("b")).toHaveFocus();
    expect(onPick).not.toHaveBeenCalled();
    cleanup();
    render(
      <div data-arrows="off">
        <Group onPick={onPick} focusOnly />
      </div>,
    );
    radio("a").focus();
    fireEvent.keyDown(radio("a"), { key: "ArrowRight" });
    expect(radio("b")).toHaveFocus();
    expect(onPick).not.toHaveBeenCalled();
  });

  it("leaves other keys, shortcuts, other elements and groups with their own keys alone", () => {
    const onPick = vi.fn();
    render(
      <>
        <Group onPick={onPick} />
        <input aria-label="Text" />
        <div role="tablist" onKeyDown={(event) => event.preventDefault()}>
          <button type="button" role="tab" onClick={() => onPick("tab 1")}>
            eins
          </button>
          <button type="button" role="tab" onClick={() => onPick("tab 2")}>
            zwei
          </button>
        </div>
      </>,
    );
    expect(fireEvent.keyDown(radio("a"), { key: "ArrowRight", ctrlKey: true })).toBe(true);
    expect(fireEvent.keyDown(radio("a"), { key: "x" })).toBe(true);
    expect(fireEvent.keyDown(screen.getByLabelText("Text"), { key: "ArrowRight" })).toBe(true);
    fireEvent.keyDown(screen.getByRole("tab", { name: "eins" }), { key: "ArrowRight" });
    expect(onPick).not.toHaveBeenCalled();
  });
});
