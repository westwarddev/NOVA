import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { DockAppsTip, DockBehavior } from "./DockWorkshop";
import { type DockControls, DockOnDesktop } from "./Inspector";

const controls = (overrides: Partial<DockControls> = {}): DockControls => ({
  enabled: false,
  desktop: true,
  onEnabled: vi.fn(),
  onPreview: vi.fn(),
  hide: "never",
  onHide: vi.fn(),
  arranged: false,
  onResetApps: vi.fn(),
  ...overrides,
});

describe("the dock on the desktop, from the Design Studio", () => {
  it("asks before taking the taskbar's place, and gives it back without asking", async () => {
    const onEnabled = vi.fn();
    const { rerender } = render(<DockOnDesktop {...controls({ onEnabled })} />);
    await userEvent.click(screen.getByRole("switch", { name: "Dock statt Taskleiste" }));
    expect(onEnabled).not.toHaveBeenCalled();
    expect(await screen.findByText("Dock statt Taskleiste?")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Dock einschalten" }));
    expect(onEnabled).toHaveBeenCalledWith(true);

    rerender(<DockOnDesktop {...controls({ enabled: true, onEnabled })} />);
    expect(screen.getByText(/Ersetzt gerade die Taskleiste/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("switch", { name: "Dock statt Taskleiste" }));
    expect(onEnabled).toHaveBeenLastCalledWith(false);
    // While it has the taskbar's place there is nothing to preview.
    expect(screen.queryByRole("button", { name: /auf dem Desktop zeigen/ })).toBeNull();
  });

  it("shows it on the desktop for a moment, and says it", async () => {
    const onPreview = vi.fn();
    render(<DockOnDesktop {...controls({ onPreview })} />);
    await userEvent.click(screen.getByRole("button", { name: "10 Sekunden auf dem Desktop zeigen" }));
    expect(onPreview).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: /Auf dem Desktop, 10 Sekunden/ })).toBeDisabled();
  });

  it("lets the dock make way for windows once it has the taskbar's place, and says how", async () => {
    const onHide = vi.fn();
    // In "Verhalten": the choice is there before the dock is on, with a word that it waits for it.
    const { rerender } = render(<DockBehavior {...controls({ onHide })} />);
    expect(screen.getByText(/Gilt, sobald das Dock die Taskleiste ersetzt/)).toBeInTheDocument();
    rerender(<DockBehavior {...controls({ enabled: true, onHide })} />);
    expect(screen.queryByText(/Gilt, sobald/)).toBeNull();
    // "Never" is named for what it does: away only for full screen games and videos.
    const never = screen.getByRole("radio", { name: "Nur bei Vollbild" });
    expect(never).toHaveAttribute("aria-checked", "true");
    expect(never).toHaveAccessibleDescription(/Fenster enden darüber wie bei der Taskleiste. Nur Spiele und Videos im Vollbild blenden es aus/);
    expect(screen.getByRole("radio", { name: "Bei Fenstern" })).toHaveAccessibleDescription(/Die Maus am Rand holt es zurück/);
    expect(screen.getByRole("radio", { name: "Immer" })).toHaveAccessibleDescription(/an den Bildschirmrand fährst/);
    await userEvent.click(screen.getByRole("radio", { name: "Bei Fenstern" }));
    expect(onHide).toHaveBeenCalledWith("smart");
    rerender(<DockBehavior {...controls({ enabled: true, hide: "smart", onHide })} />);
    expect(screen.getByRole("radio", { name: "Bei Fenstern" })).toHaveAttribute("aria-checked", "true");
    // The arrow keys move the choice, as in any radio group.
    await userEvent.keyboard("{ArrowDown}");
    expect(onHide).toHaveBeenLastCalledWith("always");
  });

  it("explains the dock's apps, and brings back the taskbar's once they were arranged", async () => {
    const onResetApps = vi.fn();
    const { rerender } = render(<DockAppsTip {...controls({ onResetApps })} />);
    expect(screen.getByText(/Apps ziehen zum Sortieren/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Apps wie in der Taskleiste" })).toBeNull();
    rerender(<DockAppsTip {...controls({ arranged: true, onResetApps })} />);
    await userEvent.click(screen.getByRole("button", { name: "Apps wie in der Taskleiste" }));
    expect(onResetApps).toHaveBeenCalledOnce();
  });

  it("is only there in the NOVA app", () => {
    render(
      <>
        <DockOnDesktop {...controls({ desktop: false })} />
        <DockBehavior {...controls({ desktop: false })} />
        <DockAppsTip {...controls({ desktop: false })} />
      </>,
    );
    expect(screen.getByRole("switch", { name: "Dock statt Taskleiste" })).toBeDisabled();
    expect(screen.getByText(/nur in der NOVA-App/)).toBeInTheDocument();
    expect(screen.queryByRole("radiogroup", { name: "Dock ausblenden" })).toBeNull();
    expect(screen.queryByText(/Apps ziehen zum Sortieren/)).toBeNull();
  });
});
