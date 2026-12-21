import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useNotifications } from "@/features/notifications/store";
import { callNative } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import type { Automation } from "./api";
import RoutinesPage from "./RoutinesPage";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn() }));
vi.mock("@/features/memory/MemoryManager", () => ({ MemoryManager: () => <p>Erinnerungen</p> }));

const native = vi.mocked(callNative);
const calls = (command: string) => native.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

const automation = (): Automation => ({
  routines: [
    { id: "a", name: "Gaming-Modus", steps: [{ tool: "end_process", input: { process: "chrome" } }, { tool: "app_volume", input: { action: "set", program: "discord", level: 30 } }], prompt: null, time: null, days: [], enabled: true, onStart: false, delaySeconds: 30 },
    { id: "b", name: "Guten Morgen", steps: [], prompt: "Sag mir das Wetter.", time: "07:30", days: [1, 2, 3, 4, 5], enabled: true, onStart: false, delaySeconds: 30 },
    { id: "c", name: "Feierabend", steps: [{ tool: "power", input: { action: "shutdown" } }], prompt: null, time: "23:30", days: [], enabled: false, onStart: false, delaySeconds: 30 },
  ],
  watchers: [
    { id: "w1", say: "Fertig geladen!", condition: { type: "downloadsDone" }, repeat: false, routine: null },
    { id: "w2", say: "", condition: { type: "programStarts", program: "minecraft" }, repeat: true, routine: "Gaming-Modus" },
  ],
});

function desktop(answers: Record<string, unknown> = {}, all = automation()) {
  native.mockImplementation(async (command: string) => {
    if (command in answers) {
      const value = answers[command];
      if (value instanceof Error) throw value;
      return value;
    }
    if (command === "automation_list") return all;
    if (command === "automation_save_routine") return "a";
    if (command === "autostart_get") return true;
    if (command === "apps_list") return [{ id: "1", name: "Discord", category: "", source: "start-menu" }];
    return null;
  });
}

const card = async (name: string) => (await screen.findByText(name)).closest("li")!;

