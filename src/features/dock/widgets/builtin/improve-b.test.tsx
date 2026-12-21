import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DockApp, DockWidget, DockWidgetSize } from "../../types";
import { DockDataContext } from "../context";
import { clearWidgetAlert, forgetWidgetData, useWidgetAlert } from "../runtime";
import type { DockWidgetDefinition } from "../types";
import { categoryMinutes, categoryOf, type Clip, clipboardWidget, clipState, countMinute, findClips, goalDue, type ScreenCategory, screenTimeWidget } from "./daily";
import { nextHot, sparkMood, sparkWidget } from "./fun";
import {
  addToWeek,
  bestOfWeek,
  capitalsWidget,
  cleanWeeks,
  DAILY_KINDS,
  dailyMet,
  type DailyRecord,
  dailyStreak,
  dailyTask,
  dailyText,
  daySeed,
  finishDaily,
  mathquizWidget,
  pairsWidget,
  rollDaily,
  shiftDay,
  snakeWidget,
  tictactoeWidget,
  weekKey,
} from "./games";
import { birthdayAlert, birthdaysWidget, type Person, plantAsks, plantState, plantWidget, workdayEndDue, workdayEndText, workdayState, workdayWidget } from "./life";

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const propsFor = (definition: DockWidgetDefinition, size: DockWidgetSize, change: { preview?: boolean; id?: string; keyboard?: (on: boolean) => void } = {}) => {
  const widget: DockWidget = { id: change.id ?? `${definition.kind}-b`, kind: definition.kind, size, zone: "tail", index: 0, config: {} };
  return { widget, config: definition.defaults, setConfig: vi.fn(), size, vertical: false, preview: change.preview ?? true, keyboard: change.keyboard ?? vi.fn(), closeCard: vi.fn() };
};
/** Shows a widget's badge (what the dock draws on its tile). */
function Badge({ id }: { id: string }) {
  const alert = useWidgetAlert(id);
  return <i data-testid={`badge-${id}`}>{alert ? String(alert.badge) : ""}</i>;
}
const WORK = { start: "09:00", end: "17:00", days: [1, 2, 3, 4, 5], lunch: false, lunchAt: "12:30", lunchMinutes: 30 };

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  forgetWidgetData();
});

