import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { defaultSettings, useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import { Sidebar } from "./Sidebar";

const panel = () => screen.queryByRole("region", { name: "Mehr" });

describe("the rail", () => {
  beforeEach(() => {
    useSettings.setState(defaultSettings());
    useUi.setState({ route: "home", paletteOpen: false, moreOpen: false, pluginPage: null });
  });

  it("is slim by default and holds the four fixed areas, Mehr and the settings", () => {
    renderWithQuery(<Sidebar />);
    expect(screen.getByRole("complementary", { name: "Hauptnavigation" })).toHaveAttribute("data-collapsed", "true");
    for (const name of ["Start", "Gestalten", "Aufräumen", "Routinen", "Einstellungen"]) {
      expect(screen.getByRole("button", { name })).toBeInTheDocument();
    }
    expect(screen.getByRole("button", { name: "Mehr" })).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("button", { name: "System" })).not.toBeInTheDocument();
    // The pages reached from Gestalten have no entry of their own.
    expect(screen.queryByRole("button", { name: "NOVA Island" })).not.toBeInTheDocument();
    // Slim, every icon names itself on hover.
    expect(screen.getAllByRole("tooltip").map((tip) => tip.textContent)).toEqual(expect.arrayContaining(["Start", "Gestalten", "Aufräumen", "Routinen", "Mehr", "Einstellungen"]));
  });

  it("opens the other sections beside it, Medien and Dateien only once shown again", async () => {
    renderWithQuery(<Sidebar />);
    await userEvent.click(screen.getByRole("button", { name: "Mehr" }));
    expect(screen.getByRole("button", { name: "Mehr" })).toHaveAttribute("aria-expanded", "true");
    const more = within(panel()!);
    for (const name of ["System", "Apps", "NOVA AI", "Aufgaben & Notizen", "Discord", "Live-Infos", "Plugins"]) {
      expect(more.getByRole("button", { name })).toBeInTheDocument();
    }
    expect(more.queryByRole("button", { name: "Medien" })).not.toBeInTheDocument();
    expect(more.queryByRole("button", { name: "Dateien" })).not.toBeInTheDocument();
  });

  it("goes to a section from the panel, closes it and says on Mehr where you are", async () => {
    renderWithQuery(<Sidebar />);
    await userEvent.click(screen.getByRole("button", { name: "Mehr" }));
    await userEvent.click(within(panel()!).getByRole("button", { name: "Discord" }));

    expect(useUi.getState().route).toBe("discord");
    await waitFor(() => expect(panel()).not.toBeInTheDocument());
    const mehr = screen.getByRole("button", { name: "Mehr, gerade: Discord" });
    expect(mehr).toHaveAttribute("data-active", "true");
    expect(screen.getByRole("button", { name: "Start" })).not.toHaveAttribute("aria-current");
  });

  it("closes the panel with Escape and with a click outside", async () => {
    renderWithQuery(
      <>
        <Sidebar />
        <button type="button">Draußen</button>
      </>,
    );
    await userEvent.click(screen.getByRole("button", { name: "Mehr" }));
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(panel()).not.toBeInTheDocument());

    await userEvent.click(screen.getByRole("button", { name: "Mehr" }));
    expect(panel()).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Draußen" }));
    await waitFor(() => expect(panel()).not.toBeInTheDocument());
    expect(useUi.getState().route).toBe("home");
  });

  it("marks the active route and navigates on click", async () => {
    renderWithQuery(<Sidebar />);
    expect(screen.getByRole("button", { name: "Start" })).toHaveAttribute("aria-current", "page");

    await userEvent.click(screen.getByRole("button", { name: "Gestalten" }));

    expect(useUi.getState().route).toBe("design");
    expect(screen.getByRole("button", { name: "Gestalten" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("button", { name: "Start" })).not.toHaveAttribute("aria-current");
  });

  it("keeps Gestalten lit on the pages that are reached from it", () => {
    useUi.setState({ route: "island" });
    renderWithQuery(<Sidebar />);
    expect(screen.getByRole("button", { name: "Gestalten" })).toHaveAttribute("aria-current", "page");
  });

  it("respects hidden sections and custom order under Mehr", async () => {
    useSettings.setState({ navHidden: ["media"], navOrder: ["live", "system", "apps", "ai", "productivity", "media", "files"] });
    renderWithQuery(<Sidebar />);
    await userEvent.click(screen.getByRole("button", { name: "Mehr" }));
    const more = within(panel()!);
    expect(more.queryByRole("button", { name: "Medien" })).not.toBeInTheDocument();
    const labels = more.getAllByRole("button").map((button) => button.getAttribute("aria-label"));
    expect(labels.indexOf("Live-Infos")).toBeLessThan(labels.indexOf("System"));
  });

  it("shows the names beside the icons and hides them again, keeping the choice", async () => {
    renderWithQuery(<Sidebar />);
    const rail = screen.getByRole("complementary", { name: "Hauptnavigation" });

    await userEvent.click(screen.getByRole("button", { name: "Namen in der Leiste zeigen" }));
    expect(rail).toHaveAttribute("data-collapsed", "false");
    expect(useSettings.getState().sidebarCollapsed).toBe(false);
    // With the names there, the icons need no tooltips.
    expect(screen.queryAllByRole("tooltip")).toHaveLength(0);

    await userEvent.click(screen.getByRole("button", { name: "Leiste schmal machen" }));
    expect(useSettings.getState().sidebarCollapsed).toBe(true);
  });
});