describe("Routinen", () => {
  beforeEach(() => {
    native.mockReset();
    useNotifications.setState({ items: [], toasts: [] });
    useSettings.setState({ use24HourClock: true });
  });

  it("lists every routine with when it runs and what it does", async () => {
    desktop();
    renderWithQuery(<RoutinesPage />);

    const gaming = await card("Gaming-Modus");
    expect(within(gaming).getByText("chrome beenden")).toBeInTheDocument();
    expect(within(gaming).getByText("discord auf 30 %")).toBeInTheDocument();
    expect(within(gaming).getByText("minecraft startet")).toBeInTheDocument();
    expect(within(await card("Guten Morgen")).getByText(/Werktags um 07:30/)).toBeInTheDocument();
    expect(within(await card("Feierabend")).getByText("Ausgeschaltet")).toBeInTheDocument();
    // What only starts a routine isn't listed twice.
    expect(screen.getByText("Downloads im Browser sind fertig")).toBeInTheDocument();
    expect(screen.getAllByText("minecraft startet")).toHaveLength(1);
    expect(screen.getByText("Erinnerungen")).toBeInTheDocument();
  });

  it("opens the editor for a new one when somebody asked for that", async () => {
    desktop();
    useUi.getState().openAt("routines", "new");
    renderWithQuery(<RoutinesPage />);
    expect(await screen.findByRole("heading", { name: "Neue Routine" })).toBeInTheDocument();
  });

  it("switches one off and back on, and starts one", async () => {
    desktop();
    renderWithQuery(<RoutinesPage />);

    await userEvent.click(await screen.findByRole("switch", { name: "„Gaming-Modus“ von allein laufen lassen" }));
    expect(calls("automation_set_enabled")).toEqual([{ id: "a", enabled: false }]);
    await userEvent.click(screen.getByRole("button", { name: "„Gaming-Modus“ starten" }));
    expect(calls("automation_run")).toEqual([{ id: "a" }]);
  });

  it("asks before one that shuts the PC down", async () => {
    desktop();
    renderWithQuery(<RoutinesPage />);

    await userEvent.click(await screen.findByRole("button", { name: "„Feierabend“ starten" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/heruntergefahren/)).toBeInTheDocument();
    expect(calls("automation_run")).toEqual([]);
    await userEvent.click(within(dialog).getByRole("button", { name: "Starten" }));
    expect(calls("automation_run")).toEqual([{ id: "c" }]);
  });

  it("builds a new one that runs after the PC starts", async () => {
    desktop({ automation_list: { routines: [], watchers: [] } });
    renderWithQuery(<RoutinesPage />);

    await userEvent.click(await screen.findByRole("button", { name: "Erste Routine bauen" }));
    await userEvent.click(screen.getByRole("button", { name: "Speichern" }));
    expect(screen.getByText("Gib der Routine noch einen Namen.")).toBeInTheDocument();

    await userEvent.type(screen.getByRole("textbox", { name: "Name der Routine" }), "Arbeitsplatz");
    await userEvent.click(within(screen.getByRole("group", { name: "Schritt hinzufügen" })).getByRole("button", { name: "Programm öffnen" }));
    expect(screen.getByText("Bei „Programm öffnen“ fehlt noch etwas.")).toBeInTheDocument();
    expect(calls("automation_save_routine")).toEqual([]);
    await userEvent.type(screen.getByRole("combobox", { name: "Programm" }), "Discord");
    await userEvent.click(screen.getByRole("switch", { name: "Nach dem PC-Start" }));
    await userEvent.click(screen.getByRole("radio", { name: "1 Min." }));
    await userEvent.click(screen.getByRole("button", { name: "Speichern" }));

    await waitFor(() =>
      expect(calls("automation_save_routine")).toEqual([
        { draft: { name: "Arbeitsplatz", steps: [{ tool: "open_app", input: { name: "Discord" } }], prompt: null, time: null, days: [], enabled: true, onStart: true, delaySeconds: 60, events: [] } },
      ]),
    );
    expect(await screen.findByRole("button", { name: "Neue Routine" })).toBeInTheDocument();
  });

  it("says when NOVA doesn't start with Windows, and turns it on right there", async () => {
    desktop({ autostart_get: false, autostart_set: true });
    renderWithQuery(<RoutinesPage />);

    await userEvent.click(await screen.findByRole("button", { name: "„Gaming-Modus“ bearbeiten" }));
    expect(screen.queryByText(/muss NOVA mit Windows starten/)).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("switch", { name: "Nach dem PC-Start" }));
    expect(await screen.findByText(/muss NOVA mit Windows starten/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Einschalten" }));
    expect(calls("autostart_set")).toEqual([{ enabled: true }]);
    await waitFor(() => expect(screen.queryByText(/muss NOVA mit Windows starten/)).not.toBeInTheDocument());
  });

  it("edits one: keeps its events, adds a new one, picks days", async () => {
    desktop();
    renderWithQuery(<RoutinesPage />);

    await userEvent.click(await screen.findByRole("button", { name: "„Gaming-Modus“ bearbeiten" }));
    expect(screen.getByRole("heading", { level: 1, name: "Routine bearbeiten" })).toHaveFocus();
    await userEvent.click(screen.getByRole("switch", { name: "Zu einer Uhrzeit" }));
    await userEvent.click(screen.getByRole("button", { name: "Samstag" }));
    await userEvent.click(screen.getByRole("button", { name: "Sonntag" }));
    await userEvent.click(screen.getByRole("button", { name: "Ereignis" }));
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Ereignis" }), "Downloads sind fertig");
    await userEvent.click(screen.getByRole("button", { name: "Hinzufügen" }));
    await userEvent.selectOptions(screen.getByRole("combobox", { name: "Was" }), "stumm");
    await userEvent.click(screen.getByRole("button", { name: "Speichern" }));

    await waitFor(() => expect(calls("automation_save_routine")).toHaveLength(1));
    expect(calls("automation_save_routine")[0]).toEqual({
      draft: {
        id: "a",
        name: "Gaming-Modus",
        steps: [{ tool: "end_process", input: { process: "chrome" } }, { tool: "app_volume", input: { action: "mute", program: "discord" } }],
        prompt: null,
        time: "08:00",
        days: [6, 0],
        enabled: true,
        onStart: false,
        delaySeconds: 30,
        events: [{ id: "w2" }, { what: "downloads_done" }],
      },
    });
  });

  it("tests after a yes and says how each step went", async () => {
    desktop({ automation_test: [{ tool: "end_process", ok: true, text: "Geschlossen" }, { tool: "app_volume", ok: false, text: "Discord macht gerade keinen Ton." }] });
    renderWithQuery(<RoutinesPage />);

    await userEvent.click(await screen.findByRole("button", { name: "„Gaming-Modus“ bearbeiten" }));
    await userEvent.click(screen.getByRole("button", { name: "Testen" }));
    const dialog = await screen.findByRole("dialog", { name: "Jetzt einmal laufen lassen?" });
    expect(within(dialog).getByText(/chrome beenden · discord auf 30 %/)).toBeInTheDocument();
    expect(calls("automation_test")).toEqual([]);
    await userEvent.click(within(dialog).getByRole("button", { name: "Testen" }));
    expect(await screen.findByText("1 von 2 Schritten haben geklappt")).toBeInTheDocument();
    expect(screen.getByText("Discord macht gerade keinen Ton.")).toBeInTheDocument();
    expect(calls("automation_save_routine")).toEqual([]);
  });

  it("deletes after a yes, and asks before it throws changes away", async () => {
    desktop();
    renderWithQuery(<RoutinesPage />);

    await userEvent.click(await screen.findByRole("button", { name: "„Guten Morgen“ bearbeiten" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Name der Routine" }), "!");
    await userEvent.click(screen.getByRole("button", { name: "Routinen" }));
    await userEvent.click(within(await screen.findByRole("dialog", { name: "Änderungen verwerfen?" })).getByRole("button", { name: "Weiter bearbeiten" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    await userEvent.click(screen.getByRole("button", { name: "Löschen" }));
    await userEvent.click(within(await screen.findByRole("dialog", { name: "„Guten Morgen“ löschen?" })).getByRole("button", { name: "Löschen" }));
    await waitFor(() => expect(calls("automation_delete_routine")).toEqual([{ id: "b" }]));
  });

  it("stays in the editor when the Rust side says no", async () => {
    desktop({ automation_save_routine: new Error("Eine Routine „Gaming-Modus“ gibt es schon.") });
    renderWithQuery(<RoutinesPage />);
    await userEvent.click(await screen.findByRole("button", { name: "„Gaming-Modus“ bearbeiten" }));
    await userEvent.click(screen.getByRole("button", { name: "Speichern" }));
    await waitFor(() => expect(useNotifications.getState().items[0]).toMatchObject({ kind: "error", title: "Die Routine ließ sich nicht speichern" }));
    expect(screen.getByRole("heading", { level: 1, name: "Routine bearbeiten" })).toBeInTheDocument();
  });
});
