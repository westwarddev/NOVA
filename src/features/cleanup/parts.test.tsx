import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useNotifications } from "@/features/notifications/store";
import { callNative } from "@/lib/native";
import { renderWithQuery } from "@/test/render";
import { type DesktopPlan, type DuplicateGroup, type DuplicatesStatus, momentWords, type RegularView, regularWords, type SpaceFolder, type SpaceStatus } from "./api";
import { DesktopTidy } from "./DesktopTidy";
import { Duplicates, duplicatesWords } from "./Duplicates";
import { suggestedTicks, tick, treemap } from "./model";
import { Regular } from "./Regular";
import { Space } from "./Space";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn() }));

const native = vi.mocked(callNative);
const MB = 1024 ** 2;
const GB = 1024 ** 3;

type Answers = Record<string, unknown>;
/** Answers by command; a function gets the arguments. */
function answer(answers: Answers) {
  native.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    const value = answers[command];
    return typeof value === "function" ? (value as (args?: Record<string, unknown>) => unknown)(args) : (value ?? null);
  });
}
const calls = (command: string) => native.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

beforeEach(() => {
  native.mockReset();
  useNotifications.setState({ items: [], toasts: [] });
});

const group = (id: string, files: number, overrides: Partial<DuplicateGroup> = {}): DuplicateGroup => ({
  id,
  kind: "image",
  bytes: 4 * MB,
  reason: "Liegt schon in deinen Bildern.",
  files: Array.from({ length: files }, (_, at) => ({ id: `${id}-${at}`, name: at === 0 ? "Strand.jpg" : `Strand (${at}).jpg`, folder: at === 0 ? "Bilder › Urlaub" : "Downloads", modifiedMs: 1_700_000_000_000, keep: at === 0, suggested: at > 0, hint: null })),
  ...overrides,
});

const status = (overrides: Partial<DuplicatesStatus> = {}): DuplicatesStatus => ({
  phase: "done",
  paused: false,
  files: 1284,
  doneBytes: 0,
  totalBytes: 0,
  cloud: 0,
  places: ["pictures"],
  finishedAt: 1,
  groupCount: 1,
  extraCount: 2,
  extraBytes: 8 * MB,
  groups: [group("1-0", 3)],
  ...overrides,
});

const PLACES = { folders: [{ id: "desktop", name: "Desktop", own: false }, { id: "pictures", name: "Bilder", own: false }, { id: "own-1", name: "Projekte", own: true }], drives: [{ id: "drive-c", name: "Windows (C:)", totalBytes: 1000 * GB, freeBytes: 212 * GB }] };

describe("the ticks of duplicates", () => {
  it("always leaves one, and lets the user keep another one instead", () => {
    const three = group("1-0", 3);
    const start = suggestedTicks([three]);
    expect([...start]).toEqual(["1-0-1", "1-0-2"]);
    expect([...tick(three, start, "1-0-2")]).toEqual(["1-0-1"]);
    // Ticking the one that stays: the first other one stays instead.
    const swapped = tick(three, start, "1-0-0");
    expect(swapped.has("1-0-0")).toBe(true);
    expect(three.files.filter((file) => !swapped.has(file.id)).map((file) => file.id)).toEqual(["1-0-1"]);
  });
});

describe("the map of the storage view", () => {
  it("fills the whole area, each tile with its share", () => {
    const items = [{ bytes: 50 }, { bytes: 30 }, { bytes: 10 }, { bytes: 10 }];
    const tiles = treemap(items, 1000, 320);
    expect(tiles.map((tile) => tile.item)).toEqual(items);
    for (const tile of tiles) expect((tile.width * tile.height) / 100).toBeCloseTo(tile.item.bytes, 5);
    for (const tile of tiles) expect(Math.max(tile.x + tile.width, tile.y + tile.height)).toBeLessThanOrEqual(100.0001);
    expect(treemap([], 1000, 320)).toEqual([]);
    expect(treemap([{ bytes: 0 }], 1000, 320)).toEqual([]);
  });
});

