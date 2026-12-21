import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useDashboard } from "@/features/dashboard/store";
import { useSettings } from "@/stores/settings";
import { callNative, NativeUnavailableError } from "@/lib/native";
import { renderWithQuery } from "@/test/render";
import HomePage from "../HomePage";
import { LAUNCH_SHOWN_MS, NOTICE_SHOWN_MS } from "./actions";
import { type LibraryGame, RUNNING_EVERY_MS } from "./api";
import { DESIGN_KEY, useStartDesign } from "./design";
import { nextCard } from "./DesignPicker";
import { flowOffset, flowPlace } from "./designs/Karussell";
import { taskWhen } from "./parts";
import { gameFacts, isStartDesign, lastPlayedLabel, lastPlayedShort, monogram, playtimeLabel, readyLabel, shelf, START_DESIGNS, step } from "./model";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn() }));

const mockedCall = vi.mocked(callNative);
const NOW = new Date(2026, 11, 14, 19, 42);
const DAY = 86_400_000;

function game(id: string, name: string, extra: Partial<LibraryGame> = {}): LibraryGame {
  return { id, name, source: "steam", cover: null, wide: false, square: false, icon: null, hasArt: false, lastPlayed: null, playtime: null, installed: true, ready: true, favourite: false, ...extra };
}

const SAMPLE: LibraryGame[] = [
  game("steam:2958130", "Jurassic World Evolution 3", { lastPlayed: NOW.getTime() - 4 * DAY, playtime: 540, hasArt: true, cover: "data:image/jpeg;base64,AA==", ready: false }),
  game("roblox", "Roblox", { source: "roblox", lastPlayed: NOW.getTime() - 3_600_000 }),
  game("epic:Fortnite", "Fortnite", { source: "epic", lastPlayed: NOW.getTime() - 30 * DAY, favourite: true }),
  game("ubisoft:4740", "Avatar: Frontiers of Pandora", { source: "ubisoft" }),
];

function answer(overrides: Record<string, (args?: Record<string, unknown>) => unknown> = {}) {
  mockedCall.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command in overrides) return overrides[command]!(args) as never;
    if (command === "games_library") return SAMPLE as never;
    if (command === "games_art") return { hero: null, logo: null } as never;
    if (command === "games_launch") return "started" as never;
    if (command === "games_running") return [] as never;
    if (command === "games_favourite") return (args?.on ? [args.id] : []) as never;
    throw new Error(`not in this test: ${command}`);
  });
}

