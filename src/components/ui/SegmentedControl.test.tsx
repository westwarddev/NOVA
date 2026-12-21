import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { SegmentedControl } from "./SegmentedControl";

type Size = "s" | "m" | "l" | "xl";
interface SizeOption {
  value: Size;
  label: string;
  disabled?: boolean;
}
const SIZES: readonly SizeOption[] = [
  { value: "s", label: "Klein" },
  { value: "m", label: "Mittel" },
  { value: "l", label: "Groß" },
  { value: "xl", label: "Riesig" },
];
const without = (...values: Size[]) => SIZES.map((size) => ({ ...size, disabled: values.includes(size.value) }));

/** Between two other buttons, as Tab meets it on a page. */
function setup(start: Size, options = SIZES) {
  const onChange = vi.fn();
  function Page() {
    const [value, setValue] = useState<Size>(start);
    return (
      <>
        <button type="button">davor</button>
        <SegmentedControl
          label="Größe"
          value={value}
          options={options}
          onChange={(next) => {
            onChange(next);
            setValue(next);
          }}
        />
        <button type="button">danach</button>
      </>
    );
  }
  render(<Page />);
  return onChange;
}
const radio = (name: string) => screen.getByRole("radio", { name });
const tabStops = () => screen.getAllByRole("radio").filter((r) => r.tabIndex === 0).map((r) => r.textContent);

describe("SegmentedControl", () => {
  it("is one tab stop: the chosen option", async () => {
    setup("m");
    expect(screen.getByRole("radiogroup", { name: "Größe" })).toBeInTheDocument();
    expect(tabStops()).toEqual(["Mittel"]);
    await userEvent.tab();
    await userEvent.tab();
    expect(radio("Mittel")).toHaveFocus();
    await userEvent.tab();
    expect(screen.getByRole("button", { name: "danach" })).toHaveFocus();
    await userEvent.tab({ shift: true });
    expect(radio("Mittel")).toHaveFocus();
  });

  it("chooses by click, and the tab stop follows", async () => {
    const onChange = setup("m");
    await userEvent.click(radio("Riesig"));
    expect(onChange).toHaveBeenCalledExactlyOnceWith("xl");
    expect(radio("Riesig")).toHaveAttribute("aria-checked", "true");
    expect(tabStops()).toEqual(["Riesig"]);
  });

  it("moves the choice and the focus with the arrow keys, round the ends, and with Home and End", async () => {
    const onChange = setup("m");
    radio("Mittel").focus();
    const steps: [key: string, to: string][] = [
      ["{ArrowRight}", "Groß"],
      ["{ArrowDown}", "Riesig"],
      ["{ArrowRight}", "Klein"],
      ["{ArrowLeft}", "Riesig"],
      ["{ArrowUp}", "Groß"],
      ["{Home}", "Klein"],
      ["{End}", "Riesig"],
    ];
    for (const [key, to] of steps) {
      await userEvent.keyboard(key);
      expect(radio(to)).toHaveFocus();
      expect(radio(to)).toHaveAttribute("aria-checked", "true");
      expect(tabStops()).toEqual([to]);
    }
    expect(onChange).toHaveBeenCalledTimes(steps.length);
  });

  it("passes disabled options by", async () => {
    const onChange = setup("m", without("s", "l"));
    radio("Mittel").focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(radio("Riesig")).toHaveFocus();
    await userEvent.keyboard("{ArrowRight}");
    expect(radio("Mittel")).toHaveFocus();
    await userEvent.keyboard("{End}{Home}");
    expect(radio("Mittel")).toHaveFocus();
    await userEvent.click(radio("Klein"));
    expect(onChange.mock.calls.flat()).toEqual(["xl", "m", "xl", "m"]);
  });

  it("stays reachable when the chosen option is disabled or none is chosen", () => {
    setup("s", without("s"));
    expect(tabStops()).toEqual(["Mittel"]);
    expect(radio("Klein")).toHaveAttribute("aria-checked", "true");
  });

  it("leaves other keys and shortcuts alone, and does nothing with nowhere to go", async () => {
    const onChange = setup("m", without("s", "l", "xl"));
    radio("Mittel").focus();
    await userEvent.keyboard("{ArrowRight}{Home}{End}{Escape}a");
    await userEvent.keyboard("{Control>}{ArrowRight}{/Control}{Alt>}{ArrowLeft}{/Alt}");
    expect(onChange).not.toHaveBeenCalled();
    expect(radio("Mittel")).toHaveFocus();
  });

  it("only goes to an option that asks first: Enter or Space choose it", async () => {
    const onChange = setup("s", SIZES.map((size) => ({ ...size, asks: size.value === "xl" })));
    expect(radio("Riesig")).toHaveAttribute("aria-haspopup", "dialog");
    radio("Klein").focus();
    await userEvent.keyboard("{ArrowLeft}");
    expect(radio("Riesig")).toHaveFocus();
    expect(onChange).not.toHaveBeenCalled();
    await userEvent.keyboard("{ArrowLeft}{ArrowRight}");
    expect(radio("Riesig")).toHaveFocus();
    expect(onChange.mock.calls.flat()).toEqual(["l"]);
    await userEvent.keyboard("{Enter}");
    expect(onChange.mock.calls.flat()).toEqual(["l", "xl"]);
  });

  it("moves on from where the focus is while a choice is still being kept", async () => {
    // The value follows only once it is saved (as with NOVA's own preferences).
    const onChange = vi.fn();
    render(<SegmentedControl label="Größe" value="s" options={SIZES} onChange={onChange} />);
    radio("Klein").focus();
    await userEvent.keyboard("{ArrowRight}{ArrowRight}{ArrowLeft}{ArrowLeft}");
    expect(onChange.mock.calls.flat()).toEqual(["m", "l", "m", "s"]);
    expect(radio("Klein")).toHaveFocus();
  });
});