describe("Doppelte Dateien", () => {
  it("looks where the user wants, and only there", async () => {
    answer({ tidy_duplicates_status: status({ phase: "idle", groups: [] }), tidy_places: PLACES });
    renderWithQuery(<Duplicates onBack={() => {}} />);

    await userEvent.click(await screen.findByRole("button", { name: "Desktop" }));
    expect(screen.getByRole("button", { name: "Desktop" })).toHaveAttribute("aria-pressed", "false");
    await userEvent.click(screen.getByRole("radio", { name: "Ab 100 MB" }));
    await userEvent.click(screen.getByRole("button", { name: "Suche starten" }));
    await waitFor(() => expect(calls("tidy_duplicates_start")).toEqual([{ places: ["pictures", "own-1"], leastMb: 100 }]));
  });

  it("says how far it is, pauses for a game and can be stopped", async () => {
    answer({ tidy_duplicates_status: status({ phase: "comparing", doneBytes: 2 * GB, totalBytes: 8 * GB, groups: [] }) });
    const view = renderWithQuery(<Duplicates onBack={() => {}} />);
    expect(await screen.findByText("2 GB von 8 GB verglichen")).toBeInTheDocument();
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "25");
    await userEvent.click(screen.getByRole("button", { name: "Abbrechen" }));
    expect(calls("tidy_duplicates_cancel")).toHaveLength(1);
    view.unmount();

    answer({ tidy_duplicates_status: status({ phase: "comparing", paused: true, groups: [] }) });
    renderWithQuery(<Duplicates onBack={() => {}} />);
    expect(await screen.findByText(/Du spielst gerade/)).toBeInTheDocument();
  });

  it("puts only the ticked copies into the Recycle Bin, after a yes", async () => {
    answer({ tidy_duplicates_status: status(), tidy_duplicates_remove: { files: 1, bytes: 4 * MB, left: [{ name: "Strand (2).jpg", why: "Wird gerade benutzt." }] } });
    renderWithQuery(<Duplicates onBack={() => {}} />);

    expect(await screen.findByText("Liegt schon in deinen Bildern.")).toBeInTheDocument();
    expect(screen.getByText("2 Dateien")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "In den Papierkorb" }));
    const dialog = await screen.findByRole("dialog", { name: "2 Dateien in den Papierkorb legen?" });
    expect(calls("tidy_duplicates_remove")).toEqual([]);
    await userEvent.click(within(dialog).getByRole("button", { name: "In den Papierkorb" }));

    await waitFor(() => expect(calls("tidy_duplicates_remove")).toEqual([{ ids: ["1-0-1", "1-0-2"] }]));
    expect(await screen.findByText("1 Datei liegt im Papierkorb")).toBeInTheDocument();
    expect(screen.getByText("1 Datei ist liegen geblieben")).toBeInTheDocument();
    expect(screen.getByText("Wird gerade benutzt.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Im Papierkorb ansehen" }));
    expect(calls("tidy_open_bin")).toHaveLength(1);
  });

  it("never takes along what it hasn't shown yet", async () => {
    answer({ tidy_duplicates_status: status({ groups: Array.from({ length: 35 }, (_, at) => group(`1-${at}`, 2)), groupCount: 35, extraCount: 35 }) });
    renderWithQuery(<Duplicates onBack={() => {}} />);
    expect(await screen.findByText("30 Dateien")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Mehr zeigen (5 weitere)" }));
    expect(screen.getAllByText("35 Dateien")).toHaveLength(1);
  });

  it("is glad when there is nothing", async () => {
    answer({ tidy_duplicates_status: status({ groups: [], groupCount: 0, extraCount: 0, extraBytes: 0, cloud: 12 }) });
    renderWithQuery(<Duplicates onBack={() => {}} />);
    expect(await screen.findByText("Alles sauber")).toBeInTheDocument();
    expect(screen.getByText(/12 Dateien liegen nur in der Cloud/)).toBeInTheDocument();
  });

  it("has a line for the overview", () => {
    expect(duplicatesWords(status({ phase: "idle" }))).toBe("Noch nicht gesucht");
    expect(duplicatesWords(status({ phase: "comparing", doneBytes: 1, totalBytes: 4 }))).toBe("Vergleicht: 25 %");
    expect(duplicatesWords(status())).toBe("2 Dateien zu viel · 8 MB");
    expect(duplicatesWords(status({ extraCount: 0 }))).toBe("Keine doppelten Dateien");
  });
});

