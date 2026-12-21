import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useNotifications } from "@/features/notifications/store";
import { callNative, NativeUnavailableError } from "@/lib/native";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import { age, count, size, type TidyScan } from "./api";
import CleanupPage from "./CleanupPage";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn() }));

const native = vi.mocked(callNative);

const GB = 1024 ** 3;
const MB = 1024 ** 2;

const scan = (overrides: Partial<TidyScan> = {}): TidyScan => ({
  freeBytes: 212 * GB,
  groups: [
    { id: "temp", bytes: 3 * GB, items: 1284, readable: true },
    { id: "windows_temp", bytes: 512 * MB, items: 1, readable: true },
    { id: "crash_dumps", bytes: 0, items: 0, readable: true },
    { id: "recycle_bin", bytes: 2 * GB, items: 17, readable: true },
  ],
  installers: [{ name: "blender-4.2-windows-x64.msi", bytes: 340 * MB, daysOld: 34 }],
  installerBytes: 340 * MB,
  largeOld: [{ name: "aufnahme.mkv", bytes: 4 * GB, daysOld: 400 }],
  startup: [
    { name: "Discord", scope: "user", enabled: true, own: false },
    { name: "NOVA", scope: "user", enabled: true, own: true },
    { name: "SecurityHealth", scope: "machine", enabled: true, own: false },
    { name: "Steam", scope: "user", enabled: false, own: false },
  ],
  ...overrides,
});

/** Answers like the desktop app would; `cleared` are the calls that would really delete. */
function desktop(result: TidyScan = scan(), freed = 3 * GB) {
  native.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === "tidy_scan") return result;
    if (command === "tidy_clear") return freed;
    if (command === "tidy_clear_windows_temp_elevated") return freed;
    if (command === "tidy_set_autostart") return args?.enabled;
    if (command === "files_known_folders") return [{ id: "downloads", name: "Downloads", path: "C:\\Users\\Test\\Downloads" }];
    return undefined;
  });
}

const cleared = () => native.mock.calls.filter(([command]) => command === "tidy_clear");

/** Opens one part of the page from its line in the overview. */
const open = async (part: RegExp) => userEvent.click(await screen.findByRole("button", { name: part }));
const LEFTOVERS = /^Reste und Papierkorb/;
const STARTUP = /^Startet mit Windows/;