describe("Start model", () => {
  it("orders the shelf by last played and keeps every favourite", () => {
    const games = [
      game("a", "Alpha", { lastPlayed: 10 }),
      game("b", "Beta", { lastPlayed: 30 }),
      game("c", "Gamma", { lastPlayed: 1, favourite: true }),
      game("d", "Delta"),
      game("e", "Epsilon", { lastPlayed: 20 }),
    ];
    expect(shelf(games, 10).map((g) => g.id)).toEqual(["b", "e", "a", "c", "d"]);
    // Three places: the old favourite stays, the oldest others go.
    expect(shelf(games, 3).map((g) => g.id)).toEqual(["b", "e", "c"]);
    expect(shelf([], 5)).toEqual([]);
    // Never played: NOVA's order stands (it chose the covers by it).
    expect(shelf([game("z", "Zebra"), game("o", "Ölstand"), game("a", "Alpha", { lastPlayed: 5 })], 5).map((g) => g.id)).toEqual(["a", "z", "o"]);
  });

  it("says when a game was played last, in words and short", () => {
    expect(lastPlayedLabel(null, NOW)).toBeNull();
    expect(lastPlayedLabel(NOW.getTime() - 60_000, NOW)).toBe("Heute");
    expect(lastPlayedLabel(NOW.getTime() - DAY, NOW)).toBe("Gestern");
    expect(lastPlayedLabel(NOW.getTime() - 4 * DAY, NOW)).toBe("Vor 4 Tagen");
    expect(lastPlayedLabel(NOW.getTime() - 8 * DAY, NOW)).toBe("Vor einer Woche");
    expect(lastPlayedLabel(NOW.getTime() - 20 * DAY, NOW)).toBe("Vor 3 Wochen");
    expect(lastPlayedLabel(new Date(2026, 9, 3).getTime(), NOW)).toBe("Im Oktober");
    expect(lastPlayedLabel(new Date(2024, 2, 3).getTime(), NOW)).toBe("Im März 2024");
    expect(lastPlayedShort(NOW.getTime(), NOW)).toBe("heute");
    expect(lastPlayedShort(NOW.getTime() - 3 * DAY, NOW)).toBe("3T");
    expect(lastPlayedShort(NOW.getTime() - 21 * DAY, NOW)).toBe("3W");
    expect(lastPlayedShort(NOW.getTime() - 150 * DAY, NOW)).toBe("5M");
  });

  it("writes play time, facts, monograms and keeps steps inside the row", () => {
    expect(playtimeLabel(null)).toBeNull();
    expect(playtimeLabel(0)).toBeNull();
    expect(playtimeLabel(42)).toBe("42 Min.");
    expect(playtimeLabel(72_240)).toBe("1.204 Std.");
    expect(gameFacts(SAMPLE[0]!, NOW)).toBe("Vor 4 Tagen · 9 Std. · Steam");
    // No "Roblox · Roblox".
    expect(gameFacts(SAMPLE[1]!, NOW)).toBe("Heute");
    expect(gameFacts(SAMPLE[3]!, NOW)).toBe("Noch nicht gespielt · Ubisoft Connect");
    expect(monogram("Jurassic World Evolution 3")).toBe("JW");
    expect(monogram("Roblox")).toBe("RO");
    expect(monogram("™")).toBe("?");
    expect(step(0, -1, 5)).toBe(0);
    expect(step(3, 1, 5)).toBe(4);
    expect(step(4, 1, 5)).toBe(4);
    expect(step(2, 9, 0)).toBe(0);
    expect(isStartDesign("kiln")).toBe(true);
    expect(isStartDesign("dashboard")).toBe(false);
  });

  it("puts what runs first, always on the shelf, and says so instead of when it was played", () => {
    const games = [game("a", "Alpha", { lastPlayed: 30 }), game("b", "Beta", { lastPlayed: 20 }), game("c", "Gamma")];
    expect(shelf(games, 5, new Set(["c"])).map((g) => g.id)).toEqual(["c", "a", "b"]);
    expect(shelf(games, 2, new Set(["c"])).map((g) => g.id)).toEqual(["c", "a"]);
    expect(gameFacts(SAMPLE[0]!, NOW, true)).toBe("Läuft gerade · 9 Std. · Steam");
    expect(gameFacts(game("xbox:Mojang.Dungeons_8wekyb3d8bbwe", "Minecraft Dungeons", { source: "xbox" }), NOW)).toBe("Noch nicht gespielt · Xbox");
  });

  it("counts only the games that can start now", () => {
    expect(readyLabel(0, 0)).toBe("Deine Spiele");
    expect(readyLabel(1, 4)).toBe("1 Spiel bereit");
    expect(readyLabel(3, 4)).toBe("3 Spiele bereit");
    expect(readyLabel(0, 1)).toBe("Dein Spiel wartet auf ein Update");
    expect(readyLabel(0, 2)).toBe("Deine Spiele warten auf Updates");
  });

  it("says when the next task is due, not only its time", () => {
    const when = (dueDate: string | null, dueTime: string | null = null, overdue = false, use24Hour = true) => taskWhen({ dueDate, dueTime }, overdue, NOW, use24Hour, "de-DE");
    // Monday, 14 December, 19:42.
    expect(when("2026-12-14")).toBe("heute");
    expect(when("2026-12-14", "21:30")).toBe("21:30");
    expect(when("2026-12-13", "14:00", true)).toBe("überfällig");
    expect(when("2026-12-15")).toBe("morgen");
    expect(when("2026-12-15", "14:00")).toBe("morgen 14:00");
    expect(when("2026-12-17", "14:00")).toBe("Do 14:00");
    // A week on it is Monday again: the date says which.
    expect(when("2026-12-21")).toMatch(/^21\. Dez/);
    expect(when("2026-12-14", "21:30", false, false)).toMatch(/^9:30\sPM$/);
    expect(when(null)).toBeNull();
  });

  it("moves through the design cards: sideways round the ends, up and down in their column", () => {
    expect(nextCard("ArrowRight", 0, 6)).toBe(1);
    expect(nextCard("ArrowRight", 5, 6)).toBe(0);
    expect(nextCard("ArrowLeft", 0, 6)).toBe(5);
    expect(nextCard("ArrowDown", 1, 6)).toBe(4);
    expect(nextCard("ArrowDown", 4, 6)).toBe(1);
    expect(nextCard("ArrowUp", 2, 6)).toBe(5);
    expect(nextCard("ArrowUp", 2, 5)).toBe(2);
    expect(nextCard("Home", 4, 6)).toBe(0);
    expect(nextCard("End", 1, 6)).toBe(5);
    expect(nextCard("Enter", 1, 6)).toBeNull();
    expect(nextCard("ArrowDown", 0, 0)).toBeNull();
  });

  it("places the carousel: a line for few games, the short way round for many", () => {
    expect(flowOffset(4, 1, 5)).toBe(3);
    expect(flowOffset(9, 0, 10)).toBe(-1);
    expect(flowOffset(1, 9, 10)).toBe(2);
    expect(flowPlace(0)).toMatchObject({ x: 0, turn: 0, opacity: 1 });
    expect(flowPlace(-2).x).toBeLessThan(flowPlace(-1).x);
    expect(flowPlace(1).turn).toBeLessThan(0);
    expect(flowPlace(6).opacity).toBe(0);
  });
});

