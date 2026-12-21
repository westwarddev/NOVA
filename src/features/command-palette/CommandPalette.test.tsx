import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { defaultSettings, useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import { CommandPalette } from "./CommandPalette";

function openPalette() {
  act(() => useUi.getState().setPaletteOpen(true));
}

describe("CommandPalette", () => {
  beforeEach(() => {
    useSettings.setState(defaultSettings());
    useUi.setState({ route: "home", paletteOpen: false });
  });

  it("is closed until opened", () => {
    renderWithQuery(<CommandPalette />);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    openPalette();
    expect(screen.getByRole("dialog", { name: "Befehlspalette" })).toBeInTheDocument();
    expect(screen.getByRole("combobox")).toHaveFocus();
  });

  it("filters and runs the top result with Enter", async () => {
    renderWithQuery(<CommandPalette />);
    openPalette();

    await userEvent.type(screen.getByRole("combobox"), "einstellungen");
    expect(screen.getAllByRole("option")[0]).toHaveTextContent("Gehe zu Einstellungen");
    await userEvent.keyboard("{Enter}");

    expect(useUi.getState().route).toBe("settings");
    expect(useUi.getState().paletteOpen).toBe(false);
  });

  it("moves the selection with arrow keys", async () => {
    renderWithQuery(<CommandPalette />);
    openPalette();

    await userEvent.type(screen.getByRole("combobox"), "accent");
    const [first, second] = screen.getAllByRole("option");
    expect(first).toHaveAttribute("aria-selected", "true");

    await userEvent.keyboard("{ArrowDown}");
    expect(second).toHaveAttribute("aria-selected", "true");

    await userEvent.keyboard("{Enter}");
    expect(useSettings.getState().accent).toEqual({ kind: "preset", id: "blue" });
  });

  it("jumps to the last and first result with Ctrl+End / Ctrl+Home", async () => {
    renderWithQuery(<CommandPalette />);
    openPalette();

    const options = screen.getAllByRole("option");
    await userEvent.keyboard("{Control>}{End}{/Control}");
    expect(options[options.length - 1]).toHaveAttribute("aria-selected", "true");

    await userEvent.keyboard("{Control>}{Home}{/Control}");
    expect(options[0]).toHaveAttribute("aria-selected", "true");
  });

  it("shows an empty state and closes with Escape", async () => {
    renderWithQuery(<CommandPalette />);
    openPalette();

    await userEvent.type(screen.getByRole("combobox"), "zzzz");
    expect(screen.getByText(/Nichts gefunden für/)).toBeInTheDocument();

    await userEvent.keyboard("{Escape}");
    expect(useUi.getState().paletteOpen).toBe(false);
  });

  it.each([
    ["dock gestalten", "design", "dock"],
    ["island gestalten", "design", "island"],
    ["desktop gestalten", "design", "desktop"],
    ["taskleiste", "design", "taskbar"],
    ["glas-icons", "design", "icons"],
    ["ordner färben", "design", "folders"],
    ["doppelte", "cleanup", "duplicates"],
    ["desktop aufräumen", "cleanup", "desktop"],
    ["speicher ansehen", "cleanup", "space"],
    ["neue routine", "routines", "new"],
    ["screenshot", "discord", "screenshot"],
    ["design wählen", "home", "design"],
    // The English names still lead there.
    ["duplicate files", "cleanup", "duplicates"],
    ["glass icons", "design", "icons"],
  ])("finds “%s” and opens it at its place", async (words, route, part) => {
    useUi.setState({ route: "system", spot: null, designTab: null });
    renderWithQuery(<CommandPalette />);
    openPalette();
    await userEvent.type(screen.getByRole("combobox"), words);
    await userEvent.keyboard("{Enter}");
    const ui = useUi.getState();
    expect(ui.route).toBe(route);
    expect(route === "design" ? ui.designTab : ui.spot).toBe(part);
  });

  it("finds pages by what they were called in NOVA 1.x", async () => {
    renderWithQuery(<CommandPalette />);
    openPalette();
    for (const [words, page] of [["productivity", "Gehe zu Aufgaben & Notizen"], ["files", "Gehe zu Dateien"], ["settings", "Gehe zu Einstellungen"]] as const) {
      await userEvent.clear(screen.getByRole("combobox"));
      await userEvent.type(screen.getByRole("combobox"), words);
      expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual(expect.arrayContaining([expect.stringContaining(page)]));
    }
  });

  it("toggles the sidebar through a registered command", async () => {
    renderWithQuery(<CommandPalette />);
    openPalette();

    await userEvent.type(screen.getByRole("combobox"), "namen in der leiste");
    await userEvent.keyboard("{Enter}");
    expect(useSettings.getState().sidebarCollapsed).toBe(false);
  });
});
