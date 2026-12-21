import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { TrafficLights } from "./WindowControls";

function lights(maximized = false) {
  const actions = { onMinimize: vi.fn(), onToggleMaximize: vi.fn(), onClose: vi.fn() };
  render(<TrafficLights maximized={maximized} {...actions} />);
  return actions;
}

describe("TrafficLights", () => {
  it("keeps the order Windows users know, with close at the far right", () => {
    lights();
    expect(screen.getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual(["Minimieren", "Maximieren", "Schließen"]);
  });

  it("does what each dot says", async () => {
    const actions = lights();
    await userEvent.click(screen.getByRole("button", { name: "Minimieren" }));
    await userEvent.click(screen.getByRole("button", { name: "Maximieren" }));
    await userEvent.click(screen.getByRole("button", { name: "Schließen" }));
    expect(actions.onMinimize).toHaveBeenCalledTimes(1);
    expect(actions.onToggleMaximize).toHaveBeenCalledTimes(1);
    expect(actions.onClose).toHaveBeenCalledTimes(1);
  });

  it("offers to restore a window that fills the screen", () => {
    lights(true);
    expect(screen.getByRole("button", { name: "Wiederherstellen" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Maximieren" })).not.toBeInTheDocument();
  });

  it("goes gray while another window has the focus, and keeps working", async () => {
    const actions = { onMinimize: vi.fn(), onToggleMaximize: vi.fn(), onClose: vi.fn() };
    const { rerender } = render(<TrafficLights maximized={false} active {...actions} />);
    const dot = () => screen.getByRole("button", { name: "Schließen" }).firstElementChild as HTMLElement;
    expect(dot().className).toContain("bg-window-close");
    expect(dot().className).not.toContain("bg-white/20");

    rerender(<TrafficLights maximized={false} active={false} {...actions} />);
    expect(dot().className).toContain("bg-white/20");
    await userEvent.click(screen.getByRole("button", { name: "Schließen" }));
    expect(actions.onClose).toHaveBeenCalledTimes(1);
  });

  it("reaches every dot with the keyboard", async () => {
    const actions = lights();
    await userEvent.tab();
    expect(screen.getByRole("button", { name: "Minimieren" })).toHaveFocus();
    await userEvent.tab();
    await userEvent.tab();
    await userEvent.keyboard("{Enter}");
    expect(actions.onClose).toHaveBeenCalledTimes(1);
  });
});
