import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { flushDashboardSaves, useDashboard } from "@/features/dashboard/store";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import HomePage from "./HomePage";
import { useStartDesign } from "./start/design";

function activeWidgets() {
  const { layouts, activeId } = useDashboard.getState();
  return layouts.find((l) => l.id === activeId)!.widgets;
}

describe("Home customize mode", () => {
  beforeEach(async () => {
    // The widget dashboard is the Start design "Übersicht".
    useStartDesign.setState({ design: "overview" });
    useDashboard.setState({ status: "idle", layouts: [], activeId: "", editing: false, lastRemoved: null, storageError: null });
    await useDashboard.getState().load();
  });

  it("shows the designs to choose from when somebody asked for them", async () => {
    useUi.getState().openAt("home", "design");
    renderWithQuery(<HomePage />);
    expect(await screen.findByRole("dialog", { name: "Design der Startseite" })).toBeInTheDocument();
    expect(useUi.getState().spot).toBeNull();
  });

  it("adds, configures, moves, removes and restores a widget", async () => {
    const user = userEvent.setup();
    renderWithQuery(<HomePage />);

    await user.click(screen.getByRole("button", { name: "Anpassen" }));
    expect(screen.getAllByRole("group", { name: /Pfeiltasten verschieben/ })).toHaveLength(5);

    await user.click(screen.getByRole("button", { name: "Widget hinzufügen" }));
    await user.click(within(screen.getByRole("dialog", { name: "Widget hinzufügen" })).getByRole("button", { name: /Weltuhr/ }));
    expect(activeWidgets().at(-1)?.widgetId).toBe("clock");

    await user.click(screen.getByRole("button", { name: "Einstellungen für Weltuhr" }));
    const settings = screen.getByRole("dialog", { name: "Einstellungen für Weltuhr" });
    await user.selectOptions(within(settings).getByLabelText("Zeitzone"), "Asia/Tokyo");
    expect(activeWidgets().at(-1)?.config).toEqual({ timeZone: "Asia/Tokyo" });
    await user.click(within(settings).getByRole("button", { name: "Fertig" }));
    // Gone, and the focus is back where it came from (a moment after the dialog left the page).
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: "Einstellungen für Weltuhr" })).toHaveFocus());

    // Keyboard move and resize.
    const overlay = screen.getByRole("group", { name: /^Weltuhr, 4 mal 2/ });
    overlay.focus();
    await user.keyboard("{ArrowLeft}");
    expect(activeWidgets().at(-2)?.widgetId).toBe("clock");
    await user.keyboard("{Shift>}{ArrowRight}{/Shift}");
    expect(activeWidgets().find((w) => w.widgetId === "clock")).toMatchObject({ w: 5, h: 2 });

    await user.click(screen.getByRole("button", { name: "Weltuhr entfernen" }));
    expect(activeWidgets().some((w) => w.widgetId === "clock")).toBe(false);
    await user.click(screen.getByRole("button", { name: "Entfernen rückgängig" }));
    expect(activeWidgets().some((w) => w.widgetId === "clock")).toBe(true);

    await user.click(screen.getByRole("button", { name: "Fertig" }));
    expect(useDashboard.getState().editing).toBe(false);
    await flushDashboardSaves();
    // Many real interactions; generous timeout for slower machines.
  }, 20_000);

  it("exits customize mode with Escape", async () => {
    const user = userEvent.setup();
    renderWithQuery(<HomePage />);
    await user.click(screen.getByRole("button", { name: "Anpassen" }));
    await user.keyboard("{Escape}");
    expect(useDashboard.getState().editing).toBe(false);
  });

  it("creates and switches to a new empty layout", async () => {
    const user = userEvent.setup();
    renderWithQuery(<HomePage />);

    await user.click(screen.getByRole("button", { name: /Layout wechseln/ }));
    await user.click(screen.getByRole("menuitem", { name: "Neues Layout …" }));
    const dialog = screen.getByRole("dialog", { name: "Neues Layout" });
    await user.type(within(dialog).getByLabelText("Name"), "Gaming");
    await user.click(within(dialog).getByText("Leer"));
    await user.click(within(dialog).getByRole("button", { name: "Layout anlegen" }));

    expect(await screen.findByText("„Gaming“ ist leer")).toBeInTheDocument();
    expect(useDashboard.getState().layouts.map((l) => l.name)).toEqual(["Standard", "Gaming"]);

    await user.click(screen.getByRole("button", { name: /Layout wechseln/ }));
    await user.click(screen.getByRole("menuitemradio", { name: "Standard" }));
    expect(screen.queryByText("„Gaming“ ist leer")).not.toBeInTheDocument();
    await flushDashboardSaves();
  });

  it("asks before deleting a layout", async () => {
    const user = userEvent.setup();
    useDashboard.getState().createLayout("Temporary", "empty");
    renderWithQuery(<HomePage />);

    await user.click(screen.getByRole("button", { name: /Layout wechseln/ }));
    await user.click(screen.getByRole("menuitem", { name: "„Temporary“ löschen …" }));
    expect(useDashboard.getState().layouts).toHaveLength(2);
    await user.click(within(screen.getByRole("dialog", { name: "„Temporary“ löschen?" })).getByRole("button", { name: "Layout löschen" }));
    expect(useDashboard.getState().layouts.map((l) => l.name)).toEqual(["Standard"]);
    await flushDashboardSaves();
  });
});