describe("Desktop", () => {
  const plan = (overrides: Partial<DesktopPlan> = {}): DesktopPlan => ({
    count: 3,
    targets: [
      { library: "pictures", folder: "Bilder › Vom Desktop › 2024", items: [{ id: "1-0", name: "Skizze.png", kind: "image", bytes: MB, days: 40 }, { id: "1-1", name: "Logo.png", kind: "image", bytes: MB, days: 90 }] },
      { library: "documents", folder: "Dokumente › Vom Desktop › 2025", items: [{ id: "1-2", name: "Rechnung.pdf", kind: "pdf", bytes: MB, days: 12 }] },
    ],
    staying: [{ name: "Steam", kind: "program", why: "Verknüpfungen bleiben." }],
    rounds: [],
    ...overrides,
  });

  it("shows the plan and moves only what is ticked, on the button", async () => {
    const rounds = [{ id: "7", at: Date.now(), files: 2 }];
    let moved = false;
    answer({
      tidy_desktop_plan: () => (moved ? plan({ count: 0, targets: [], rounds }) : plan()),
      tidy_desktop_apply: () => {
        moved = true;
        return { files: 2, left: [] };
      },
      tidy_desktop_undo: { files: 2, left: [] },
    });
    renderWithQuery(<DesktopTidy onBack={() => {}} />);

    expect(await screen.findByText("Bilder › Vom Desktop › 2024")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("checkbox", { name: "Logo.png einsortieren" }));
    expect(calls("tidy_desktop_apply")).toEqual([]);
    await userEvent.click(screen.getByRole("button", { name: "2 Dateien einsortieren" }));
    await waitFor(() => expect(calls("tidy_desktop_apply")).toEqual([{ ids: ["1-0", "1-2"] }]));
    expect(await screen.findByText("Dein Desktop ist aufgeräumt")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Rückgängig" }));
    await waitFor(() => expect(calls("tidy_desktop_undo")).toEqual([{ round: "7" }]));
    expect(await screen.findByText("2 Dateien sind zurück auf dem Desktop")).toBeInTheDocument();
  });

  it("stays busy until the new plan is here", async () => {
    let moved = false;
    let arrive = () => {};
    answer({
      tidy_desktop_plan: () => (moved ? new Promise((resolve) => (arrive = () => resolve(plan({ count: 0, targets: [] })))) : plan()),
      tidy_desktop_apply: () => {
        moved = true;
        return { files: 3, left: [] };
      },
    });
    renderWithQuery(<DesktopTidy onBack={() => {}} />);
    const button = await screen.findByRole("button", { name: "3 Dateien einsortieren" });
    await userEvent.click(button);
    await waitFor(() => expect(calls("tidy_desktop_plan")).toHaveLength(2));
    expect(await screen.findByText("3 Dateien einsortiert")).toBeInTheDocument();
    // The old plan is still on the page; a second click must not ask for the same files again.
    await userEvent.click(screen.getByRole("button", { name: "Moment …" }));
    expect(calls("tidy_desktop_apply")).toHaveLength(1);
    arrive();
    expect(await screen.findByText("Dein Desktop ist aufgeräumt")).toBeInTheDocument();
  });

  it("asks again with another age", async () => {
    answer({ tidy_desktop_plan: plan() });
    renderWithQuery(<DesktopTidy onBack={() => {}} />);
    await userEvent.click(await screen.findByRole("radio", { name: "3 Monate" }));
    await waitFor(() => expect(calls("tidy_desktop_plan")).toEqual([{ days: 7 }, { days: 90 }]));
  });
});

describe("Speicher", () => {
  const top: SpaceFolder = {
    id: "3-0",
    name: "Windows (C:)",
    bytes: 600 * GB,
    files: 900_000,
    trail: [{ id: "3-0", name: "Windows (C:)" }],
    entries: [
      { id: "3-1", name: "Users", kind: "folder", bytes: 400 * GB, files: 400_000, folder: null, action: null },
      { id: "3-2", name: "Temp", kind: "folder", bytes: 20 * GB, files: 9000, folder: null, action: "temp" },
      { id: null, name: "Viele kleine Dateien", kind: "rest", bytes: GB, files: 80, folder: null, action: null },
    ],
    biggest: [{ id: "3-9-0", name: "film.mkv", kind: "video", bytes: 40 * GB, files: 1, folder: "Videos", action: null }],
    action: null,
    closed: 2,
    cloud: 0,
  };
  const below: SpaceFolder = { ...top, id: "3-1", name: "Users", trail: [...top.trail, { id: "3-1", name: "Users" }], biggest: [], entries: [], closed: 0 };
  const space = (overrides: Partial<SpaceStatus> = {}): SpaceStatus => ({ phase: "done", paused: false, files: 900_000, bytes: 600 * GB, root: "drive-c", rootName: "Windows (C:)", usedBytes: 700 * GB, ...overrides });

  it("lets the user choose a drive first", async () => {
    answer({ tidy_space_status: space({ phase: "idle", root: null }), tidy_places: PLACES });
    renderWithQuery(<Space onBack={() => {}} onOpen={() => {}} />);
    expect(await screen.findByText("212 GB von 1000 GB frei")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Windows (C:) anschauen" }));
    expect(calls("tidy_space_start")).toEqual([{ id: "drive-c" }]);
  });

  it("walks down and back up, and leads to what can free the space", async () => {
    const onOpen = vi.fn();
    answer({ tidy_space_status: space(), tidy_space_folder: (args?: { id?: string | null }) => (args?.id === "3-1" ? below : top) });
    renderWithQuery(<Space onBack={() => {}} onOpen={onOpen} />);

    const list = await screen.findByRole("list", { name: "Inhalt von Windows (C:)" });
    await userEvent.click(screen.getByRole("button", { name: "Temp: Aufräumen" }));
    expect(onOpen).toHaveBeenCalledWith("leftovers");
    await userEvent.click(screen.getByRole("button", { name: "film.mkv im Explorer zeigen" }));
    expect(calls("tidy_show")).toEqual([{ part: "space", id: "3-9-0" }]);

    await userEvent.click(within(list).getByRole("button", { name: "Benutzer öffnen, 400 GB" }));
    expect(await screen.findByText("Dieser Ordner ist leer.")).toBeInTheDocument();
    await userEvent.click(within(screen.getByRole("navigation", { name: "Ordnerweg" })).getByRole("button", { name: "Windows (C:)" }));
    expect(await screen.findByText("film.mkv")).toBeInTheDocument();
  });
});

describe("Regelmäßig", () => {
  const view = (overrides: Partial<RegularView> = {}): RegularView => ({ enabled: false, weekday: 0, time: "18:00", temp: true, duplicates: true, desktop: true, leftovers: true, lastRun: null, running: false, report: null, ...overrides });

  it("is off until the user switches it on, and saves the whole plan", async () => {
    answer({ tidy_regular_get: view(), tidy_regular_set: (args?: { plan?: Partial<RegularView> }) => view(args?.plan) });
    renderWithQuery(<Regular onBack={() => {}} />);

    const on = await screen.findByRole("switch", { name: "Einmal pro Woche aufräumen" });
    expect(on).not.toBeChecked();
    expect(screen.getByRole("switch", { name: "Programm-Reste löschen" })).toBeDisabled();
    await userEvent.click(on);
    await waitFor(() => expect(screen.getByRole("switch", { name: "Programm-Reste löschen" })).toBeEnabled());
    await userEvent.click(screen.getByRole("radio", { name: "Mi" }));
    await waitFor(() => expect(calls("tidy_regular_set")).toHaveLength(2));
    expect(calls("tidy_regular_set")[1]).toEqual({ plan: { enabled: true, weekday: 3, time: "18:00", temp: true, duplicates: true, desktop: true, leftovers: true } });
  });

  it("says it in words", () => {
    expect(regularWords(view(), true)).toBe("Aus");
    expect(regularWords(view({ enabled: true, weekday: 3 }), true)).toBe("Jeden Mittwoch um 18:00");
    const now = new Date(2026, 5, 10, 12, 0);
    expect(momentWords(new Date(2026, 5, 10, 9, 5).getTime(), now, true)).toBe("heute um 09:05");
    expect(momentWords(new Date(2026, 5, 9, 23, 0).getTime(), now, true)).toBe("gestern um 23:00");
    expect(momentWords(new Date(2026, 4, 3, 8, 0).getTime(), now, true)).toBe("3. Mai um 08:00");
  });
});
