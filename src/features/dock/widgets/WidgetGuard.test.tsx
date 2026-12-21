import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { WidgetGuard } from "./WidgetGuard";

let broken = true;
function Wobbly() {
  if (broken) throw new Error("boom");
  return <p>läuft</p>;
}

beforeEach(() => {
  broken = true;
  vi.spyOn(console, "error").mockImplementation(() => {});
});
afterEach(() => vi.restoreAllMocks());

describe("a widget that fails", () => {
  it("takes nothing else down, says so in its tile and loads again on a click", () => {
    const openCard = vi.fn();
    render(
      <div onClick={openCard}>
        <WidgetGuard name="Wetter" as="tile">
          <Wobbly />
        </WidgetGuard>
        <p>der Rest</p>
      </div>,
    );
    expect(screen.getByText("der Rest")).toBeInTheDocument();
    const again = screen.getByRole("button", { name: "Wetter neu laden" });
    broken = false;
    fireEvent.click(again);
    expect(screen.getByText("läuft")).toBeInTheDocument();
    expect(openCard).not.toHaveBeenCalled();
  });

  it("says it in a card with a button, and nothing where nobody looks", () => {
    const { rerender } = render(
      <WidgetGuard key="card" name="Wetter" as="card">
        <Wobbly />
      </WidgetGuard>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Dieses Widget klemmt gerade.");
    expect(screen.getByRole("button", { name: "Neu laden" })).toBeInTheDocument();
    rerender(
      <WidgetGuard key="nothing" name="Wetter" as="nothing">
        <Wobbly />
      </WidgetGuard>,
    );
    expect(document.body).toHaveTextContent("");
  });
});
