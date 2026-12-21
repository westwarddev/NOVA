import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { byLetter, DockFind, type DockFindHome, type DockFindings, type DockFindMore, type DockFound, forgetDockFind, gridStep, letterOf, loadDockFindIcons, refreshDockFindHome, resultGroups, useDockFindPrefetch, whenText } from "./DockFind";

const app = (id: string, name: string, change: Partial<DockFound> = {}): DockFound => ({ kind: "app", id, name, detail: "App", tag: "", icon: null, ...change });
const file = (id: string, name: string, change: Partial<DockFound> = {}): DockFound => ({ kind: "file", id, name, detail: "C:\\Users\\me\\Documents", tag: "pdf", icon: null, ...change });
const place = (id: string, name: string, tag: "setting" | "nova"): DockFound => ({ kind: "place", id, name, detail: "", tag, icon: null });
const NOTHING: DockFindings = { apps: [], places: [], files: [], recent: false };

const HOME: DockFindHome = {
  name: "Luca",
  pinned: [app("a1", "Edge", { pinned: true }), app("a2", "Spotify", { pinned: true }), { ...app("p1", "obs64", { pinned: true }), kind: "pin" }, app("a4", "Discord"), app("a5", "Steam"), app("a6", "Paint"), app("a7", "Rechner"), app("a8", "Fotos")],
  recent: [file("f1", "Rechnung.pdf", { at: Date.now() - 60_000 }), app("a9", "Blender", { at: Date.now() - 3_600_000 }), file("f2", "Urlaub.jpg", { tag: "jpg", at: Date.now() - 86_400_000 })],
  all: [app("a1", "Edge", { pinned: true }), app("a9", "Blender"), app("a2", "Spotify", { pinned: true }), app("a10", "7-Zip"), app("a11", "Ägypten-Atlas"), app("a5", "Steam")],
  power: null,
};

function fakeMore(change: Partial<DockFindMore> = {}): DockFindMore & { [K in keyof DockFindMore]-?: ReturnType<typeof vi.fn> } {
  return {
    home: vi.fn(async () => HOME),
    icons: vi.fn(async (ids: string[]) => Object.fromEntries(ids.map((id) => [id, id === "a1" ? "data:image/png;base64,AAAA" : null]))),
    pin: vi.fn(async () => {}),
    power: vi.fn(async (action: string) => (action === "shutdown" || action === "restart" ? Date.now() + 30_000 : null)),
    ...change,
  } as never;
}

function setup(more?: DockFindMore, onFind = vi.fn(async (_query: string): Promise<DockFindings> => NOTHING)) {
  const props = { onFind, onOpen: vi.fn(), keyboard: vi.fn(), onClose: vi.fn() };
  render(<DockFind {...props} more={more} />);
  return { ...props, field: screen.getByRole("combobox", { name: "Suchen" }) };
}

beforeEach(() => forgetDockFind());

