import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installArrowKeys } from "@/lib/arrowKeys";
import { forgetWidgetData } from "../runtime";
import type { DockWidgetDefinition } from "../types";
import { metronomeWidget, pianoWidget } from "./creative";
import { tictactoeWidget } from "./games";
import { focusWidget, timerWidget } from "./time";

/** A widget's card as in the dock, with the page's arrow keys for groups of options. */
function card(definition: DockWidgetDefinition) {
  const setConfig = vi.fn();
  const Card = definition.Card!;
  const widget = { id: `${definition.kind}-arrows`, kind: definition.kind, size: definition.defaultSize, zone: "tail" as const, index: 0, config: {} };
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <Card widget={widget} config={definition.defaults} setConfig={setConfig} size={widget.size} vertical={false} preview={false} keyboard={() => {}} closeCard={() => {}} />
    </QueryClientProvider>,
  );
  return setConfig;
}
/** Clicked with the mouse, an option keeps the focus: the next key lands on it. */
function press(radio: string, key: string) {
  const option = screen.getByRole("radio", { name: radio });
  option.focus();
  fireEvent.keyDown(option, { key });
}
const checked = () => screen.getAllByRole("radio").filter((r) => r.getAttribute("aria-checked") === "true").map((r) => r.textContent);

describe("arrow keys in a widget's card", () => {
  let stop = () => {};
  beforeEach(() => {
    // First on the page, as the dock's start does it.
    stop = installArrowKeys();
  });
  afterEach(() => {
    stop();
    vi.useRealTimers();
    forgetWidgetData();
  });

  it("shift the piano's octave only, also with a sound just chosen", () => {
    const setConfig = card(pianoWidget);
    const [sound] = checked();
    press(sound!, "ArrowRight");
    expect(checked()).toEqual([sound]);
    expect(setConfig.mock.calls.map(([patch]) => Object.keys(patch as object))).toEqual([["octave"]]);
  });

  it("set the metronome's tempo only, also with a metre just chosen", () => {
    card(metronomeWidget);
    const before = checked();
    const tempo = Number((screen.getByRole("slider", { name: "Tempo" }) as HTMLInputElement).value);
    press(before[0]!, "ArrowRight");
    expect(checked()).toEqual(before);
    expect(screen.getByRole("slider", { name: "Tempo" })).toHaveValue(String(tempo + 1));
  });

  it("choose a timer's length while it rests, but never throw away the one that runs", () => {
    const setConfig = card(timerWidget);
    press("5 min", "ArrowRight");
    expect(setConfig).toHaveBeenLastCalledWith({ minutes: 10 });
    setConfig.mockClear();
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    expect(screen.getByRole("button", { name: "Pause" })).toBeInTheDocument();
    press("10 min", "ArrowRight");
    expect(screen.getByRole("radio", { name: "15 min" })).toHaveFocus();
    expect(setConfig).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Pause" })).toBeInTheDocument();
  });

  it("don't end a focus phase that runs", () => {
    card(focusWidget);
    const phase = checked();
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    press(phase[0]!, "ArrowRight");
    expect(checked()).toEqual(phase);
    expect(screen.getByRole("button", { name: "Pause" })).toBeInTheDocument();
  });

  it("don't clear a board one is playing on", () => {
    vi.useFakeTimers();
    card(tictactoeWidget);
    const level = checked();
    press(level[0]!, "ArrowRight");
    expect(checked()).not.toEqual(level);
    fireEvent.click(screen.getByRole("button", { name: "Feld 5" }));
    const now = checked();
    press(now[0]!, "ArrowRight");
    expect(checked()).toEqual(now);
    expect(screen.getByRole("button", { name: "Feld 5: du" })).toBeInTheDocument();
  });
});