describe("Aufräumen", () => {
  beforeEach(() => {
    native.mockReset();
    useNotifications.setState({ items: [], toasts: [] });
  });

  it("says in plain numbers what can go", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);

    const overview = await screen.findByRole("region", { name: "Überblick" });
    expect(within(overview).getByText("5,5 GB")).toBeInTheDocument();
    expect(within(overview).getByText("212 GB")).toBeInTheDocument();
    expect(screen.getByText("340 MB Installationsdateien · 1 große alte Datei")).toBeInTheDocument();
    expect(screen.getByText("4 Programme · 1 aus")).toBeInTheDocument();
    await open(LEFTOVERS);
    expect(screen.getByText("1.284 Dateien")).toBeInTheDocument();
    expect(screen.getByText("1 Datei")).toBeInTheDocument();
    expect(screen.getByText("17 Elemente")).toBeInTheDocument();
  });

  it("opens on the part somebody asked for", async () => {
    desktop();
    useUi.getState().openAt("cleanup", "startup");
    renderWithQuery(<CleanupPage />);
    expect(await screen.findByRole("heading", { name: "Startet mit Windows" })).toBeInTheDocument();
    expect(useUi.getState().spot).toBeNull();
    // While it is open, too; what nobody knows changes nothing.
    act(() => useUi.getState().openAt("cleanup", "downloads"));
    expect(await screen.findByRole("heading", { name: "Downloads" })).toBeInTheDocument();
    act(() => useUi.getState().openAt("cleanup", "nowhere"));
    expect(screen.getByRole("heading", { name: "Downloads" })).toBeInTheDocument();
  });

  it("offers nothing to clear where nothing lies around", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);

    await open(LEFTOVERS);
    expect(await screen.findByText("Sauber")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Absturzberichte löschen" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Papierkorb leeren" })).toBeEnabled();
  });

  it("doesn't call a folder clean that Windows keeps closed", async () => {
    desktop(scan({ groups: scan().groups.map((group) => (group.id === "windows_temp" ? { ...group, bytes: 0, items: 0, readable: false } : group)) }));
    renderWithQuery(<CleanupPage />);

    await open(LEFTOVERS);
    expect(await screen.findByText(/nur Administratoren hineinschauen/)).toBeInTheDocument();
    expect(screen.getAllByText("Sauber")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Windows-Reste löschen" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Windows-Reste als Administrator löschen" })).toBeEnabled();
  });

  const closed = () => scan({ groups: scan().groups.map((group) => (group.id === "windows_temp" ? { ...group, bytes: 0, items: 0, readable: false } : group)) });
  const elevated = () => native.mock.calls.filter(([command]) => command === "tidy_clear_windows_temp_elevated");

  it("clears Windows' own folder with administrator rights only after a yes", async () => {
    desktop(closed(), 512 * MB);
    renderWithQuery(<CleanupPage />);

    await open(LEFTOVERS);
    await userEvent.click(await screen.findByRole("button", { name: "Windows-Reste als Administrator löschen" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/Windows fragt dich gleich, ob NOVA das darf/)).toBeInTheDocument();
    expect(elevated()).toEqual([]);
    await userEvent.click(within(dialog).getByRole("button", { name: "Weiter" }));

    await waitFor(() => expect(elevated()).toHaveLength(1));
    await waitFor(() => expect(useNotifications.getState().items[0]).toMatchObject({ title: "Windows-Reste gelöscht", body: "Rund 512 MB freigegeben", kind: "success" }));
    expect(cleared()).toEqual([]);
  });

  it("takes a no to Windows' question as a no", async () => {
    desktop(closed());
    renderWithQuery(<CleanupPage />);
    await open(LEFTOVERS);
    await screen.findByRole("button", { name: "Windows-Reste als Administrator löschen" });
    native.mockImplementation(async (command: string) => {
      if (command === "tidy_clear_windows_temp_elevated") throw new Error("cancelled");
      return command === "tidy_scan" ? closed() : [];
    });

    await userEvent.click(screen.getByRole("button", { name: "Windows-Reste als Administrator löschen" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Weiter" }));

    await waitFor(() => expect(useNotifications.getState().items[0]).toMatchObject({ title: "Abgebrochen", kind: "info" }));
  });

  it("asks before it clears and leaves everything alone on a no", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);

    await open(LEFTOVERS);
    await userEvent.click(await screen.findByRole("button", { name: "Papierkorb leeren" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Papierkorb leeren?")).toBeInTheDocument();
    expect(within(dialog).getByText(/17 Elemente \(2 GB\).*nichts davon wiederherstellen/)).toBeInTheDocument();
    expect(cleared()).toEqual([]);

    await userEvent.click(within(dialog).getByRole("button", { name: "Abbrechen" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(cleared()).toEqual([]);
  });

  it("clears only the group that was confirmed and says what it freed", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);

    await open(LEFTOVERS);
    await userEvent.click(await screen.findByRole("button", { name: "Programm-Reste löschen" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/1\.284 Dateien \(3 GB\), die älter als ein Tag sind/)).toBeInTheDocument();
    expect(within(dialog).getByText("Programm-Reste löschen?")).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: "Löschen" }));

    await waitFor(() => expect(cleared()).toEqual([["tidy_clear", { group: "temp" }]]));
    await waitFor(() => expect(useNotifications.getState().items[0]).toMatchObject({ title: "Programm-Reste gelöscht", body: "3 GB freigegeben", kind: "success" }));
    // It looks again afterwards, so the numbers on the page are the new ones.
    await waitFor(() => expect(native.mock.calls.filter(([command]) => command === "tidy_scan")).toHaveLength(2));
  });

  it("says so when clearing failed", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);
    await open(LEFTOVERS);
    await screen.findByRole("button", { name: "Papierkorb leeren" });
    native.mockImplementation(async (command: string) => {
      if (command === "tidy_clear") throw new Error("Couldn't empty the Recycle Bin");
      return command === "tidy_scan" ? scan() : [];
    });

    await userEvent.click(screen.getByRole("button", { name: "Papierkorb leeren" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Leeren" }));

    await waitFor(() => expect(useNotifications.getState().items[0]).toMatchObject({ title: "Papierkorb leeren hat nicht geklappt", kind: "error" }));
  });

  it("shows files in Downloads without a way to delete them", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);

    await open(/^Downloads/);
    expect(await screen.findByText("blender-4.2-windows-x64.msi")).toBeInTheDocument();
    expect(screen.getByText("vor 34 Tagen")).toBeInTheDocument();
    expect(screen.getByText("aufnahme.mkv")).toBeInTheDocument();
    expect(screen.getByText("vor einem Jahr")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /(löschen|leeren)$/ })).not.toBeInTheDocument();

    await userEvent.click(await screen.findByRole("button", { name: "Downloads öffnen" }));
    expect(native).toHaveBeenCalledWith("files_open", { path: "C:\\Users\\Test\\Downloads" });
  });

  it("lists what starts with Windows", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);

    await open(STARTUP);
    expect(await screen.findByText("Discord")).toBeInTheDocument();
    expect(screen.getByText("4 Programme · 1 aus")).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Discord mit Windows starten" })).toBeChecked();
    expect(screen.getByRole("switch", { name: "Steam mit Windows starten" })).not.toBeChecked();
  });

  it("switches a startup entry off and back on, the way Windows does", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);
    const switched = () => native.mock.calls.filter(([command]) => command === "tidy_set_autostart");

    await open(STARTUP);
    await userEvent.click(await screen.findByRole("switch", { name: "Discord mit Windows starten" }));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Discord mit Windows starten" })).not.toBeChecked());
    expect(switched()).toEqual([["tidy_set_autostart", { name: "Discord", enabled: false }]]);
    // It stays in the list, and the count knows.
    expect(screen.getByText("4 Programme · 2 aus")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("switch", { name: "Discord mit Windows starten" }));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Discord mit Windows starten" })).toBeChecked());
    expect(switched().at(-1)).toEqual(["tidy_set_autostart", { name: "Discord", enabled: true }]);
    // One switch doesn't make NOVA look at the whole PC again.
    expect(native.mock.calls.filter(([command]) => command === "tidy_scan")).toHaveLength(1);
  });

  it("only shows what it must not switch: entries for every account and NOVA's own", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);

    await open(STARTUP);
    expect(await screen.findByText("Für alle Benutzer: nur in Windows änderbar")).toBeInTheDocument();
    expect(screen.getByText("NOVA selbst: in den Einstellungen")).toBeInTheDocument();
    expect(screen.queryByRole("switch", { name: "SecurityHealth mit Windows starten" })).not.toBeInTheDocument();
    expect(screen.queryByRole("switch", { name: "NOVA mit Windows starten" })).not.toBeInTheDocument();
    expect(screen.getAllByRole("switch")).toHaveLength(2);
  });

  it("says so when Windows refuses a switch and leaves it as it was", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);
    await open(STARTUP);
    await screen.findByRole("switch", { name: "Discord mit Windows starten" });
    native.mockImplementation(async (command: string) => {
      if (command === "tidy_set_autostart") throw new Error("Windows hat die Änderung abgelehnt (5).");
      return command === "tidy_scan" ? scan() : [];
    });

    await userEvent.click(screen.getByRole("switch", { name: "Discord mit Windows starten" }));
    await waitFor(() => expect(useNotifications.getState().items[0]).toMatchObject({ title: "Discord ließ sich nicht umschalten", kind: "error" }));
    expect(screen.getByRole("switch", { name: "Discord mit Windows starten" })).toBeChecked();
  });

  it("is calm when there is nothing to do", async () => {
    desktop(scan({ groups: scan().groups.map((group) => ({ ...group, bytes: 0, items: 0 })), installers: [], installerBytes: 0, largeOld: [], startup: [] }));
    renderWithQuery(<CleanupPage />);

    expect(await screen.findByText("Hier liegt nichts herum. Alles sauber.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Jetzt aufräumen" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Downloads/ })).toHaveTextContent("Nichts fällt auf");
    expect(screen.getByRole("button", { name: STARTUP })).toHaveTextContent("Nichts startet von selbst");
    await open(LEFTOVERS);
    expect(screen.getAllByText("Sauber")).toHaveLength(4);
    expect(screen.queryByRole("button", { name: /(löschen|leeren)$/ })).not.toBeInTheDocument();
  });

  it("clears everything ticked with the one main button, and never the Recycle Bin unasked", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);

    await userEvent.click(await screen.findByRole("button", { name: "Jetzt aufräumen" }));
    const dialog = await screen.findByRole("dialog", { name: "Was soll weg?" });
    expect(within(dialog).getByRole("checkbox", { name: "Programm-Reste" })).toBeChecked();
    expect(within(dialog).getByRole("checkbox", { name: "Papierkorb" })).not.toBeChecked();
    expect(within(dialog).queryByRole("checkbox", { name: "Absturzberichte" })).not.toBeInTheDocument();
    expect(cleared()).toEqual([]);
    await userEvent.click(within(dialog).getByRole("button", { name: "3,5 GB löschen" }));

    await waitFor(() => expect(cleared()).toEqual([["tidy_clear", { group: "temp" }], ["tidy_clear", { group: "windows_temp" }]]));
    await waitFor(() => expect(useNotifications.getState().items[0]).toMatchObject({ title: "Aufgeräumt", body: "6 GB freigegeben" }));
  });

  it("goes into a part and back, and the keyboard keeps its place", async () => {
    desktop();
    renderWithQuery(<CleanupPage />);

    await open(STARTUP);
    expect(screen.getByRole("heading", { level: 1, name: "Startet mit Windows" })).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: "Aufräumen" }));
    expect(await screen.findByRole("button", { name: STARTUP })).toHaveFocus();
  });

  it("shows what the weekly round found, until it was seen", async () => {
    desktop();
    const answer = native.getMockImplementation()!;
    const report = { at: Date.now(), freedBytes: 2 * GB, duplicateFiles: 7, duplicateBytes: 3 * GB, desktopFiles: 0, leftoverBytes: 0 };
    native.mockImplementation(async (command: string, args?: Record<string, unknown>) =>
      command === "tidy_regular_get" ? { enabled: true, weekday: 0, time: "18:00", temp: true, duplicates: true, desktop: true, leftovers: true, lastRun: report.at, running: false, report } : answer(command, args),
    );
    renderWithQuery(<CleanupPage />);

    const round = await screen.findByRole("region", { name: "Letzte Runde" });
    expect(within(round).getByText(/2 GB freigegeben/)).toBeInTheDocument();
    expect(within(round).getByRole("button", { name: "7 doppelte Dateien (3 GB)" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Regelmäßig/ })).toHaveTextContent(/Jeden Sonntag um/);
    await userEvent.click(within(round).getByRole("button", { name: "Verstanden" }));
    expect(screen.queryByRole("region", { name: "Letzte Runde" })).not.toBeInTheDocument();
    expect(native).toHaveBeenCalledWith("tidy_regular_dismiss");
  });

  it("explains itself in the browser, where it can't look at the PC", async () => {
    native.mockImplementation(async (command: string) => {
      throw new NativeUnavailableError(command);
    });
    renderWithQuery(<CleanupPage />);

    expect(await screen.findByText("Aufräumen braucht die Desktop-App")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Neu prüfen" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Nochmal versuchen" })).not.toBeInTheDocument();
  });

  it("offers another try when looking failed", async () => {
    native.mockImplementation(async () => {
      throw new Error("Zugriff verweigert");
    });
    renderWithQuery(<CleanupPage />);

    expect(await screen.findByText("NOVA konnte nicht nachschauen")).toBeInTheDocument();
    expect(screen.getByText("Zugriff verweigert")).toBeInTheDocument();
    desktop();
    await userEvent.click(screen.getByRole("button", { name: "Nochmal versuchen" }));
    expect(await screen.findByRole("region", { name: "Überblick" })).toBeInTheDocument();
  });
});

describe("the words of Aufräumen", () => {
  it("writes sizes the German way", () => {
    expect(size(0)).toBe("0 B");
    expect(size(1536)).toBe("1,5 KB");
    expect(size(4.2 * GB)).toBe("4,2 GB");
    expect(size(512 * MB)).toBe("512 MB");
    expect(size(3 * GB)).toBe("3 GB");
  });

  it("counts one and many", () => {
    expect(count(1, "Datei", "Dateien")).toBe("1 Datei");
    expect(count(0, "Datei", "Dateien")).toBe("0 Dateien");
    expect(count(12840, "Datei", "Dateien")).toBe("12.840 Dateien");
  });

  it("says how long a file has been lying around", () => {
    expect(age(0)).toBe("heute");
    expect(age(1)).toBe("gestern");
    expect(age(59)).toBe("vor 59 Tagen");
    expect(age(90)).toBe("vor 3 Monaten");
    expect(age(364)).toBe("vor 12 Monaten");
    expect(age(365)).toBe("vor einem Jahr");
    expect(age(800)).toBe("vor 2 Jahren");
  });
});