describe("the start panel's helpers", () => {
  it("move through tiles and rows the way one sees them", () => {
    const home = [
      { count: 8, columns: 6 },
      { count: 3, columns: 2 },
    ];
    expect(gridStep(home, 1, true)).toBe(7);
    // Into the shorter last row: its last tile.
    expect(gridStep(home, 4, true)).toBe(7);
    // Out of the tiles into the two columns below, by their share of the width.
    expect(gridStep(home, 7, true)).toBe(8);
    expect(gridStep(home, 6, true)).toBe(8);
    expect(gridStep(home, 9, false)).toBe(7);
    expect(gridStep(home, 8, false)).toBe(7);
    // Two full rows of tiles: the left column leads up to the second tile, the right one to the fifth.
    expect(gridStep([{ count: 12, columns: 6 }, { count: 2, columns: 2 }], 12, false)).toBe(7);
    expect(gridStep([{ count: 12, columns: 6 }, { count: 2, columns: 2 }], 13, false)).toBe(10);
    expect(gridStep(home, 3, false)).toBeNull();
    expect(gridStep(home, 10, true)).toBeNull();
    // Empty sections are skipped; a letter's apps lead to the next letter's.
    expect(gridStep([{ count: 2, columns: 6 }, { count: 0, columns: 2 }, { count: 2, columns: 2 }], 1, true)).toBe(2);
    expect(gridStep([{ count: 3, columns: 2 }, { count: 3, columns: 2 }], 2, true)).toBe(3);
    expect(gridStep([{ count: 3, columns: 2 }, { count: 3, columns: 2 }], 3, false)).toBe(2);
  });

  it("list every app under its letter, Windows' way", () => {
    expect(letterOf("Ägypten-Atlas")).toBe("A");
    expect(letterOf("éclair")).toBe("E");
    expect(letterOf("7-Zip")).toBe("#");
    expect(letterOf("  zoom")).toBe("Z");
    expect(letterOf("Ölwechsel")).toBe("O");
    expect(letterOf("@home")).toBe("#");
    // A capital of two letters ("ß" → "SS", "ﬁ" → "FI") still gives one: no app is lost.
    expect(letterOf("ßtadt")).toBe("S");
    expect(letterOf("ﬁlm")).toBe("F");
    const groups = byLetter([app("1", "Zoom"), app("2", "bar"), app("3", "7-Zip"), app("4", "Äpfel"), app("5", "Bär"), app("6", "apple"), app("7", "ﬁlm")]);
    expect(groups.map((g) => g.letter)).toEqual(["#", "A", "B", "F", "Z"]);
    expect(groups[1]!.apps.map((a) => a.name)).toEqual(["Äpfel", "apple"]);
    expect(groups.flatMap((g) => g.apps)).toHaveLength(7);
  });

  it("load icons once when two ask at the same time, and don't ask for unknown ones over and over", async () => {
    const more = fakeMore();
    const ids = Array.from({ length: 130 }, (_, i) => `x${i}`);
    await Promise.all([loadDockFindIcons(more, ids), loadDockFindIcons(more, ids)]);
    const asked = more.icons.mock.calls.flatMap(([part]) => part as string[]);
    expect(asked).toHaveLength(130);
    expect(new Set(asked).size).toBe(130);
    expect(more.icons.mock.calls.every(([part]) => (part as string[]).length <= 60)).toBe(true);
    // Rust leaves unknown ids out: asked once a round, not in a loop.
    const none = fakeMore({ icons: vi.fn(async () => ({})) });
    await loadDockFindIcons(none, ["gone"]);
    expect(none.icons).toHaveBeenCalledTimes(1);
  });

  it("ask for the start view once more when a pin came while it was on its way", async () => {
    let answer: (home: DockFindHome) => void = () => {};
    const more = fakeMore({ home: vi.fn(() => new Promise<DockFindHome>((resolve) => (answer = resolve))) });
    const first = refreshDockFindHome(more);
    // Opening joins the call on its way …
    expect(refreshDockFindHome(more)).toBe(first);
    expect(more.home).toHaveBeenCalledTimes(1);
    // … a pin doesn't: that call is from before it.
    void refreshDockFindHome(more, true);
    answer(HOME);
    await waitFor(() => expect(more.home).toHaveBeenCalledTimes(2));
    answer({ ...HOME, name: "Nach dem Pin" });
    expect((await first)?.name).toBe("Nach dem Pin");
  });

  it("say when something was opened, in German", () => {
    const now = new Date(2026, 11, 14, 18, 0);
    expect(whenText(new Date(2026, 11, 14, 14, 2).getTime(), now)).toBe("Heute, 14:02");
    expect(whenText(new Date(2026, 11, 13, 9, 15).getTime(), now)).toBe("Gestern, 09:15");
    expect(whenText(new Date(2026, 11, 11, 9, 15).getTime(), now)).toBe("Freitag");
    expect(whenText(new Date(2026, 10, 2, 9, 5).getTime(), now)).toBe("2. Nov.");
    expect(whenText(new Date(2025, 11, 12).getTime(), now)).toBe("12. Dez. 2025");
  });

  it("put the best match first and the rest in Windows' groups", () => {
    const found: DockFindings = { apps: [app("a", "Sound Booster")], places: [place("sound", "Sound", "setting"), place("nova-live", "NOVA – Live-Infos", "nova")], files: [file("f", "sound.pdf")], recent: false, best: "place" };
    const groups = resultGroups(found, "sound");
    expect(groups.map((g) => [g.title, g.rows.map((r) => r.name)])).toEqual([
      ["Beste Übereinstimmung", ["Sound"]],
      ["Apps", ["Sound Booster"]],
      ["Dateien", ["sound.pdf"]],
      ["NOVA", ["NOVA – Live-Infos"]],
      ["Web", ["„sound“ im Web suchen"]],
    ]);
    // Without Rust's word on it: the first app.
    expect(resultGroups({ ...found, best: undefined }, "")[0]!.rows[0]!.name).toBe("Sound Booster");
    expect(resultGroups(NOTHING, "")).toEqual([]);
  });
});