describe("Zwischenablage", () => {
  const clips: Clip[] = [
    { id: 1, text: "Treffen am Freitag im Café", at: 3, pinned: true, cut: false },
    { id: 2, text: "", at: 2, pinned: false, cut: false, image: { thumb: "data:image/png;base64,AA", width: 1920, height: 1080, full: true } },
    { id: 3, text: "Einkaufsliste: Milch, Eier", at: 1, pinned: false, cut: false },
  ];

  it("reads what Rust sends, and finds texts by every word and pictures by what they are", () => {
    expect(clipState({ clips, keep: true })).toEqual({ clips, keep: true });
    expect(clipState(clips)).toEqual({ clips, keep: false });
    expect(clipState(null)).toEqual({ clips: [], keep: false });
    expect(findClips(clips, "").map((c) => c.id)).toEqual([1, 2, 3]);
    expect(findClips(clips, "freitag CAFÉ").map((c) => c.id)).toEqual([1]);
    expect(findClips(clips, "milch brot").map((c) => c.id)).toEqual([]);
    expect(findClips(clips, "bild").map((c) => c.id)).toEqual([2]);
    expect(findClips(clips, "1920").map((c) => c.id)).toEqual([2]);
  });

  it("shows pictures and a search as a picture, without taking the keyboard", () => {
    const keyboard = vi.fn();
    const Card = clipboardWidget.Card!;
    const { container } = render(wrap(<Card {...propsFor(clipboardWidget, "s", { keyboard })} />));
    expect(container.querySelector(".nova-w-clip-pic img")).not.toBeNull();
    const search = screen.getByRole("textbox", { name: "In der Zwischenablage suchen" });
    fireEvent.pointerDown(search);
    fireEvent.change(search, { target: { value: "einkauf" } });
    expect(screen.getByText(/Einkaufsliste/)).toBeInTheDocument();
    expect(screen.queryByText(/Treffen am Freitag/)).toBeNull();
    fireEvent.change(search, { target: { value: "gibtsnicht" } });
    expect(screen.getByText(/Nichts gefunden/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Angeheftete behalten" })).toHaveAttribute("aria-pressed", "false");
    expect(keyboard).not.toHaveBeenCalledWith(true);
    for (const size of clipboardWidget.sizes) {
      const tile = render(wrap(<clipboardWidget.Tile {...propsFor(clipboardWidget, size)} />));
      expect(tile.container.querySelector(".nova-dock-tile")).not.toBeNull();
      tile.unmount();
    }
  });
});

describe("Bildschirmzeit", () => {
  it("knows the usual apps' categories by name, and the user's choice first", () => {
    const of = (name: string) => categoryOf({ id: name, name });
    expect(of("Roblox")).toBe("games");
    expect(of("Steam")).toBe("games");
    expect(of("Counter-Strike 2")).toBe("games");
    expect(of("Microsoft Edge")).toBe("web");
    expect(of("Google Chrome")).toBe("web");
    expect(of("Opera GX")).toBe("web");
    expect(of("Discord")).toBe("social");
    expect(of("WhatsApp")).toBe("social");
    expect(of("Visual Studio Code")).toBe("work");
    expect(of("Microsoft Word")).toBe("work");
    expect(of("Excel")).toBe("work");
    expect(of("Spotify")).toBe("media");
    expect(of("Datei-Explorer")).toBe("other");
    expect(of("WordPad Deluxe")).toBe("other");
    expect(categoryOf({ id: "x", name: "Spotify" }, { x: "work" })).toBe("work");
  });

  it("adds up a day by category, keeps what else it knows, and says the goal once a day", () => {
    let data: { days: Record<string, Record<string, { name: string; minutes: number }>>; cats: Record<string, ScreenCategory>; alerted?: string } = { days: {}, cats: { b: "games" }, alerted: "2026-12-13" };
    data = countMinute(data, "2026-12-14", { id: "a", name: "Microsoft Edge" });
    data = countMinute(data, "2026-12-14", { id: "a", name: "Microsoft Edge" });
    data = countMinute(data, "2026-12-14", { id: "b", name: "Mein Tool" });
    expect(data.cats).toEqual({ b: "games" });
    expect(data.alerted).toBe("2026-12-13");
    expect(categoryMinutes(data.days["2026-12-14"], data.cats)).toEqual({ games: 1, work: 0, web: 2, social: 0, media: 0, other: 0 });
    expect(goalDue(120, 0, undefined, "2026-12-14")).toBe(false);
    expect(goalDue(119, 120, undefined, "2026-12-14")).toBe(false);
    expect(goalDue(120, 120, "2026-12-13", "2026-12-14")).toBe(true);
    expect(goalDue(180, 120, "2026-12-14", "2026-12-14")).toBe(false);
  });

  it("draws a donut by category, a week by category and a goal, as a picture", () => {
    const Card = screenTimeWidget.Card!;
    const { container } = render(wrap(<Card {...propsFor(screenTimeWidget, "s")} config={{ goal: 240 }} />));
    expect(container.querySelectorAll(".nova-w-screen-donut-arc").length).toBeGreaterThanOrEqual(4);
    expect(screen.getAllByText("Spiele").length).toBeGreaterThan(0);
    expect(container.querySelectorAll(".nova-w-screen-day")).toHaveLength(7);
    expect(container.querySelector(".nova-w-screen-stack i")).not.toBeNull();
    expect(container.querySelector(".nova-w-screen-goalline")).not.toBeNull();
    expect(screen.getByRole("group", { name: "Tagesziel" })).toHaveTextContent("4 Std.");
    for (const size of screenTimeWidget.sizes) {
      const tile = render(wrap(<screenTimeWidget.Tile {...propsFor(screenTimeWidget, size)} config={{ goal: 240 }} />));
      expect(tile.container.querySelector(".nova-w-ring")).not.toBeNull();
      tile.unmount();
    }
  });
});

describe("Funke", () => {
  const noon = new Date(2026, 11, 14, 12, 0);
  const quiet = { music: false, hot: false, curious: null, cheer: false };

  it("feels what the PC does, a pet first, and gets sleepy late", () => {
    expect(sparkMood(80, noon)).toBe("happy");
    expect(sparkMood(80, noon, { ...quiet, music: true })).toBe("dancing");
    expect(sparkMood(80, noon, { ...quiet, music: true, hot: true })).toBe("hot");
    expect(sparkMood(80, noon, { ...quiet, hot: true, curious: "Paint" })).toBe("curious");
    expect(sparkMood(80, noon, { ...quiet, curious: "Paint", cheer: true })).toBe("cheer");
    expect(sparkMood(50, new Date(2026, 11, 14, 22, 45))).toBe("sleepy");
    expect(sparkMood(50, new Date(2026, 11, 14, 22, 45), { ...quiet, music: true })).toBe("dancing");
    expect(sparkMood(50, new Date(2026, 11, 14, 23, 30), { ...quiet, music: true })).toBe("sleeping");
    expect(sparkMood(80, new Date(2026, 11, 14, 23, 30), { ...quiet, awake: true })).toBe("happy");
    expect(sparkMood(80, new Date(2026, 11, 14, 2, 0), { ...quiet, cheer: true })).toBe("cheer");
    expect(nextHot(false, 86)).toBe(true);
    expect(nextHot(false, 80)).toBe(false);
    expect(nextHot(true, 80)).toBe(true);
    expect(nextHot(true, 70)).toBe(false);
    expect(nextHot(true, null)).toBe(false);
  });

  it("looks curious when an app opens in the dock, and cheers when petted", () => {
    vi.useFakeTimers({ now: noon });
    const apps = (more: boolean): DockApp[] => [{ id: "a", name: "Edge", icon: null, running: true }, ...(more ? [{ id: "b", name: "Paint", icon: null, running: true }] : [])];
    const SparkCard = sparkWidget.Card!;
    const tile = (more: boolean) => (
      <DockDataContext.Provider value={{ system: null, apps: apps(more) }}>
        <sparkWidget.Tile {...propsFor(sparkWidget, "m", { preview: false, id: "spark-dock" })} />
        <SparkCard {...propsFor(sparkWidget, "m", { preview: false, id: "spark-dock" })} />
      </DockDataContext.Provider>
    );
    const view = render(wrap(tile(false)));
    const mood = () => view.container.querySelector(".nova-w-spark-figure")?.getAttribute("data-mood");
    expect(mood()).not.toBe("curious");
    view.rerender(wrap(tile(true)));
    expect(mood()).toBe("curious");
    expect(screen.getByText("Schaut neugierig zu Paint")).toBeInTheDocument();
    act(() => void vi.advanceTimersByTime(6_500));
    expect(mood()).not.toBe("curious");
    fireEvent.click(screen.getByRole("button", { name: /Streicheln/ }));
    expect(view.container.querySelectorAll('.nova-w-spark-figure[data-mood="cheer"]')).toHaveLength(2);
    act(() => void vi.advanceTimersByTime(2_500));
    expect(view.container.querySelectorAll('.nova-w-spark-figure[data-mood="cheer"]')).toHaveLength(0);
    view.unmount();
  });

  it("draws its tile and card as a picture", () => {
    for (const size of sparkWidget.sizes) {
      const t = render(wrap(<sparkWidget.Tile {...propsFor(sparkWidget, size)} />));
      expect(t.container.querySelector(".nova-w-spark-figure")).not.toBeNull();
      t.unmount();
    }
    const Card = sparkWidget.Card!;
    render(wrap(<Card {...propsFor(sparkWidget, "s")} />));
    expect(screen.getByRole("button", { name: /Streicheln/ })).toBeInTheDocument();
  });
});

describe("Tagesaufgabe and the weeks' bests", () => {
  it("chooses the day's challenge by the day alone, among the games there are", () => {
    expect(daySeed("2026-12-14")).toBe(daySeed("2026-12-14"));
    expect(daySeed("2026-12-14")).not.toBe(daySeed("2026-12-15"));
    expect(dailyTask("2026-12-14", [])).toBeNull();
    expect(dailyTask("2026-12-14", ["snake"])?.kind).toBe("snake");
    const kinds = new Set<string>();
    for (let day = 1; day <= 28; day++) {
      const task = dailyTask(`2026-02-${String(day).padStart(2, "0")}`, DAILY_KINDS)!;
      expect(task).toEqual(dailyTask(`2026-02-${String(day).padStart(2, "0")}`, DAILY_KINDS));
      kinds.add(task.kind);
      expect(dailyText(task).length).toBeGreaterThan(5);
    }
    expect(kinds.size).toBeGreaterThanOrEqual(4);
    expect(dailyText({ kind: "pairs", goal: 18 })).toBe("Memory unter 18 Zügen");
    expect(dailyText({ kind: "snake", goal: 15 })).toBe("Schlange: 15 Punkte");
    expect(dailyText({ kind: "mathquiz", goal: 20 })).toBe("Kopfrechnen: 20 richtig");
  });

  it("knows when a result does it", () => {
    expect(dailyMet({ kind: "snake", goal: 15 }, { kind: "snake", score: 15 })).toBe(true);
    expect(dailyMet({ kind: "snake", goal: 15 }, { kind: "snake", score: 14 })).toBe(false);
    expect(dailyMet({ kind: "snake", goal: 15 }, { kind: "mathquiz", correct: 30 })).toBe(false);
    expect(dailyMet({ kind: "pairs", goal: 18 }, { kind: "pairs", moves: 17 })).toBe(true);
    expect(dailyMet({ kind: "pairs", goal: 18 }, { kind: "pairs", moves: 18 })).toBe(false);
    expect(dailyMet({ kind: "mathquiz", goal: 20 }, { kind: "mathquiz", correct: 20 })).toBe(true);
    expect(dailyMet({ kind: "capitals", goal: 8 }, { kind: "capitals", score: 8 })).toBe(true);
    expect(dailyMet({ kind: "tictactoe", goal: 1 }, { kind: "tictactoe", outcome: "won", level: "easy" })).toBe(true);
    expect(dailyMet({ kind: "tictactoe", goal: 2 }, { kind: "tictactoe", outcome: "draw", level: "easy" })).toBe(false);
    expect(dailyMet({ kind: "tictactoe", goal: 2 }, { kind: "tictactoe", outcome: "draw", level: "hard" })).toBe(true);
  });

  it("fixes a challenge for the day, keeps a streak from day to day and loses it after a gap", () => {
    const start: DailyRecord = { day: "", task: null, done: false, streak: 0, best: 0, last: null, seen: {} };
    const monday = rollDaily(start, "2026-12-14", "pairs");
    expect(monday).toMatchObject({ day: "2026-12-14", task: { kind: "pairs" }, done: false, seen: { pairs: "2026-12-14" } });
    expect(rollDaily(monday, "2026-12-14", "pairs")).toBe(monday);
    const both = rollDaily(monday, "2026-12-14", "snake");
    expect(both.task).toEqual(monday.task);
    expect(both.seen).toEqual({ pairs: "2026-12-14", snake: "2026-12-14" });
    const done = finishDaily(both, "2026-12-14");
    expect(done).toMatchObject({ done: true, streak: 1, best: 1, last: "2026-12-14" });
    expect(finishDaily(done, "2026-12-14")).toBe(done);
    const tuesday = finishDaily(rollDaily(done, "2026-12-15", "snake"), "2026-12-15");
    expect(tuesday).toMatchObject({ done: true, streak: 2, best: 2 });
    expect(dailyStreak(tuesday, "2026-12-16")).toBe(2);
    expect(dailyStreak(tuesday, "2026-12-17")).toBe(0);
    const later = finishDaily(rollDaily(tuesday, "2026-12-18", "snake"), "2026-12-18");
    expect(later).toMatchObject({ streak: 1, best: 2 });
    // A game not opened for two weeks is not asked of anymore.
    expect(rollDaily(later, "2027-01-20", "snake").task?.kind).toBe("snake");
    expect(shiftDay("2027-01-01", -1)).toBe("2026-12-31");
  });

  it("keeps each week's best (ISO weeks), the last eight, and nothing broken", () => {
    expect(weekKey(new Date(2026, 11, 14))).toBe("2026-W51");
    expect(weekKey(new Date(2027, 0, 1))).toBe("2026-W53");
    expect(weekKey(new Date(2027, 0, 4))).toBe("2027-W01");
    const at = new Date(2026, 11, 14);
    let weeks = bestOfWeek(undefined, at, 12);
    weeks = bestOfWeek(weeks, at, 9);
    expect(weeks).toEqual({ "2026-W51": 12 });
    expect(bestOfWeek(weeks, at, 15)).toEqual({ "2026-W51": 15 });
    expect(bestOfWeek({ "2026-W51": 20 }, at, 17, true)).toEqual({ "2026-W51": 17 });
    expect(bestOfWeek({ "2026-W51": 16 }, at, 17, true)).toEqual({ "2026-W51": 16 });
    expect(bestOfWeek(undefined, at, 0)).toEqual({});
    expect(addToWeek(addToWeek(undefined, at), at)).toEqual({ "2026-W51": 2 });
    expect(cleanWeeks({ "2026-W51": 3, junk: 4, "2026-W50": "x", "2026-W49": -1 })).toEqual([["2026-W51", 3]]);
    const many = Object.fromEntries(Array.from({ length: 12 }, (_, i) => [`2026-W${String(i + 10)}`, i]));
    expect(cleanWeeks(many).map(([k]) => k)).toEqual(["2026-W14", "2026-W15", "2026-W16", "2026-W17", "2026-W18", "2026-W19", "2026-W20", "2026-W21"]);
  });

  it("shows the day's challenge under every game, as a picture", () => {
    for (const definition of [snakeWidget, pairsWidget, tictactoeWidget, mathquizWidget, capitalsWidget]) {
      const Card = definition.Card!;
      const card = render(wrap(<Card {...propsFor(definition, "s")} />));
      expect(card.container.querySelector(".nova-w-games-daily")).not.toBeNull();
      expect(card.container.querySelector(".nova-w-games-daily em")?.textContent).toContain("3");
      card.unmount();
    }
  });
});

describe("Alltag's alerts", () => {
  it("says the end of work once, only when it was seen and not long after", () => {
    const at = new Date(2026, 11, 14, 17, 1);
    const state = workdayState(at, WORK);
    expect(state.phase).toBe("after");
    expect(workdayEndDue("work", state, at.getTime(), undefined, "2026-12-14")).toBe(true);
    expect(workdayEndDue("lunch", state, at.getTime(), undefined, "2026-12-14")).toBe(true);
    expect(workdayEndDue(null, state, at.getTime(), undefined, "2026-12-14")).toBe(false);
    expect(workdayEndDue("after", state, at.getTime(), undefined, "2026-12-14")).toBe(false);
    expect(workdayEndDue("work", state, at.getTime(), "2026-12-14", "2026-12-14")).toBe(false);
    expect(workdayEndDue("work", state, state.end + 31 * 60_000, undefined, "2026-12-14")).toBe(false);
    expect(workdayEndText(at, state)).toMatch(/^Feierabend!/);
    const friday = new Date(2026, 11, 18, 17, 1);
    expect(workdayEndText(friday, workdayState(friday, WORK))).toContain("Wochenende");
  });

  it("says a birthday once from the morning, and a thirsty plant asks once a day", () => {
    const people: Person[] = [
      { id: "1", name: "Lena", day: 14, month: 12, year: 1994 },
      { id: "2", name: "Tom", day: 2, month: 3, year: null },
    ];
    expect(birthdayAlert(people, new Date(2026, 11, 14, 6, 30), undefined)).toBeNull();
    expect(birthdayAlert(people, new Date(2026, 11, 14, 9, 0), undefined)).toBe("Heute hat Lena Geburtstag und wird 32! 🎂 Gratulier schön.");
    expect(birthdayAlert(people, new Date(2026, 11, 14, 9, 0), "2026-12-14")).toBeNull();
    expect(birthdayAlert(people, new Date(2026, 11, 15, 9, 0), "2026-12-14")).toBeNull();
    expect(birthdayAlert([...people, { id: "3", name: "Max", day: 14, month: 12, year: null }], new Date(2026, 11, 14, 9, 0), undefined)).toBe("Heute haben Lena & Max Geburtstag! 🎂");
    const today = new Date(2026, 11, 14, 10);
    const dry = plantState({ born: "2026-12-01", days: ["2026-12-01", "2026-12-12"] }, today);
    expect(dry.thirst).toBe("thirsty");
    expect(plantAsks(dry, today, undefined)).toBe(true);
    expect(plantAsks(dry, today, "2026-12-14")).toBe(false);
    expect(plantAsks(dry, new Date(2026, 11, 14, 7), undefined)).toBe(false);
    expect(plantAsks(plantState({ born: "", days: [] }, today), today, undefined)).toBe(false);
    expect(plantAsks(plantState({ born: "2026-12-01", days: ["2026-12-14"] }, today), today, undefined)).toBe(false);
  });

  it("raises the Feierabend alert in the dock the minute work ends", () => {
    vi.useFakeTimers({ now: new Date(2026, 11, 14, 16, 59, 30) });
    const props = { ...propsFor(workdayWidget, "m", { preview: false, id: "workday-dock" }), config: WORK };
    render(wrap(
      <>
        <workdayWidget.Tile {...props} />
        <Badge id="workday-dock" />
      </>,
    ));
    expect(screen.getByTestId("badge-workday-dock").textContent).toBe("");
    act(() => void vi.advanceTimersByTime(60_000));
    expect(screen.getByTestId("badge-workday-dock").textContent).toBe("🎉");
    clearWidgetAlert("workday-dock");
    act(() => void vi.advanceTimersByTime(60_000));
    expect(screen.getByTestId("badge-workday-dock").textContent).toBe("");
  });

  it("puts a cake on the birthdays' tile once someone has their day", () => {
    vi.useFakeTimers({ now: new Date(2026, 11, 14, 9, 0) });
    const Card = birthdaysWidget.Card!;
    const props = propsFor(birthdaysWidget, "m", { preview: false, id: "birthdays-dock" });
    render(wrap(
      <>
        <Card {...props} />
        <birthdaysWidget.Tile {...props} />
        <Badge id="birthdays-dock" />
      </>,
    ));
    fireEvent.change(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Lena" } });
    fireEvent.change(screen.getByRole("textbox", { name: "Geburtstag" }), { target: { value: "14.12.1994" } });
    fireEvent.click(screen.getByRole("button", { name: "Hinzufügen" }));
    expect(screen.getByTestId("badge-birthdays-dock").textContent).toBe("🎂");
    clearWidgetAlert("birthdays-dock");
    act(() => void vi.advanceTimersByTime(60_000));
    expect(screen.getByTestId("badge-birthdays-dock").textContent).toBe("");
  });

  it("draw their tiles and cards as pictures", () => {
    for (const definition of [workdayWidget, birthdaysWidget, plantWidget]) {
      for (const size of definition.sizes) {
        const tile = render(wrap(<definition.Tile {...propsFor(definition, size)} />));
        expect(tile.container.querySelector(".nova-dock-tile")).not.toBeNull();
        tile.unmount();
      }
      const Card = definition.Card!;
      const card = render(wrap(<Card {...propsFor(definition, "s")} />));
      expect(card.container.querySelector(".nova-w-card .nova-w-head")).not.toBeNull();
      card.unmount();
    }
  });
});
