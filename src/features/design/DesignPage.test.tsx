import { act, fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { accentOf, DESIGN_PRESETS, presetOf } from "@/design/design";
import { LOOKS } from "@/design/looks";
import { defaultSettings, useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import DesignPage, { HINT_KEY } from "./DesignPage";
import { useMyDesigns } from "./studio/myDesigns";
import { forgetDesignMemory } from "./studio/useDesign";

const NOVA2 = DESIGN_PRESETS.find((p) => p.id === "nova2")!;
const NOVA2_LOOK = LOOKS.find((l) => l.id === "nova2")!.settings;

function stageOf() {
  return document.querySelector<HTMLElement>("[data-surface='window']")!.closest<HTMLElement>(".isolate")!;
}

describe("Gestalten: the Design Studio", () => {
  beforeEach(() => {
    useSettings.setState({ ...defaultSettings(), ...NOVA2_LOOK });
    useUi.setState({ route: "design", settingsSection: null, moreOpen: false, pluginPage: null });
    useMyDesigns.setState({ designs: [] });
    forgetDesignMemory();
    localStorage.removeItem(HINT_KEY);
  });

  it("shows the desktop in miniature and opens a surface in the inspector on a click", async () => {
    renderWithQuery(<DesignPage />);
    expect(screen.getByRole("tab", { name: "Stil" })).toHaveAttribute("aria-selected", "true");
    await userEvent.click(screen.getByRole("button", { name: "Dock gestalten" }));
    expect(screen.getByRole("tab", { name: "Dock" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("button", { name: "Dock gestalten" })).toHaveAttribute("aria-pressed", "true");
    // The dock opens on its form, with the corners at hand.
    expect(await screen.findByRole("radiogroup", { name: "Ecken des Docks" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("tab", { name: "Island" }));
    expect(screen.getByRole("button", { name: "Island gestalten" })).toHaveAttribute("aria-pressed", "true");
  });

  it("opens where somebody asked to: the dock, or Windows' taskbar, also while it is open", async () => {
    localStorage.setItem("nova.studio.bar", "nova");
    useUi.getState().openDesign("taskbar");
    renderWithQuery(<DesignPage />);
    const bar = (name: string) => within(screen.getByRole("radiogroup", { name: "Welche Leiste" })).getByRole("radio", { name });
    expect(screen.getByRole("tab", { name: "Dock" })).toHaveAttribute("aria-selected", "true");
    expect(bar("Windows-Taskleiste")).toBeChecked();
    act(() => useUi.getState().openDesign("dock"));
    expect(bar("NOVA-Dock")).toBeChecked();
    expect(useUi.getState().designTab).toBeNull();
  });

  it("goes from tab to tab with the arrow keys; the row is one tab stop", async () => {
    renderWithQuery(<DesignPage />);
    const row = within(screen.getByRole("tablist", { name: "Was du gestaltest" }));
    const tab = (name: string) => row.getByRole("tab", { name });
    const stops = () => row.getAllByRole("tab").filter((item) => item.tabIndex === 0).map((item) => item.textContent);
    expect(stops()).toEqual(["Stil"]);
    tab("Stil").focus();
    for (const [key, to] of [
      ["{ArrowRight}", "Island"],
      ["{End}", "Fenster"],
      ["{ArrowRight}", "Stil"],
      ["{ArrowLeft}", "Fenster"],
      ["{ArrowLeft}", "Desktop"],
      ["{ArrowLeft}", "Dock"],
      ["{Home}", "Stil"],
    ] as const) {
      await userEvent.keyboard(key);
      expect(tab(to)).toHaveAttribute("aria-selected", "true");
      expect(tab(to)).toHaveFocus();
      expect(stops()).toEqual([to]);
    }
    // Its surface is picked on the stage, too.
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("button", { name: "Island gestalten" })).toHaveAttribute("aria-pressed", "true");
  });

  it("marks the design NOVA wears and puts another on with one click, everywhere", async () => {
    renderWithQuery(<DesignPage />);
    expect(screen.getByRole("button", { name: "Design NOVA 2.0, aktiv" })).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(screen.getByRole("button", { name: "Design Kiln" }));
    expect(screen.getByRole("button", { name: "Design Kiln, aktiv" })).toBeInTheDocument();
    // The window took it at once: its accent is Kiln's ember.
    const kiln = DESIGN_PRESETS.find((p) => p.id === "kiln")!.design;
    expect(useSettings.getState().accent).toEqual(kiln.window.accent);
    // And it can be taken back.
    await userEvent.click(screen.getByRole("button", { name: /^Rückgängig/ }));
    expect(screen.getByRole("button", { name: "Design NOVA 2.0, aktiv" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Wiederholen/ })).toBeEnabled();
  });

  it("shows a design on the stage while the pointer rests on it, without putting it on", async () => {
    vi.useFakeTimers();
    try {
      renderWithQuery(<DesignPage />);
      fireEvent.pointerEnter(screen.getByRole("button", { name: "Design Aurora" }));
      act(() => void vi.advanceTimersByTime(200));
      expect(within(stageOf()).getByText("Vorschau: Aurora")).toBeInTheDocument();
      expect(presetOf({ window: NOVA2_LOOK, island: NOVA2.design.island, dock: NOVA2.design.dock })?.id).toBe("nova2");
      expect(useSettings.getState().accent).toEqual(NOVA2_LOOK.accent);
      fireEvent.pointerLeave(screen.getByRole("button", { name: "Design Aurora" }).closest(".snap-x")!);
      expect(within(stageOf()).queryByText("Vorschau: Aurora")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("changes the accent of every surface from the style tab", async () => {
    renderWithQuery(<DesignPage />);
    await userEvent.click(screen.getByRole("radio", { name: "Polarlicht" }));
    expect(useSettings.getState().accent).toEqual({ kind: "custom", color: "#7ef0d4" });
    expect(stageOf().style.getPropertyValue("--color-accent")).toBe("#7ef0d4");
  });

  it("surprises with a new design, and shows the one before while held", async () => {
    renderWithQuery(<DesignPage />);
    const before = accentOf({ window: useSettings.getState() as never, island: NOVA2.design.island, dock: NOVA2.design.dock });
    await userEvent.click(screen.getByRole("button", { name: /Überrasch mich/ }));
    expect(useSettings.getState().accent).not.toEqual(NOVA2_LOOK.accent);
    // Changed from NOVA 2.0, which it started from.
    expect(screen.getByText(/NOVA 2.0, von dir angepasst/)).toBeInTheDocument();
    const held = screen.getByRole("button", { name: "Vorher" });
    fireEvent.pointerDown(held);
    expect(within(stageOf()).getByText("Vorher")).toBeInTheDocument();
    expect(stageOf().style.getPropertyValue("--color-accent")).toBe(before);
    fireEvent.pointerUp(held);
    expect(within(stageOf()).queryByText("Vorher")).toBeNull();
  });

  it("keeps the current design under a name, and lets it go again", async () => {
    renderWithQuery(<DesignPage />);
    await userEvent.click(screen.getByRole("button", { name: /Als eigenes Design speichern/ }));
    await userEvent.type(screen.getByLabelText("Wie soll es heißen?"), "Mein Abend{Enter}");
    expect(useMyDesigns.getState().designs.map((d) => d.name)).toEqual(["Mein Abend"]);
    expect(screen.getByRole("button", { name: "Design Mein Abend, aktiv" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Mein Abend löschen" }));
    expect(useMyDesigns.getState().designs).toEqual([]);
  });

  it("says once how it works, and not again after a surface was picked", async () => {
    const { unmount } = renderWithQuery(<DesignPage />);
    expect(screen.getByRole("note")).toHaveTextContent("Klick auf die Island");
    await userEvent.click(screen.getByRole("button", { name: "Fenster gestalten" }));
    expect(screen.queryByRole("note")).toBeNull();
    unmount();
    renderWithQuery(<DesignPage />);
    expect(screen.queryByRole("note")).toBeNull();
  });

  it("knows the design it started from, says it was changed and goes back to it", async () => {
    renderWithQuery(<DesignPage />);
    await userEvent.click(screen.getByRole("button", { name: "Design Kiln" }));
    await userEvent.click(screen.getByRole("radio", { name: "Polarlicht" }));
    expect(screen.getByText(/Kiln, von dir angepasst/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Design Kiln/ })).toHaveTextContent("Angepasst");
    await userEvent.click(screen.getByRole("button", { name: "Zurück zu Kiln" }));
    expect(screen.getByRole("button", { name: "Design Kiln, aktiv" })).toBeInTheDocument();
  });

  it("changes a picked surface by its grip, also with the keyboard", async () => {
    renderWithQuery(<DesignPage />);
    await userEvent.click(screen.getByRole("button", { name: "Dock gestalten" }));
    const grip = screen.getByRole("slider", { name: "Symbolgröße: ziehen" });
    expect(grip).toHaveAttribute("aria-valuenow", "40");
    fireEvent.keyDown(grip, { key: "ArrowUp" });
    expect(screen.getByRole("slider", { name: "Symbolgröße: ziehen" })).toHaveAttribute("aria-valuenow", "41");
    await userEvent.click(screen.getByRole("button", { name: "Fenster gestalten" }));
    fireEvent.keyDown(screen.getByRole("slider", { name: "Ecken: ziehen" }), { key: "ArrowDown" });
    expect(useSettings.getState().cornerScale).toBe(NOVA2_LOOK.cornerScale - 1);
  });

  it("lets the island show other moments, and the stage another background", async () => {
    renderWithQuery(<DesignPage />);
    expect(screen.queryByRole("radiogroup", { name: "Was die Island auf der Bühne zeigt" })).toBeNull();
    await userEvent.click(screen.getByRole("tab", { name: "Island" }));
    await userEvent.click(screen.getByRole("radio", { name: "Anruf" }));
    expect(screen.getByRole("radio", { name: "Anruf" })).toHaveAttribute("aria-checked", "true");
    await userEvent.click(screen.getByRole("radio", { name: "Hell" }));
    expect(screen.getByRole("radio", { name: "Hell" })).toHaveAttribute("aria-checked", "true");
  });

  it("gives the window the desktop's own wallpaper as background", async () => {
    renderWithQuery(<DesignPage />);
    await userEvent.click(screen.getByRole("tab", { name: "Fenster" }));
    await userEvent.click(await screen.findByRole("radio", { name: "Dein Desktop-Hintergrund" }));
    expect(useSettings.getState()).toMatchObject({ wallpaperBackdrop: true, backdropGradient: null });
    await userEvent.click(screen.getByRole("radio", { name: "Kiln" }));
    expect(useSettings.getState().wallpaperBackdrop).toBe(false);
  });

  it("leads to the other designers", async () => {
    renderWithQuery(<DesignPage />);
    await userEvent.click(screen.getByRole("button", { name: "Island gestalten" }));
    await userEvent.click(await screen.findByRole("button", { name: /^Island im Detail/ }));
    expect(useUi.getState().route).toBe("island");
    useUi.setState({ route: "design" });
    await userEvent.click(screen.getByRole("button", { name: /^Widgets/ }));
    expect(useUi.getState().route).toBe("studio");
  });
});
