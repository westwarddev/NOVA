import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { designOf, type NovaDesign } from "@/design/design";
import { DEFAULT_DOCK_LOOK, DOCK_LIMITS, type DockLook } from "@/features/dock/types";
import { DEFAULT_ISLAND_PREFS } from "@/features/island/types";
import { useSettings } from "@/stores/settings";
import { DockWorkshop } from "./DockWorkshop";
import type { DockControls } from "./Inspector";
import { useMyDocks } from "./myDocks";

const controls = (overrides: Partial<DockControls> = {}): DockControls => ({
  enabled: true,
  desktop: true,
  onEnabled: vi.fn(),
  onPreview: vi.fn(),
  hide: "never",
  onHide: vi.fn(),
  arranged: false,
  onResetApps: vi.fn(),
  widgets: [],
  onWidgets: vi.fn(),
  onEditOnDock: vi.fn(),
  ...overrides,
});

function setup(look: Partial<DockLook> = {}, dock?: DockControls) {
  let design: NovaDesign = designOf(useSettings.getState(), DEFAULT_ISLAND_PREFS, { ...DEFAULT_DOCK_LOOK, ...look });
  const apply = vi.fn((change: (now: NovaDesign) => NovaDesign, _tag?: string) => {
    design = change(design);
    view.rerender(<DockWorkshop design={design} apply={apply} controls={dock} />);
  });
  const view = render(<DockWorkshop design={design} apply={apply} controls={dock} />);
  return { apply, current: () => design.dock, lastTag: () => apply.mock.calls.at(-1)?.[1], unmount: view.unmount };
}

const open = (area: string) => userEvent.click(screen.getByRole("tab", { name: new RegExp(`^${area}`) }));