describe("Start screen", () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true, toFake: ["Date"] });
    vi.setSystemTime(NOW);
    mockedCall.mockReset();
    answer();
    useStartDesign.setState({ design: "lounge" });
    useDashboard.setState({ editing: false });
    useSettings.setState({ use24HourClock: true });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it.each(START_DESIGNS.filter((d) => d.id !== "overview").map((d) => d.id))("shows greeting, time and the games in %s", async (design) => {
    useStartDesign.setState({ design });
    renderWithQuery(<HomePage />);
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(/^Guten Abend/);
    expect(screen.getByLabelText("Es ist 19:42 Uhr")).toBeInTheDocument();
    await waitFor(() => expect(document.querySelectorAll("[data-game]").length).toBe(4));
    // Played last comes first.
    expect(document.querySelector("[data-game]")).toHaveAttribute("data-game", "roblox");
    expect(mockedCall).toHaveBeenCalledWith("games_library");
  });

  it("starts a game with a click and shows that it starts", async () => {
    const user = userEvent.setup();
    renderWithQuery(<HomePage />);
    const tile = await screen.findByRole("button", { name: "Fortnite spielen (Favorit)" });
    await user.click(tile);
    expect(mockedCall).toHaveBeenCalledWith("games_launch", { id: "epic:Fortnite" });
    await waitFor(() => expect(tile).toHaveAttribute("data-launching"));
    expect(within(tile).getByText("Startet …")).toBeInTheDocument();
    // Screen readers hear it, too.
    expect(screen.getByText("„Fortnite“ startet …")).toHaveAttribute("aria-live", "polite");
  });

  it.each([
    ["lounge", "Läuft"],
    ["konsole", "Läuft gerade"],
    ["minimal", "Läuft gerade"],
    ["kiln", "Läuft"],
    ["karussell", "Läuft"],
  ] as const)("shows in %s which game runs, first on the shelf", async (design, words) => {
    answer({ games_running: () => ["epic:Fortnite"] });
    useStartDesign.setState({ design });
    renderWithQuery(<HomePage />);
    await waitFor(() => expect(document.querySelector("[data-game]")).toHaveAttribute("data-game", "epic:Fortnite"));
    expect(document.querySelectorAll("[data-running]")).toHaveLength(1);
    expect(screen.getAllByText(words).length).toBeGreaterThan(0);
  });

  it("brings a running game to the front instead of starting it", async () => {
    const user = userEvent.setup();
    answer({ games_running: () => ["roblox"], games_launch: () => "focused" });
    renderWithQuery(<HomePage />);
    const tile = await screen.findByRole("button", { name: "Roblox läuft, nach vorn holen" });
    expect(screen.getByRole("heading", { level: 2, name: "Läuft gerade" })).toBeInTheDocument();
    await user.click(tile);
    expect(mockedCall).toHaveBeenCalledWith("games_launch", { id: "roblox" });
    expect(await screen.findByText("„Roblox“ ist jetzt vorn.")).toBeInTheDocument();
    expect(tile).not.toHaveAttribute("data-launching");
    expect(screen.queryByText("Startet …")).not.toBeInTheDocument();
    fireEvent.contextMenu(tile, { clientX: 40, clientY: 50 });
    expect(within(screen.getByRole("menu", { name: "Roblox" })).getByRole("menuitem", { name: "Zum Spiel" })).toBeInTheDocument();
  });

  it("says that a game runs already when NOVA has no window to bring up", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, toFake: ["Date", "setTimeout", "clearTimeout"] });
    vi.setSystemTime(NOW);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    // Started elsewhere a moment ago: the page doesn't know yet, NOVA does.
    let running: string[] = [];
    answer({
      games_running: () => running,
      games_launch: () => {
        running = ["roblox"];
        return "running";
      },
    });
    renderWithQuery(<HomePage />);
    await user.click(await screen.findByRole("button", { name: "Roblox spielen" }));
    const tile = await screen.findByRole("button", { name: "Roblox läuft, nach vorn holen" });
    expect(within(tile).getByText("Läuft bereits")).toBeInTheDocument();
    expect(tile).not.toHaveAttribute("data-launching");
    await act(() => vi.advanceTimersByTimeAsync(NOTICE_SHOWN_MS + 100));
    expect(within(tile).queryByText("Läuft bereits")).not.toBeInTheDocument();
  });

  it("looks what runs only while a Start design is on screen", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, toFake: ["Date", "setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
    vi.setSystemTime(NOW);
    const looks = () => mockedCall.mock.calls.filter(([command]) => command === "games_running").length;
    const page = renderWithQuery(<HomePage />);
    await waitFor(() => expect(looks()).toBe(1));
    await act(() => vi.advanceTimersByTimeAsync(RUNNING_EVERY_MS * 2 + 200));
    expect(looks()).toBeGreaterThanOrEqual(2);
    // The widgets don't show games: no looks.
    act(() => useStartDesign.setState({ design: "overview" }));
    const before = looks();
    await act(() => vi.advanceTimersByTimeAsync(RUNNING_EVERY_MS * 3));
    expect(looks()).toBe(before);
    page.unmount();
    await act(() => vi.advanceTimersByTimeAsync(RUNNING_EVERY_MS * 3));
    expect(looks()).toBe(before);
  });

  it("counts in the console design only what can start now", async () => {
    useStartDesign.setState({ design: "konsole" });
    renderWithQuery(<HomePage />);
    // One of the four waits for an update.
    expect(await screen.findByText("3 Spiele bereit")).toBeInTheDocument();
  });

  it("shows a Store game's square logo with its name", async () => {
    answer({ games_library: () => [game("xbox:Mojang.Dungeons_8wekyb3d8bbwe", "Minecraft Dungeons", { source: "xbox", square: true, cover: "data:image/png;base64,AA==" })] });
    renderWithQuery(<HomePage />);
    const tile = await screen.findByRole("button", { name: "Minecraft Dungeons spielen" });
    expect(within(tile).getByText("Minecraft Dungeons")).toBeInTheDocument();
    expect(within(tile).getByText("Xbox")).toBeInTheDocument();
    expect(tile.querySelectorAll("img")).toHaveLength(2);
  });

  it("picks first, then starts, in the console design", async () => {
    const user = userEvent.setup();
    useStartDesign.setState({ design: "konsole" });
    renderWithQuery(<HomePage />);
    const fortnite = await screen.findByRole("button", { name: "Fortnite (Favorit)" });
    await user.click(fortnite);
    expect(mockedCall).not.toHaveBeenCalledWith("games_launch", expect.anything());
    expect(screen.getByRole("button", { name: "Fortnite (Favorit), gewählt: Enter spielt" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Spielen" }));
    expect(mockedCall).toHaveBeenCalledWith("games_launch", { id: "epic:Fortnite" });
  });

  it("opens and closes the menu with the console's own button", async () => {
    const user = userEvent.setup();
    useStartDesign.setState({ design: "konsole" });
    renderWithQuery(<HomePage />);
    const more = await screen.findByRole("button", { name: /^Mehr zu / });
    await user.click(more);
    expect(screen.getByRole("menu")).toBeInTheDocument();
    await user.click(more);
    await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
    await user.click(more);
    await user.click(screen.getByRole("heading", { level: 1 }));
    await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
  });

  it("marks a favourite from the right-click menu", async () => {
    const user = userEvent.setup();
    renderWithQuery(<HomePage />);
    const tile = await screen.findByRole("button", { name: "Roblox spielen" });
    fireEvent.contextMenu(tile, { clientX: 40, clientY: 50 });
    const menu = screen.getByRole("menu", { name: "Roblox" });
    await user.click(within(menu).getByRole("menuitem", { name: "Zu Favoriten" }));
    expect(mockedCall).toHaveBeenCalledWith("games_favourite", { id: "roblox", on: true });
    await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
    // Right away, without waiting for NOVA.
    expect(screen.getByRole("button", { name: "Roblox spielen (Favorit)" })).toBeInTheDocument();
  });

  it("starts a game once, also when another one is clicked in between", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, toFake: ["Date", "setTimeout", "clearTimeout"] });
    vi.setSystemTime(NOW);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    renderWithQuery(<HomePage />);
    const roblox = await screen.findByRole("button", { name: "Roblox spielen" });
    const fortnite = screen.getByRole("button", { name: "Fortnite spielen (Favorit)" });
    const starts = () => mockedCall.mock.calls.filter(([command]) => command === "games_launch").map(([, args]) => args!.id);
    await user.click(roblox);
    await user.click(fortnite);
    await user.click(roblox);
    await user.click(fortnite);
    expect(starts()).toEqual(["roblox", "epic:Fortnite"]);
    expect(fortnite).toHaveAttribute("data-launching");
    // A while later it may be started again.
    await act(() => vi.advanceTimersByTimeAsync(LAUNCH_SHOWN_MS + 500));
    expect(fortnite).not.toHaveAttribute("data-launching");
    await user.click(roblox);
    expect(starts()).toEqual(["roblox", "epic:Fortnite", "roblox"]);
  });

  it("keeps the games on the shelf when reading them again fails", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, toFake: ["Date", "setTimeout", "clearTimeout"] });
    vi.setSystemTime(NOW);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    renderWithQuery(<HomePage />);
    const roblox = await screen.findByRole("button", { name: "Roblox spielen" });
    answer({
      games_library: () => {
        throw new Error("busy");
      },
    });
    await user.click(roblox);
    const reads = () => mockedCall.mock.calls.filter(([command]) => command === "games_library").length;
    await act(() => vi.advanceTimersByTimeAsync(LAUNCH_SHOWN_MS + 3000));
    expect(reads()).toBeGreaterThan(1);
    expect(document.querySelectorAll("[data-game]")).toHaveLength(4);
    expect(screen.queryByText(/ließen sich gerade nicht lesen/)).not.toBeInTheDocument();
  });

  it("still learns the new order when a favourite is set while the games are read again", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, toFake: ["Date", "setTimeout", "clearTimeout"] });
    vi.setSystemTime(NOW);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    renderWithQuery(<HomePage />);
    await user.click(await screen.findByRole("button", { name: "Avatar: Frontiers of Pandora spielen" }));
    // NOVA is slow to read them again; meanwhile another game becomes a favourite.
    const fresh = [{ ...SAMPLE[3]!, lastPlayed: NOW.getTime() }, { ...SAMPLE[1]!, favourite: true }, SAMPLE[0]!, SAMPLE[2]!];
    let reads = 0;
    answer({ games_library: () => (++reads === 1 ? new Promise(() => {}) : fresh), games_favourite: () => ["roblox", "epic:Fortnite"] });
    await act(() => vi.advanceTimersByTimeAsync(LAUNCH_SHOWN_MS + 500));
    expect(reads).toBe(1);
    fireEvent.contextMenu(screen.getByRole("button", { name: "Roblox spielen" }), { clientX: 40, clientY: 50 });
    await user.click(screen.getByRole("menuitem", { name: "Zu Favoriten" }));
    await waitFor(() => expect(document.querySelector("[data-game]")).toHaveAttribute("data-game", "ubisoft:4740"));
    expect(screen.getByRole("button", { name: "Roblox spielen (Favorit)" })).toBeInTheDocument();
  });

  it("keeps a long drawn name to two lines, and gives way to what a tile says", async () => {
    const long = "The Elder Scrolls V: Skyrim Special Edition – Anniversary Upgrade Collection";
    const art = { cover: "data:image/jpeg;base64,AA==" };
    answer({ games_library: () => [game("a", long, { ready: false }), game("b", `${long} B`, { ...art, square: true }), game("c", `${long} C`, { ...art, wide: true })] });
    act(() => useStartDesign.getState().setDesign("lounge"));
    renderWithQuery(<HomePage />);
    const tile = (id: string) => document.querySelector(`[data-game="${id}"]`)!;
    await waitFor(() => expect(tile("a")).not.toBeNull());
    for (const id of ["a", "b", "c"]) {
      const name = tile(id).querySelector(".line-clamp-2")!;
      expect(name).toHaveTextContent(long);
      // "block" takes the clamp's own display away: the name ran over the whole tile.
      expect(name).not.toHaveClass("block");
      expect(name.closest(".nova-start-art-name")).not.toBeNull();
    }
    expect(within(tile("a") as HTMLElement).getByText("Update")).toHaveClass("nova-start-update");
  });

  it("finds a newly installed game when one comes back to NOVA after a while", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, toFake: ["Date"] });
    vi.setSystemTime(NOW);
    renderWithQuery(<HomePage />);
    await screen.findByRole("button", { name: "Roblox spielen" });
    const reads = () => mockedCall.mock.calls.filter(([command]) => command === "games_library").length;
    answer({ games_library: () => [...SAMPLE, game("gog:1", "Neues Spiel", { source: "gog" })] });
    const back = () => act(async () => void document.dispatchEvent(new Event("visibilitychange", { bubbles: true })));
    await back();
    expect(reads()).toBe(1);
    vi.setSystemTime(NOW.getTime() + 6 * 60_000);
    await back();
    expect(await screen.findByRole("button", { name: "Neues Spiel spielen" })).toBeInTheDocument();
    expect(reads()).toBe(2);
  });

  it("reads the games once more when one runs that has no picture yet", async () => {
    let reads = 0;
    answer({
      games_running: () => ["ubisoft:4740"],
      games_library: () => (++reads === 1 ? SAMPLE : SAMPLE.map((g) => (g.id === "ubisoft:4740" ? { ...g, icon: "data:image/png;base64,AA==" } : g))),
    });
    renderWithQuery(<HomePage />);
    const tile = await screen.findByRole("button", { name: "Avatar: Frontiers of Pandora läuft, nach vorn holen" });
    await waitFor(() => expect(tile.querySelector("img")).not.toBeNull());
    expect(reads).toBe(2);
  });

  it("asks for a missing picture only once", async () => {
    let reads = 0;
    answer({ games_running: () => ["roblox"], games_library: () => (reads++, SAMPLE) });
    renderWithQuery(<HomePage />);
    await screen.findByRole("button", { name: "Roblox läuft, nach vorn holen" });
    await waitFor(() => expect(reads).toBe(2));
    await act(() => new Promise((done) => setTimeout(done, 60)));
    expect(reads).toBe(2);
  });

  it("moves along the console's row with the arrow keys before anything has the focus", async () => {
    const user = userEvent.setup();
    useStartDesign.setState({ design: "konsole" });
    renderWithQuery(<HomePage />);
    await screen.findByRole("button", { name: "Roblox, gewählt: Enter spielt" });
    expect(document.body).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("button", { name: "Jurassic World Evolution 3, gewählt: Enter spielt" })).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(mockedCall).toHaveBeenCalledWith("games_launch", { id: "steam:2958130" });
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("button", { name: /^Fortnite/ })).toHaveFocus();
    // The cards to choose a design keep their arrow keys.
    await user.click(screen.getByRole("button", { name: /^Design der Startseite/ }));
    await user.keyboard("{ArrowLeft}");
    expect(useStartDesign.getState().design).toBe("lounge");
  });

  it("keeps the focus in the carousel at its ends, and turns it without a focus", async () => {
    const user = userEvent.setup();
    useStartDesign.setState({ design: "karussell" });
    renderWithQuery(<HomePage />);
    await screen.findByRole("button", { name: "Roblox spielen" });
    await user.keyboard("{ArrowRight}");
    await waitFor(() => expect(screen.getByRole("button", { name: "Jurassic World Evolution 3 spielen" })).toHaveFocus());
    const next = screen.getByRole("button", { name: "Nächstes Spiel" });
    next.focus();
    await user.keyboard("{Enter}");
    expect(next).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(next).toBeDisabled();
    await waitFor(() => expect(screen.getByRole("button", { name: "Avatar: Frontiers of Pandora spielen" })).toHaveFocus());
  });

  it("tells when a game does not start", async () => {
    const user = userEvent.setup();
    answer({
      games_launch: () => {
        throw new Error("gone");
      },
    });
    renderWithQuery(<HomePage />);
    const tile = await screen.findByRole("button", { name: "Roblox spielen" });
    await user.click(tile);
    await waitFor(() => expect(tile).not.toHaveAttribute("data-launching"));
  });

  it("switches designs, remembers the choice and still offers the overview", async () => {
    const user = userEvent.setup();
    await useDashboard.getState().load();
    renderWithQuery(<HomePage />);
    const button = screen.getByRole("button", { name: "Design der Startseite: Lounge" });
    expect(screen.queryByRole("radiogroup")).not.toBeInTheDocument();
    await user.click(button);
    const choices = within(screen.getByRole("radiogroup", { name: "Design der Startseite" }));
    expect(choices.getAllByRole("radio")).toHaveLength(START_DESIGNS.length);
    expect(choices.getByRole("radio", { name: "Lounge" })).toHaveFocus();
    await user.click(choices.getByRole("radio", { name: "Kiln" }));
    expect(localStorage.getItem(DESIGN_KEY)).toBe("kiln");
    // Chosen: the cards close, the button names the new design and has the focus again.
    expect(button).toHaveAccessibleName("Design der Startseite: Kiln");
    expect(button).toHaveFocus();
    await waitFor(() => expect(screen.queryByRole("radiogroup")).not.toBeInTheDocument());

    await user.click(button);
    await user.click(screen.getByRole("radio", { name: "Übersicht" }));
    expect(await screen.findByRole("button", { name: "Anpassen" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Start" })).not.toBeInTheDocument();
    // The same button, still in its place.
    expect(button).toBeInTheDocument();
    expect(button).toHaveAccessibleName("Design der Startseite: Übersicht");
  });

  it("tries the designs with the arrow keys while the cards stay open", async () => {
    const user = userEvent.setup();
    await useDashboard.getState().load();
    renderWithQuery(<HomePage />);
    await user.click(screen.getByRole("button", { name: /^Design der Startseite/ }));
    await user.keyboard("{ArrowRight}");
    expect(useStartDesign.getState().design).toBe("konsole");
    expect(screen.getByRole("radio", { name: "Konsole" })).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(useStartDesign.getState().design).toBe("karussell");
    // One stop for the Tab key.
    expect(screen.getAllByRole("radio").map((radio) => radio.tabIndex)).toEqual([-1, -1, -1, -1, 0, -1]);
    await user.keyboard("{End}");
    expect(useStartDesign.getState().design).toBe("overview");
    expect(screen.getByRole("radio", { name: "Übersicht" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "Design der Startseite: Übersicht" })).toHaveFocus();
    await waitFor(() => expect(screen.queryByRole("radiogroup")).not.toBeInTheDocument());
  });

  it("closes the cards with a click beside them", async () => {
    const user = userEvent.setup();
    renderWithQuery(<HomePage />);
    await user.click(screen.getByRole("button", { name: /^Design der Startseite/ }));
    await user.click(screen.getByRole("heading", { level: 1 }));
    await waitFor(() => expect(screen.queryByRole("radiogroup")).not.toBeInTheDocument());
    expect(useStartDesign.getState().design).toBe("lounge");
  });

  it("leaves customizing when a Start design is chosen from the overview", async () => {
    const user = userEvent.setup();
    await useDashboard.getState().load();
    useStartDesign.setState({ design: "overview" });
    renderWithQuery(<HomePage />);
    await user.click(await screen.findByRole("button", { name: "Anpassen" }));
    expect(useDashboard.getState().editing).toBe(true);
    await user.click(screen.getByRole("button", { name: /^Design der Startseite/ }));
    await user.click(screen.getByRole("radio", { name: "Konsole" }));
    expect(await screen.findByRole("region", { name: "Start" })).toBeInTheDocument();
    expect(useStartDesign.getState().design).toBe("konsole");
    expect(useDashboard.getState().editing).toBe(false);
  });

  it("keeps the menu's focus where it is when another start ends meanwhile", async () => {
    const user = userEvent.setup();
    answer({ games_launch: () => new Promise((_, fail) => setTimeout(() => fail(new Error("gone")), 60)) });
    renderWithQuery(<HomePage />);
    const roblox = await screen.findByRole("button", { name: "Roblox spielen" });
    await user.click(roblox);
    fireEvent.contextMenu(screen.getByRole("button", { name: "Fortnite spielen (Favorit)" }), { clientX: 40, clientY: 50 });
    const menu = screen.getByRole("menu", { name: "Fortnite" });
    await user.keyboard("{ArrowDown}");
    const remove = within(menu).getByRole("menuitem", { name: "Aus Favoriten entfernen" });
    expect(remove).toHaveFocus();
    // The first start fails and ends: the menu stays as it was.
    await waitFor(() => expect(roblox).not.toHaveAttribute("data-launching"));
    expect(remove).toHaveFocus();
  });

  it("keeps the front game in the carousel when the shelf reorders after a start", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, toFake: ["Date", "setTimeout", "clearTimeout"] });
    vi.setSystemTime(NOW);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    useStartDesign.setState({ design: "karussell" });
    renderWithQuery(<HomePage />);
    await user.click(await screen.findByRole("button", { name: "Nächstes Spiel" }));
    const front = screen.getByRole("button", { name: "Jurassic World Evolution 3 spielen" });
    // Started now, so played last: NOVA sends it first from now on.
    answer({ games_library: () => [{ ...SAMPLE[0]!, lastPlayed: NOW.getTime() }, ...SAMPLE.slice(1)] });
    await user.click(front);
    await act(() => vi.advanceTimersByTimeAsync(LAUNCH_SHOWN_MS + 500));
    await waitFor(() => expect(document.querySelector("[data-game]")).toHaveAttribute("data-game", "steam:2958130"));
    expect(screen.getByRole("button", { name: "Jurassic World Evolution 3 spielen" })).toBeInTheDocument();
  });

  it("draws a game's own look when its cover doesn't load", async () => {
    renderWithQuery(<HomePage />);
    const tile = await screen.findByRole("button", { name: "Jurassic World Evolution 3 spielen" });
    const cover = tile.querySelector("img")!;
    expect(within(tile).queryByText("JW")).not.toBeInTheDocument();
    fireEvent.error(cover);
    expect(within(tile).getByText("JW")).toBeInTheDocument();
    expect(tile.querySelector("img")).toBeNull();
  });

  it("brings the overview when the widgets are being customized", () => {
    act(() => useDashboard.setState({ editing: true }));
    renderWithQuery(<HomePage />);
    expect(useStartDesign.getState().design).toBe("overview");
  });

  it("says where the games are outside the desktop app and offers a retry on errors", async () => {
    answer({
      games_library: () => {
        throw new NativeUnavailableError("games_library");
      },
    });
    const first = renderWithQuery(<HomePage />);
    expect(await screen.findByText("Deine Spiele zeigt NOVA in der Desktop-App.")).toBeInTheDocument();
    first.unmount();

    const user = userEvent.setup();
    answer({
      games_library: () => {
        throw new Error("broken");
      },
    });
    useStartDesign.setState({ design: "minimal" });
    renderWithQuery(<HomePage />);
    expect(await screen.findByText("Deine Spiele ließen sich gerade nicht lesen.")).toBeInTheDocument();
    answer();
    await user.click(screen.getByRole("button", { name: "Nochmal" }));
    await waitFor(() => expect(document.querySelectorAll("[data-game]").length).toBe(4));
  });

  it("says so when no games were found", async () => {
    answer({ games_library: () => [] });
    useStartDesign.setState({ design: "karussell" });
    renderWithQuery(<HomePage />);
    expect(await screen.findByText(/Noch keine Spiele gefunden/)).toBeInTheDocument();
  });
});
