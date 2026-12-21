import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { DotsFace } from "./faces";
import { CLOCK_STYLE_FIELD, clockParts } from "./time";

const at = (hours: number, minutes: number, use24Hour = true) => clockParts(new Date(2026, 11, 7, hours, minutes), use24Hour, "en-US");

describe("DotsFace", () => {
  it("is offered as a clock style", () => {
    expect(CLOCK_STYLE_FIELD.options.map((option) => option.value)).toContain("dots");
  });

  it("draws every sign of the time as seven rows of dots", () => {
    const { container } = render(<DotsFace clock={at(20, 45)} />);
    // Four digits of 5 x 7 dots and a colon of 1 x 7.
    expect(container.querySelectorAll("circle")).toHaveLength(4 * 35 + 7);
    expect(screen.getByLabelText("Es ist 20:45 Uhr")).toBeInTheDocument();
  });

  it("lights the dots that make up the digits", () => {
    const { container } = render(<DotsFace clock={at(11, 11)} />);
    // A "1" has 10 lit dots, the colon 2.
    expect(container.querySelectorAll("circle.fill-fg")).toHaveLength(4 * 10 + 2);
  });

  it("shows AM and PM beside the dots on a 12-hour clock", () => {
    const { container } = render(<DotsFace clock={at(20, 5, false)} />);
    expect(screen.getByText("PM")).toBeInTheDocument();
    // "8:05": three digits and the colon.
    expect(container.querySelectorAll("circle")).toHaveLength(3 * 35 + 7);
  });
});