describe("the dock in the Design Studio", () => {
  beforeEach(() => useMyDocks.setState({ docks: [] }));

  it("has five areas, each with its groups open, nothing folded away", async () => {
    setup();
    expect(screen.getAllByRole("tab").map((tab) => tab.textContent)).toEqual(["Form", "Farbe", "Symbole", "Inhalt", "Verhalten"]);
    await open("Form");
    expect(screen.getByRole("tab", { name: "Form" })).toHaveAttribute("aria-selected", "true");
    for (const group of ["Form des Docks", "Ecken des Docks", "Kante des Docks"]) expect(screen.getByRole("radiogroup", { name: group })).toBeInTheDocument();
    expect(document.querySelector("[aria-expanded]")).toBeNull();
  });

  it("rounds the corners by a preset or the slider, as far as a pill", async () => {
    const { current, lastTag } = setup();
    await open("Form");
    expect(screen.getByRole("radio", { name: "Rund" })).toHaveAttribute("aria-checked", "true");
    await userEvent.click(screen.getByRole("radio", { name: "Pille" }));
    expect(current().radius).toBe(DOCK_LIMITS.radius.max);
    expect(lastTag()).toBe("dock.radius");
    await userEvent.click(screen.getByRole("radio", { name: "Eckig" }));
    expect(current().radius).toBe(DOCK_LIMITS.radius.min);
    fireEvent.change(screen.getByRole("slider", { name: "Rundung" }), { target: { value: "30" } });
    expect(current().radius).toBe(30);
    expect(screen.getByRole("radiogroup", { name: "Ecken des Docks" }).querySelector("[aria-checked=true]")).toBeNull();
  });

  it("puts the dock at an edge, on it or floating above it", async () => {
    const { current } = setup();
    await open("Form");
    expect(screen.getByRole("slider", { name: "Abstand zum Rand" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("radio", { name: /Am Rand/ }));
    expect(current().form).toBe("edge");
    // On the edge it sits right at it: no gap to set.
    expect(screen.queryByRole("slider", { name: "Abstand zum Rand" })).toBeNull();
    await userEvent.click(within(screen.getByRole("radiogroup", { name: "Kante des Docks" })).getByRole("radio", { name: "Links" }));
    expect(current().position).toBe("left");
    // At the side it lines up at the middle or the top.
    await userEvent.click(within(screen.getByRole("radiogroup", { name: "Ausrichtung des Docks" })).getByRole("radio", { name: "Oben" }));
    expect(current().align).toBe("start");
  });

  it("chooses the material and tints the pane in the accent or a colour of one's own", async () => {
    const { current } = setup();
    await open("Farbe");
    await userEvent.click(screen.getByRole("radio", { name: /Schwarz/ }));
    expect(current().material).toBe("black");
    expect(screen.queryByRole("slider", { name: "Stärke" })).toBeNull();
    await userEvent.click(screen.getByRole("radio", { name: "Akzent" }));
    expect(current().tint).toBe("accent");
    await userEvent.click(screen.getByRole("radio", { name: "Farbe" }));
    expect(current().tint).toBe("#3a7bff");
    expect(screen.getByRole("slider", { name: "Stärke" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("switch", { name: "Leuchtrand" }));
    expect(current().rim).toBe(true);
    await userEvent.click(screen.getByRole("radio", { name: "Stark" }));
    expect(current().shadow).toBe("strong");
  });

  it("sizes the icons and marks open apps; the reflection only at the bottom", async () => {
    const { current, lastTag } = setup({ position: "right" });
    await open("Symbole");
    fireEvent.change(screen.getByRole("slider", { name: "Symbolgröße" }), { target: { value: "48" } });
    expect(current().iconSize).toBe(48);
    expect(lastTag()).toBe("dock.iconSize");
    await userEvent.click(screen.getByRole("radio", { name: "Linie" }));
    expect(current().indicator).toBe("line");
    await userEvent.click(screen.getByRole("switch", { name: "Namen unter den Symbolen" }));
    expect(current().labels).toBe(true);
    // The reflection lies on the bar's floor: only at the bottom.
    expect(screen.getByRole("switch", { name: "Spiegelung" })).toBeDisabled();
    // Without growing there is nothing to spread.
    fireEvent.change(screen.getByRole("slider", { name: "Vergrößern" }), { target: { value: "0" } });
    expect(screen.getByRole("slider", { name: "Ausbreitung" })).toBeDisabled();
  });

  it("turns parts of the bar on, and the clock's details only with the clock", async () => {
    useSettings.setState({ weatherPlace: null });
    const { current } = setup({}, controls());
    await open("Inhalt");
    expect(screen.getByRole("region", { name: "Widgets" })).toHaveTextContent("Noch keine Widgets");
    await userEvent.click(screen.getByRole("switch", { name: "Musik" }));
    await userEvent.click(screen.getByRole("switch", { name: "Papierkorb" }));
    expect(current()).toMatchObject({ music: true, trash: true });
    expect(screen.queryByText(/deinen Ort/)).toBeNull();
    await userEvent.click(screen.getByRole("switch", { name: "Wetter" }));
    expect(screen.getByText(/Wähl in NOVA unter Live-Infos deinen Ort/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("radio", { name: "Windows" }));
    expect(current().startIcon).toBe("windows");
    await userEvent.click(screen.getByRole("radio", { name: "12 h" }));
    expect(current().hour12).toBe(true);
    await userEvent.click(screen.getByRole("switch", { name: "Uhr" }));
    expect(current().clock).toBe(false);
    expect(screen.queryByRole("switch", { name: "Sekunden" })).toBeNull();
  });

  it("says when the dock makes way, and moves", async () => {
    const onHide = vi.fn();
    const { current } = setup({}, controls({ onHide }));
    await open("Verhalten");
    expect(screen.getByRole("radio", { name: "Nur bei Vollbild" })).toHaveAttribute("aria-checked", "true");
    await userEvent.click(screen.getByRole("radio", { name: "Immer" }));
    expect(onHide).toHaveBeenCalledWith("always");
    await userEvent.click(screen.getByRole("radio", { name: "Ruhig" }));
    expect(current().glide).toBe("slow");
    await userEvent.click(screen.getByRole("switch", { name: "Hüpfen beim Klick" }));
    expect(current().hop).toBe(false);
  });

  it("keeps a dock under a name and brings it back", async () => {
    const { current } = setup();
    await open("Verhalten");
    await userEvent.click(screen.getByRole("radio", { name: "Ruhig" }));
    await open("Farbe");
    await userEvent.type(screen.getByRole("textbox", { name: "Name für dieses Dock" }), "Abends");
    await userEvent.click(screen.getByRole("button", { name: "Behalten" }));
    expect(useMyDocks.getState().docks[0]).toMatchObject({ name: "Abends" });
    await open("Verhalten");
    await userEvent.click(screen.getByRole("radio", { name: "Schnell" }));
    expect(current().glide).toBe("fast");
    await open("Farbe");
    await userEvent.click(screen.getByRole("button", { name: "Abends" }));
    expect(current().glide).toBe("slow");
  });

  it("goes from area to area and from choice to choice with the arrow keys", async () => {
    const { current } = setup();
    await open("Form");
    // One tab stop for the row of areas: the open one.
    expect(screen.getAllByRole("tab").filter((tab) => tab.tabIndex === 0).map((tab) => tab.textContent)).toEqual(["Form"]);
    screen.getByRole("tab", { name: "Form" }).focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Farbe" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tab", { name: "Farbe" })).toHaveFocus();
    await userEvent.keyboard("{End}");
    expect(screen.getByRole("tab", { name: "Verhalten" })).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Form" })).toHaveAttribute("aria-selected", "true");
    // The segmented controls move as radio groups do.
    within(screen.getByRole("radiogroup", { name: "Ausrichtung des Docks" })).getByRole("radio", { name: "Mitte" }).focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(current().align).toBe("start");
    expect(within(screen.getByRole("radiogroup", { name: "Ausrichtung des Docks" })).getByRole("radio", { name: "Links" })).toHaveFocus();
    await open("Farbe");
    within(screen.getByRole("radiogroup", { name: "Schatten" })).getByRole("radio", { name: "Weich" }).focus();
    await userEvent.keyboard("{ArrowLeft}");
    expect(current().shadow).toBe("none");
  });

  it("names its widgets' count and colours in words", async () => {
    setup({}, controls({ widgets: [{ id: "weather-1", kind: "weather", size: "m", zone: "tail", index: 0, config: {} }] }));
    expect(screen.getByRole("tab", { name: "Inhalt, 1 Widget" })).toBeInTheDocument();
    await open("Inhalt");
    await userEvent.click(screen.getByRole("button", { name: /Farbe und Kachel/ }));
    const colours = screen.getByRole("radiogroup", { name: /^Farbe von / });
    expect(within(colours).getByRole("radio", { name: "Wie das Dock" })).toHaveAttribute("aria-checked", "true");
    expect(within(colours).getByRole("radio", { name: "Blau" })).toBeInTheDocument();
    expect(screen.getByRole("radiogroup", { name: /^Kachel von / })).toBeInTheDocument();
  });

  it("opens the area last open again", async () => {
    const first = setup();
    await open("Symbole");
    first.unmount();
    setup();
    expect(screen.getByRole("tab", { name: "Symbole" })).toHaveAttribute("aria-selected", "true");
  });
});