describe("the start panel", () => {
  it("shows the tiles, what was opened last and the user, and opens a tile by keys", async () => {
    const more = fakeMore();
    const { field, onOpen, keyboard, onClose } = setup(more);
    expect(keyboard).toHaveBeenCalledWith(true);
    const tiles = await screen.findByRole("listbox", { name: "Angeheftet" });
    expect(within(tiles).getAllByRole("option")).toHaveLength(8);
    expect(within(screen.getByRole("listbox", { name: "Empfohlen" })).getAllByRole("option").map((o) => o.textContent)).toEqual([expect.stringContaining("Rechnung.pdf"), expect.stringContaining("Blender"), expect.stringContaining("Urlaub.jpg")]);
    expect(screen.getByText("Luca")).toBeInTheDocument();
    // The tiles' and recent apps' icons were asked for; the one that came is drawn.
    await waitFor(() => expect(more.icons).toHaveBeenCalledWith(["a1", "a2", "p1", "a4", "a5", "a6", "a7", "a8", "a9"]));
    await waitFor(() => expect(within(tiles).getAllByRole("option")[0]!.querySelector("img")).not.toBeNull());

    fireEvent.keyDown(field, { key: "ArrowDown" });
    expect(field).toHaveAttribute("aria-activedescendant", "nova-search-o-0");
    fireEvent.keyDown(field, { key: "ArrowRight" });
    fireEvent.keyDown(field, { key: "ArrowRight" });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(onOpen).toHaveBeenCalledWith("pin", "p1");
    expect(keyboard).toHaveBeenLastCalledWith(false, false);
    expect(onClose).toHaveBeenCalledTimes(1);
    // Down from the tiles into "Empfohlen", up from the first row back to the field.
    fireEvent.keyDown(field, { key: "ArrowDown" });
    fireEvent.keyDown(field, { key: "ArrowDown" });
    expect(field).toHaveAttribute("aria-activedescendant", "nova-search-o-8");
    fireEvent.keyDown(field, { key: "Enter", shiftKey: true });
    expect(onOpen).toHaveBeenLastCalledWith("folder", "f1");
    fireEvent.keyDown(field, { key: "ArrowUp" });
    fireEvent.keyDown(field, { key: "ArrowUp" });
    fireEvent.keyDown(field, { key: "ArrowUp" });
    expect(field).not.toHaveAttribute("aria-activedescendant");
    fireEvent.keyDown(field, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(3);
  });

  it("lists every app from A to Z, jumps by letter and comes back", async () => {
    const more = fakeMore();
    const { field, onOpen, onClose } = setup(more);
    fireEvent.click(await screen.findByRole("button", { name: /Alle Apps/ }));
    const list = screen.getByRole("listbox", { name: "Alle Apps" });
    expect(within(list).getAllByRole("option").map((o) => o.querySelector(".nova-search-name")?.textContent)).toEqual(["7-Zip", "Ägypten-Atlas", "Blender", "Edge", "Spotify", "Steam"]);
    expect(within(list).getAllByRole("button").map((b) => b.textContent)).toEqual(["#", "A", "B", "E", "S"]);
    await waitFor(() => expect(more.icons).toHaveBeenCalledWith(expect.arrayContaining(["a10", "a11"])));
    // The letters: only the ones there can be chosen.
    fireEvent.click(within(list).getByRole("button", { name: "E" }));
    const letters = screen.getByRole("dialog", { name: "Zu einem Buchstaben springen" });
    expect(within(letters).getByRole("button", { name: "C" })).toBeDisabled();
    fireEvent.click(within(letters).getByRole("button", { name: "S" }));
    expect(field).toHaveAttribute("aria-activedescendant", "nova-search-o-4");
    fireEvent.keyDown(field, { key: "ArrowRight" });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(onOpen).toHaveBeenCalledWith("app", "a5");
    // Escape: back to the start, then closed.
    fireEvent.keyDown(field, { key: "Escape" });
    expect(screen.getByRole("listbox", { name: "Angeheftet" })).toBeInTheDocument();
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(field, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("shows typed words' best match large, with what can be done with it", async () => {
    const onFind = vi.fn(async (query: string): Promise<DockFindings> => (query ? { apps: [app("a1", "Rechner")], places: [], files: [file("f1", "Rechnung.pdf")], recent: false, best: "file" } : NOTHING));
    const { field, onOpen } = setup(fakeMore(), onFind);
    fireEvent.change(field, { target: { value: "rech" } });
    await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(3));
    const hero = screen.getByRole("complementary");
    expect(within(hero).getByText("Beste Übereinstimmung")).toBeInTheDocument();
    expect(within(hero).getByText("Rechnung.pdf")).toBeInTheDocument();
    fireEvent.click(within(hero).getByRole("button", { name: /Speicherort öffnen/ }));
    expect(onOpen).toHaveBeenCalledWith("folder", "f1");
    // The next one: an app, which can go onto the dock.
    fireEvent.keyDown(field, { key: "ArrowDown" });
    expect(within(screen.getByRole("complementary")).getByRole("button", { name: /An Dock anheften/ })).toBeInTheDocument();
  });

  it("opens the first result when Enter came before the answer", async () => {
    let answer: (found: DockFindings) => void = () => {};
    const onFind = vi.fn((query: string) => (query ? new Promise<DockFindings>((resolve) => (answer = resolve)) : Promise.resolve(NOTHING)));
    const { field, onOpen } = setup(fakeMore(), onFind);
    fireEvent.change(field, { target: { value: "spo" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(onOpen).not.toHaveBeenCalled();
    await waitFor(() => expect(onFind).toHaveBeenCalledWith("spo"));
    act(() => answer({ apps: [app("a2", "Spotify")], places: [], files: [], recent: false, best: "app" }));
    await waitFor(() => expect(onOpen).toHaveBeenCalledWith("app", "a2"));
  });

  it("pins an app to the dock with a right-click", async () => {
    const more = fakeMore();
    setup(more);
    const tiles = await screen.findByRole("listbox", { name: "Angeheftet" });
    fireEvent.contextMenu(within(tiles).getByText("Discord"));
    fireEvent.click(screen.getByRole("menuitem", { name: "An Dock anheften" }));
    await waitFor(() => expect(more.pin).toHaveBeenCalledWith("app", "a4", true));
    expect(await screen.findByText("Discord ist jetzt im Dock.")).toBeInTheDocument();
    // An app on the dock comes off it the same way, also by keys.
    fireEvent.contextMenu(within(tiles).getByText("Edge"));
    const field = screen.getByRole("combobox", { name: "Suchen" });
    fireEvent.keyDown(field, { key: "ArrowDown" });
    expect(screen.getByRole("menuitem", { name: "Vom Dock lösen" })).toHaveAttribute("data-on");
    fireEvent.keyDown(field, { key: "Enter" });
    await waitFor(() => expect(more.pin).toHaveBeenCalledWith("app", "a1", false));
  });

  it("asks twice before it shuts the PC down, and can call it off", async () => {
    const more = fakeMore();
    const { onClose } = setup(more);
    fireEvent.click(await screen.findByRole("button", { name: "Ein/Aus" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Herunterfahren" }));
    expect(more.power).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("menuitem", { name: /Wirklich herunterfahren/ }));
    await waitFor(() => expect(more.power).toHaveBeenCalledWith("shutdown"));
    expect(await screen.findByRole("status")).toHaveTextContent(/Herunterfahren in 0:(29|30)/);
    fireEvent.click(screen.getByRole("button", { name: "Abbrechen" }));
    await waitFor(() => expect(more.power).toHaveBeenLastCalledWith("cancel"));
    expect(onClose).not.toHaveBeenCalled();
    // Locking needs no second click; the panel goes first.
    fireEvent.click(screen.getByRole("button", { name: "Ein/Aus" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Sperren" }));
    expect(onClose).toHaveBeenCalled();
    expect(more.power).toHaveBeenLastCalledWith("lock");
  });

  it("lets Escape close only what lies on top; the dock hears only the last one", async () => {
    const dock = vi.fn();
    const listen = (event: KeyboardEvent) => void (event.key === "Escape" && dock());
    // DockView closes every card on an Escape that reaches the window.
    window.addEventListener("keydown", listen);
    try {
      const { field, onClose } = setup(fakeMore());
      await waitFor(() => expect(screen.getByText("Discord")).toBeInTheDocument());
      fireEvent.contextMenu(screen.getByText("Discord"));
      expect(screen.getByRole("menu")).toBeInTheDocument();
      fireEvent.keyDown(field, { key: "Escape" });
      expect(screen.queryByRole("menu")).toBeNull();
      const power = screen.getByRole("button", { name: "Ein/Aus" });
      fireEvent.click(power);
      fireEvent.keyDown(power, { key: "Escape" });
      expect(screen.queryByRole("menu")).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: /Alle Apps/ }));
      fireEvent.click(within(screen.getByRole("listbox", { name: "Alle Apps" })).getByRole("button", { name: "B" }));
      fireEvent.keyDown(field, { key: "Escape" });
      expect(screen.queryByRole("dialog", { name: "Zu einem Buchstaben springen" })).toBeNull();
      fireEvent.keyDown(field, { key: "Escape" });
      expect(screen.getByRole("listbox", { name: "Angeheftet" })).toBeInTheDocument();
      expect(dock).not.toHaveBeenCalled();
      expect(onClose).not.toHaveBeenCalled();
      fireEvent.keyDown(field, { key: "Escape" });
      expect(onClose).toHaveBeenCalledTimes(1);
      expect(dock).toHaveBeenCalledTimes(1);
    } finally {
      window.removeEventListener("keydown", listen);
    }
  });

  it("drops answers for words no longer typed, and an Enter given for them", async () => {
    const answers = new Map<string, (found: DockFindings) => void>();
    const onFind = vi.fn((query: string) => new Promise<DockFindings>((resolve) => answers.set(query, resolve)));
    const { field, onOpen } = setup(fakeMore(), onFind);
    const found = (name: string): DockFindings => ({ apps: [app(`id-${name}`, name)], places: [], files: [], recent: false, best: "app" });
    // Out of order: the later words' answer first; the earlier one's, after it, counts for nothing.
    fireEvent.change(field, { target: { value: "sp" } });
    await waitFor(() => expect(onFind).toHaveBeenCalledWith("sp"));
    fireEvent.change(field, { target: { value: "spo" } });
    await waitFor(() => expect(onFind).toHaveBeenCalledWith("spo"));
    await act(async () => answers.get("spo")!(found("Spotify")));
    await act(async () => answers.get("sp")!(found("Speedtest")));
    expect(screen.getByRole("complementary")).toHaveTextContent("Spotify");
    expect(screen.queryByText("Speedtest")).toBeNull();
    // Enter before the answer, then the field emptied: the late answer neither chooses nor opens …
    fireEvent.change(field, { target: { value: "abc" } });
    await waitFor(() => expect(onFind).toHaveBeenCalledWith("abc"));
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.change(field, { target: { value: "" } });
    await act(async () => answers.get("abc")!(found("Abc-App")));
    expect(field).not.toHaveAttribute("aria-activedescendant");
    // … and the next words' answer doesn't open its first by that old Enter.
    fireEvent.change(field, { target: { value: "x" } });
    await waitFor(() => expect(onFind).toHaveBeenCalledWith("x"));
    await act(async () => answers.get("x")!(found("Xbox")));
    expect(screen.getByRole("complementary")).toHaveTextContent("Xbox");
    expect(onOpen).not.toHaveBeenCalled();
  });

  it("jumps to a letter's first apps, also back up the list", async () => {
    const scrolled: Element[] = [];
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this);
    };
    try {
      const { field } = setup(fakeMore());
      fireEvent.click(await screen.findByRole("button", { name: /Alle Apps/ }));
      const list = screen.getByRole("listbox", { name: "Alle Apps" });
      fireEvent.click(within(list).getByRole("button", { name: "S" }));
      fireEvent.click(within(screen.getByRole("dialog", { name: "Zu einem Buchstaben springen" })).getByRole("button", { name: "B" }));
      // The group itself (its letter sticks to the group's end once scrolled past).
      expect(scrolled.at(-1)).toHaveAttribute("aria-label", "B");
      expect(field).toHaveAttribute("aria-activedescendant", "nova-search-o-2");
    } finally {
      delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView;
    }
  });

  it("asks again when the second click on the power menu comes much later", async () => {
    const more = fakeMore();
    setup(more);
    const button = await screen.findByRole("button", { name: "Ein/Aus" });
    await waitFor(() => expect(screen.getByText("Luca")).toBeInTheDocument());
    vi.useFakeTimers();
    try {
      fireEvent.click(button);
      fireEvent.click(screen.getByRole("menuitem", { name: "Neu starten" }));
      expect(screen.getByRole("menuitem", { name: /Wirklich neu starten/ })).toBeInTheDocument();
      act(() => void vi.advanceTimersByTime(7000));
      expect(screen.queryByRole("menuitem", { name: /Wirklich neu starten/ })).toBeNull();
      fireEvent.click(screen.getByRole("menuitem", { name: "Neu starten" }));
      expect(more.power).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("offers no pinning for a dock app just taken off", async () => {
    const gone = { ...app("p9", "Gimp", { pinned: false }), kind: "pin" as const };
    setup(fakeMore({ home: vi.fn(async () => ({ ...HOME, pinned: [gone] })) }));
    await waitFor(() => expect(screen.getByText("Gimp")).toBeInTheDocument());
    fireEvent.contextMenu(screen.getByText("Gimp"));
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("without the start view's data: the files opened last and the search, no power button", async () => {
    const onFind = vi.fn(async (query: string): Promise<DockFindings> => (query ? NOTHING : { ...NOTHING, files: [file("f1", "Rechnung.pdf")], recent: true }));
    setup(undefined, onFind);
    expect(await screen.findByText("Rechnung.pdf")).toBeInTheDocument();
    expect(screen.getByText("Zuletzt geöffnet")).toBeInTheDocument();
    expect(screen.queryByRole("listbox", { name: "Angeheftet" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Ein/Aus" })).toBeNull();
  });

  it("is ready before it opens: the start view, then the icons", async () => {
    vi.useFakeTimers();
    try {
      const more = fakeMore();
      function Dock() {
        useDockFindPrefetch(more);
        return null;
      }
      render(<Dock />);
      expect(more.home).not.toHaveBeenCalled();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1500);
        for (let i = 0; i < 30; i++) await Promise.resolve();
      });
      expect(more.home).toHaveBeenCalledTimes(1);
      expect(more.icons).toHaveBeenCalledWith(expect.arrayContaining(["a1", "p1", "a9"]));
      expect(more.icons).toHaveBeenLastCalledWith(["a10", "a11"]);
      // Known icons aren't asked for again.
      await loadDockFindIcons(more, ["a1", "a10"]);
      expect(more.icons).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });
});
