import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { DockWidget, DockWidgetSize } from "../../types";
import { forgetWidgetData, todayKey } from "../runtime";
import {
  BREAK_AFTER,
  breakDue,
  danceOf,
  easterSunday,
  feedSpark,
  greetSpark,
  joyNow,
  NAP_AGAIN,
  napSpark,
  needsNow,
  nextStretch,
  nextUnlock,
  PET_AGAIN,
  petSpark,
  playedSpark,
  SONGS_A_DAY,
  SPARK_COLORS,
  SPARK_SNACKS,
  type SparkData,
  sparkConfig,
  sparkLevel,
  sparkLine,
  sparkLook,
  sparkMoment,
  sparkMood,
  sparkSeason,
  sparkSound,
  sparkTones,
  sparkTopic,
  sparkWidget,
  songSpark,
  unlocksAt,
  wakeSpark,
} from "./fun";

const native = vi.hoisted(() => ({
  calls: [] as { command: string; args: Record<string, unknown> | undefined }[],
  handle: (_command: string, _args: Record<string, unknown> | undefined): unknown => null,
}));
vi.mock("@/lib/native", () => ({
  isDesktop: () => true,
  callNative: async (command: string, args?: Record<string, unknown>) => {
    native.calls.push({ command, args });
    return native.handle(command, args);
  },
}));
const called = (command: string) => native.calls.filter((c) => c.command === command);
/** What was written to the widget's kept data (reads send `value: null`). */
const written = () => called("dock_widget_data").filter((c) => c.args?.value != null);

const MINUTE = 60_000;
const HOUR = 3_600_000;
const DAY = 86_400_000;
const at = (month: number, date: number, hour: number, minute = 0) => new Date(2026, month, date, hour, minute).getTime();
const quiet = { music: false, hot: false, curious: null, cheer: false };
const keks = SPARK_SNACKS.find((s) => s.id === "keks")!;

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const propsFor = (size: DockWidgetSize, change: { preview?: boolean; id?: string; config?: Record<string, unknown> } = {}) => {
  const widget: DockWidget = { id: change.id ?? "spark-test", kind: "spark", size, zone: "tail", index: 0, config: {} };
  return { widget, config: { ...sparkWidget.defaults, ...change.config }, setConfig: vi.fn(), size, vertical: false, preview: change.preview ?? true, keyboard: vi.fn(), closeCard: vi.fn() };
};

beforeEach(() => {
  native.calls = [];
  native.handle = () => null;
});
afterEach(() => {
  vi.useRealTimers();
  forgetWidgetData();
});

describe("Funke: its needs over the day", () => {
  const base: SparkData = { joy: 75, at: 0, pets: 0, fed: 0, food: 80, energy: 90, xp: 0 };

  it("gets hungrier, tired and a little bored while awake – slowly", () => {
    const from = at(11, 14, 9);
    const needs = needsNow({ ...base, at: from }, from + 2 * HOUR);
    expect(needs.food).toBe(72);
    expect(needs.energy).toBe(80);
    expect(needs.joy).toBe(55);
    expect(needs.napping).toBe(false);
  });

  it("sleeps at night: energy comes back, hunger barely grows, joy stays", () => {
    const from = at(11, 14, 0);
    const needs = needsNow({ ...base, energy: 50, at: from }, from + 6 * HOUR);
    expect(needs.food).toBe(71);
    expect(needs.energy).toBe(100);
    expect(needs.joy).toBe(75);
  });

  it("recovers fast in a nap, and then goes on as usual", () => {
    const from = at(11, 14, 12);
    const data = { ...base, energy: 50, at: from, nap: from + 30 * MINUTE };
    expect(needsNow(data, from + 10 * MINUTE).napping).toBe(true);
    const later = needsNow(data, from + HOUR);
    expect(later.napping).toBe(false);
    expect(later.energy).toBeCloseTo(67.5);
    expect(later.food).toBeCloseTo(77.25);
    expect(later.joy).toBe(70);
  });

  it("never drops below zero (it never dies, it is only sad and hungry)", () => {
    const from = at(10, 1, 12);
    const needs = needsNow({ ...base, at: from }, from + 30 * DAY);
    expect(needs).toMatchObject({ food: 0, joy: 0, napping: false });
    // Its nights keep giving it energy back, however long it was left alone.
    expect(needs.energy).toBeGreaterThan(0);
    expect(sparkMood(needs.joy, new Date(from + 30 * DAY), quiet, needs)).toBe("hungry");
  });

  it("reads what an older Funke kept (joy only)", () => {
    const from = Date.UTC(2026, 0, 1, 12);
    const old = { joy: 70, at: from, pets: 3, fed: 0 };
    expect(needsNow(old, from)).toEqual({ food: 80, energy: 80, joy: 70, napping: false });
    expect(joyNow({ ...old, at: 0 }, from)).toBe(70);
  });
});

describe("Funke: growing up", () => {
  it("levels up with care, each level a little further", () => {
    expect(sparkLevel(0)).toEqual({ level: 1, into: 0, need: 20 });
    expect(sparkLevel(20)).toEqual({ level: 2, into: 0, need: 35 });
    expect(sparkLevel(54).level).toBe(2);
    expect(sparkLevel(55).level).toBe(3);
    expect(sparkLevel(128)).toEqual({ level: 4, into: 23, need: 65 });
    expect(sparkLevel(-5).level).toBe(1);
  });

  it("opens looks with its levels and only wears what is open", () => {
    expect(unlocksAt(2)).toEqual(["Schal"]);
    expect(unlocksAt(10)).toEqual(["Krönchen"]);
    expect(nextUnlock(1)?.name).toBe("Schal");
    expect(nextUnlock(10)).toBeNull();
    const chosen = sparkConfig({ color: "gold", wear: "crown" });
    expect(sparkLook(chosen, 3)).toEqual({ color: SPARK_COLORS[0]!.color, wear: "none" });
    expect(sparkLook(chosen, 10)).toEqual({ color: "#ffcf4d", wear: "crown" });
  });

  it("cleans its settings", () => {
    expect(sparkConfig({ name: "  Ein ganz besonders langer Name ", color: "lila", wear: "crown", notify: "ja", sound: "ja", seasonal: 0 })).toEqual({
      name: "Ein ganz besonde",
      color: "glut",
      wear: "crown",
      notify: false,
      sound: false,
      seasonal: true,
    });
    expect(sparkConfig({ name: "   " }).name).toBe("Funke");
    expect(sparkConfig({ notify: true }).notify).toBe(true);
    // Quiet and seasonal until switched otherwise.
    expect(sparkConfig({})).toMatchObject({ sound: false, seasonal: true });
    expect(sparkConfig({ sound: true, seasonal: false })).toMatchObject({ sound: true, seasonal: false });
  });
});

describe("Funke: caring for it", () => {
  const now = at(11, 14, 12);
  const data: SparkData = { joy: 50, at: now, pets: 0, fed: 0, food: 50, energy: 50, xp: 0 };

  it("loves a pet – a lot after a while, a little when petted on and on", () => {
    const once = petSpark(data, now);
    expect(once).toMatchObject({ joy: 58, xp: 1, pets: 1, petAt: now, born: now });
    const again = petSpark(once, now + 10_000);
    expect(again).toMatchObject({ joy: 61, xp: 1, pets: 2, petAt: now });
    expect(petSpark(again, now + PET_AGAIN + 1).xp).toBe(2);
  });

  it("eats: a snack fills it up, more XP when it was hungry", () => {
    const fed = feedSpark(data, now, keks);
    expect(fed).toMatchObject({ food: 80, joy: 53, xp: 3, snacks: 1, fed: now });
    const full = feedSpark({ ...data, food: 90 }, now, keks);
    expect(full.food).toBe(100);
    expect(full.xp).toBe(1);
  });

  it("plays: joy and XP by sparks caught (capped), its record kept", () => {
    const played = playedSpark({ ...data, best: 4 }, now, 6);
    expect(played).toMatchObject({ joy: 70, energy: 44, food: 47, xp: 5, best: 6, games: 1 });
    const lucky = playedSpark(data, now, 50);
    expect(lucky).toMatchObject({ joy: 80, xp: 10, best: 50 });
    expect(playedSpark({ ...data, best: 9 }, now, 2).best).toBe(9);
  });

  it("naps as long as it needs (20 to 90 minutes) and can be woken", () => {
    const tired = napSpark({ ...data, energy: 20 }, now);
    expect(tired.nap).toBe(now + 90 * MINUTE);
    expect(tired.xp).toBe(2);
    expect(napSpark({ ...data, energy: 92 }, now).nap).toBe(now + 20 * MINUTE);
    expect(needsNow(tired, now + 90 * MINUTE).energy).toBeCloseTo(80);
    const woken = wakeSpark(tired, now + 10 * MINUTE);
    expect(woken.nap).toBe(0);
    expect(needsNow(woken, now + 10 * MINUTE).napping).toBe(false);
  });

  it("earns nothing from being put to sleep and woken again and again", () => {
    let funke = napSpark({ ...data, energy: 30 }, now);
    expect(funke.xp).toBe(2);
    for (let i = 1; i <= 5; i++) funke = napSpark(wakeSpark(funke, now + i * MINUTE), now + i * MINUTE);
    expect(funke.xp).toBe(2);
    // Tired again hours later, a nap counts again.
    const later = now + NAP_AGAIN + HOUR;
    expect(napSpark({ ...funke, nap: 0, energy: 30, at: later }, later).xp).toBe(4);
  });

  it("greets once a day and enjoys a few songs a day", () => {
    expect(greetSpark(data, now, "2026-12-14")).toMatchObject({ joy: 60, xp: 3, greeted: "2026-12-14" });
    let danced: SparkData = data;
    for (let i = 0; i < SONGS_A_DAY; i++) danced = songSpark(danced, now, "2026-12-14")!;
    expect(danced.songs).toEqual({ day: "2026-12-14", count: SONGS_A_DAY });
    expect(songSpark(danced, now, "2026-12-14")).toBeNull();
    expect(songSpark(danced, now, "2026-12-15")?.songs).toEqual({ day: "2026-12-15", count: 1 });
  });
});

describe("Funke: breaks", () => {
  const now = at(11, 14, 15);

  it("suggests a break after two hours without one – once for each stretch", () => {
    expect(breakDue(null, undefined, now)).toBe(false);
    expect(breakDue(now - BREAK_AFTER + MINUTE, undefined, now)).toBe(false);
    expect(breakDue(now - BREAK_AFTER, undefined, now)).toBe(true);
    expect(breakDue(now - BREAK_AFTER, now - MINUTE, now)).toBe(false);
    expect(breakDue(now - BREAK_AFTER, now - 3 * HOUR, now)).toBe(true);
  });

  it("knows since when you are at the PC; away ends it", () => {
    const first = nextStretch({ present: null, since: null }, true, 100);
    expect(first).toEqual({ present: true, since: 100 });
    expect(nextStretch(first, true, 500)).toBe(first);
    const away = nextStretch(first, false, 600);
    expect(away).toEqual({ present: false, since: null });
    expect(nextStretch(away, true, 900)).toEqual({ present: true, since: 900 });
  });
});

describe("Funke: moods", () => {
  const noon = new Date(2026, 11, 14, 12);

  it("feels its needs, a greeting, a stretch and a game", () => {
    expect(sparkMood(80, noon, quiet, { food: 10, energy: 80, napping: false })).toBe("hungry");
    expect(sparkMood(80, noon, quiet, { food: 60, energy: 10, napping: false })).toBe("tired");
    expect(sparkMood(80, noon, quiet, { food: 60, energy: 60, napping: true })).toBe("sleeping");
    expect(sparkMood(80, noon, { ...quiet, awake: true }, { food: 60, energy: 60, napping: true })).toBe("happy");
    expect(sparkMood(80, noon, { ...quiet, greet: true, curious: "Paint" })).toBe("greet");
    expect(sparkMood(80, noon, { ...quiet, rest: true, music: true })).toBe("break");
    expect(sparkMood(80, noon, { ...quiet, game: "Minecraft", music: true })).toBe("gaming");
    expect(sparkMood(80, noon, { ...quiet, hot: true, game: "Minecraft" })).toBe("hot");
    expect(sparkMood(80, new Date(2026, 11, 14, 2), { ...quiet, munch: true })).toBe("munch");
    expect(sparkMood(80, noon, { ...quiet, music: true }, { food: 5, energy: 5, napping: false })).toBe("dancing");
  });

  it("talks about the day now and then", () => {
    expect(sparkMoment(new Date(2026, 11, 14, 12))).toBe("advent");
    expect(sparkMoment(new Date(2026, 11, 24, 12))).toBe("xmas");
    expect(sparkMoment(new Date(2026, 11, 31, 20))).toBe("newyear");
    expect(sparkMoment(new Date(2026, 2, 2, 17, 30))).toBe("feierabend");
    expect(sparkMoment(new Date(2026, 2, 7, 12))).toBe("weekend");
    expect(sparkMoment(new Date(2026, 2, 3, 8))).toBe("morning");
    expect(sparkMoment(new Date(2026, 2, 3, 20))).toBe("evening");
    expect(sparkMoment(new Date(2026, 2, 3, 13))).toBeNull();
    expect(sparkTopic("greet", new Date(2026, 2, 3, 9))).toBe("greet-morning");
    expect(sparkTopic("greet", new Date(2026, 2, 3, 14))).toBe("greet-day");
    expect(sparkTopic("greet", new Date(2026, 2, 3, 19))).toBe("greet-evening");
    expect(sparkTopic("hungry", noon, 0)).toBe("hungry");
    expect(sparkTopic("happy", noon, 0.1)).toBe("advent");
    expect(sparkTopic("happy", noon, 0.9)).toBe("happy");
  });

  it("never says the same line twice in a row, and only names it knows", () => {
    let last: string | null = null;
    for (let i = 0; i < 60; i++) {
      const line = sparkLine("happy", {}, last, (i * 0.37) % 1);
      expect(line).not.toBe(last);
      last = line;
    }
    for (let i = 0; i < 20; i++) expect(sparkLine("hello", {}, null, i / 20)).not.toMatch(/\{user\}|Hallo, !/);
    const named = Array.from({ length: 20 }, (_, i) => sparkLine("hello", { user: "Sam" }, null, i / 20));
    expect(named).toContain("Hallo, Sam!");
    expect(sparkLine("curious", { app: "Paint" }, null, 0)).toContain("Paint");
  });

  it("keeps lines short for a small tile when it can", () => {
    for (let i = 0; i < 20; i++) expect(sparkLine("hello", {}, null, i / 20, 6).length).toBeLessThanOrEqual(6);
    expect(sparkLine("hello", {}, null, 0.5, 1).length).toBeGreaterThan(0);
  });

  it("dances its own way to each song", () => {
    expect(danceOf(null)).toEqual({ beat: 0.5, style: 0 });
    const songs = ["Anna – Lied", "Ben – Sommer", "Cleo – Nacht", "Dio – Regen", "Eli – Wind"];
    for (const song of songs) {
      const dance = danceOf(song);
      expect(dance).toEqual(danceOf(song));
      expect(dance.beat).toBeGreaterThanOrEqual(60 / 142);
      expect(dance.beat).toBeLessThanOrEqual(60 / 96);
      expect([0, 1, 2]).toContain(dance.style);
    }
  });
});

describe("Funke: tile and card as a picture", () => {
  it("draws each tile size: just Funke, with a bubble, with tiny meters", () => {
    const s = render(wrap(<sparkWidget.Tile {...propsFor("s")} />));
    expect(s.container.querySelector(".nova-w-spark-figure")).not.toBeNull();
    expect(s.container.querySelector(".nova-w-spark-say")).toBeNull();
    s.unmount();
    const m = render(wrap(<sparkWidget.Tile {...propsFor("m")} />));
    expect(m.container.querySelector(".nova-w-spark-say")?.textContent).toBe("Hallo! Ich bin Funke.");
    expect(m.container.querySelector(".nova-w-spark-minis")).toBeNull();
    m.unmount();
    const l = render(wrap(<sparkWidget.Tile {...propsFor("l", { config: { name: "Glimmi" } })} />));
    expect(l.container.querySelector(".nova-w-spark-say")?.textContent).toBe("Hallo! Ich bin Glimmi.");
    expect(l.container.querySelectorAll(".nova-w-spark-mini")).toHaveLength(3);
    l.unmount();
  });

  it("lets the card play along in a picture without keeping or sending anything", () => {
    // At noon: at night the picture is asleep, and there is nothing to feed.
    vi.useFakeTimers({ now: new Date(2026, 11, 14, 12) });
    const props = propsFor("m");
    const Card = sparkWidget.Card!;
    const view = render(wrap(<Card {...props} />));
    const mood = () => view.container.querySelector(".nova-w-spark-figure")?.getAttribute("data-mood");
    for (const name of [/Füttern/, /Spielen/, /Streicheln/, /Schlafen|Hellwach/]) expect(screen.getByRole("button", { name })).toBeInTheDocument();
    for (const name of ["Satt", "Energie", "Freude"]) expect(screen.getByRole("meter", { name })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Füttern/ }));
    fireEvent.click(screen.getByRole("button", { name: /Sternkeks/ }));
    expect(mood()).toBe("munch");

    fireEvent.click(screen.getByRole("button", { name: /Spielen/ }));
    expect(screen.getAllByRole("button", { name: "Funken fangen" }).length).toBeGreaterThan(0);
    fireEvent.pointerDown(screen.getAllByRole("button", { name: "Funken fangen" })[0]!);
    expect(view.container.querySelector(".nova-w-spark-game-score")?.textContent).toContain("1");

    fireEvent.click(screen.getByRole("button", { name: /Aussehen/ }));
    const name = screen.getByRole("textbox");
    fireEvent.pointerDown(name);
    fireEvent.focus(name);
    fireEvent.change(name, { target: { value: "Glimmi" } });
    fireEvent.blur(name);
    expect(view.container.querySelector(".nova-w-head > span")?.textContent).toBe("Glimmi");
    fireEvent.click(screen.getByRole("button", { name: /darf sich melden/ }));
    fireEvent.click(screen.getByRole("button", { name: "Töne" }));
    fireEvent.click(screen.getByRole("button", { name: "Saisonal" }));
    expect(screen.getByRole("button", { name: "Töne" })).toHaveAttribute("aria-pressed", "true");
    view.unmount();

    expect(props.keyboard).not.toHaveBeenCalled();
    expect(props.setConfig).not.toHaveBeenCalled();
    expect(written()).toHaveLength(0);
    expect(called("dock_alert")).toHaveLength(0);
  });

  it("hops at a spark caught only while the game runs, then cheers as usual", async () => {
    vi.useFakeTimers({ now: new Date(2026, 11, 14, 12) });
    const Card = sparkWidget.Card!;
    const view = render(wrap(<Card {...propsFor("m")} />));
    const figure = () => view.container.querySelector(".nova-w-spark-figure")!;
    fireEvent.click(screen.getByRole("button", { name: /Spielen/ }));
    fireEvent.pointerDown(screen.getAllByRole("button", { name: "Funken fangen" })[0]!);
    expect(figure()).toHaveAttribute("data-bump", "1");
    await act(async () => void (await vi.advanceTimersByTimeAsync(15_100)));
    expect(view.container.querySelector(".nova-w-spark-game")).toBeNull();
    expect(figure()).toHaveAttribute("data-mood", "cheer");
    expect(figure()).not.toHaveAttribute("data-bump");
    view.unmount();
  });
});

describe("Funke: in the dock", () => {
  const noon = new Date(2026, 11, 14, 12);
  const kept: SparkData = { joy: 70, at: noon.getTime() - 10 * MINUTE, pets: 5, fed: 0, food: 70, energy: 80, xp: 10, greeted: "2026-12-13" };
  const answer = (command: string, args: Record<string, unknown> | undefined): unknown => {
    if (command === "dock_widget_data") return args?.value == null ? JSON.stringify(kept) : null;
    if (command === "dock_present") return true;
    if (command === "settings_get") return JSON.stringify({ state: { displayName: "Sam Muster" } });
    return null;
  };
  const step = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
  const lastKept = () => JSON.parse(String(written().at(-1)?.args?.value)) as SparkData;

  it("greets you once on a new day, and after two hours suggests a break – with a notification if allowed", async () => {
    vi.useFakeTimers({ now: noon });
    native.handle = answer;
    const view = render(wrap(<sparkWidget.Tile {...propsFor("m", { preview: false, id: "spark-dock-a", config: { notify: true } })} />));
    await step(2_000);
    expect(lastKept().greeted).toBe(todayKey());
    expect(view.container.querySelector(".nova-w-spark-figure")?.getAttribute("data-mood")).toBe("greet");
    const greetings = written().length;
    await step(10 * MINUTE);
    expect(written()).toHaveLength(greetings);
    expect(called("dock_alert")).toHaveLength(0);

    vi.setSystemTime(noon.getTime() + BREAK_AFTER + MINUTE);
    await step(MINUTE);
    expect(view.container.querySelector(".nova-w-spark-figure")?.getAttribute("data-mood")).toBe("break");
    expect(lastKept().breakAt).toBeGreaterThan(noon.getTime());
    expect(called("dock_alert")).toHaveLength(1);
    expect(String(called("dock_alert")[0]!.args?.text)).toContain("Pause");
    await step(5 * MINUTE);
    expect(called("dock_alert")).toHaveLength(1);
    view.unmount();
  });

  it("sweats with a busy CPU, looking at it every ten seconds only", async () => {
    vi.useFakeTimers({ now: noon });
    native.handle = (command, args) => (command === "system_snapshot" ? { cpuUsage: 96 } : answer(command, args));
    const view = render(wrap(<sparkWidget.Tile {...propsFor("s", { preview: false, id: "spark-dock-hot" })} />));
    // First it greets you (a new day), then it feels the heat.
    await step(2_000);
    await step(10_000);
    expect(view.container.querySelector(".nova-w-spark-figure")?.getAttribute("data-mood")).toBe("hot");
    const before = called("system_snapshot").length;
    await step(60_000);
    expect(called("system_snapshot").length - before).toBeLessThanOrEqual(6);
    view.unmount();
  });

  it("sleeps through the night: a pet in its card doesn't use up the morning's greeting", async () => {
    const night = new Date(2026, 11, 14, 1);
    vi.useFakeTimers({ now: night });
    const asleep: SparkData = { ...kept, at: night.getTime() - 10 * MINUTE };
    native.handle = (command, args) => (command === "dock_widget_data" ? (args?.value == null ? JSON.stringify(asleep) : null) : answer(command, args));
    const Card = sparkWidget.Card!;
    const view = render(
      wrap(
        <>
          <sparkWidget.Tile {...propsFor("m", { preview: false, id: "spark-dock-night" })} />
          <Card {...propsFor("m", { preview: false, id: "spark-dock-night" })} />
        </>,
      ),
    );
    await step(2_000);
    fireEvent.click(screen.getByRole("button", { name: /Streicheln/ }));
    expect(view.container.querySelector(".nova-dock-tile .nova-w-spark-figure, .nova-w-spark-tile .nova-w-spark-figure")?.getAttribute("data-mood")).toBe("cheer");
    await step(3_000);
    expect(lastKept().pets).toBe(kept.pets + 1);
    expect(lastKept().greeted).toBe("2026-12-13");
    view.unmount();
  });

  it("says what a new level opened, also when a nap brought it", async () => {
    vi.useFakeTimers({ now: noon });
    const tired: SparkData = { ...kept, energy: 30, xp: 19 };
    native.handle = (command, args) => (command === "dock_widget_data" ? (args?.value == null ? JSON.stringify(tired) : null) : answer(command, args));
    const Card = sparkWidget.Card!;
    const view = render(wrap(<Card {...propsFor("m", { preview: false, id: "spark-dock-nap" })} />));
    await step(100);
    fireEvent.click(screen.getByRole("button", { name: "Schlafen" }));
    expect(view.container.querySelector(".nova-w-spark-figure")?.getAttribute("data-mood")).toBe("sleeping");
    expect(screen.getByText(/^Level 2!/)).toBeInTheDocument();
    await step(3_000);
    expect(screen.getByText(/^Level 2!/)).toBeInTheDocument();
    expect(lastKept().xp).toBe(21);
    view.unmount();
  });

  it("says good night itself before it snores", async () => {
    vi.useFakeTimers({ now: noon });
    native.handle = (command, args) => (command === "dock_widget_data" ? (args?.value == null ? JSON.stringify({ ...kept, energy: 70 }) : null) : answer(command, args));
    const Card = sparkWidget.Card!;
    const view = render(wrap(<Card {...propsFor("m", { preview: false, id: "spark-dock-night-line" })} />));
    await step(100);
    fireEvent.click(screen.getByRole("button", { name: "Schlafen" }));
    expect(screen.getByText(/^(Gute Nacht|Nur ein kurzes|Weck mich)/)).toBeInTheDocument();
    view.unmount();
  });

  it("suggests the break only on its tile when it may not send notifications", async () => {
    vi.useFakeTimers({ now: noon });
    native.handle = answer;
    const view = render(wrap(<sparkWidget.Tile {...propsFor("m", { preview: false, id: "spark-dock-b" })} />));
    await step(2_000);
    vi.setSystemTime(noon.getTime() + BREAK_AFTER + MINUTE);
    await step(MINUTE);
    expect(view.container.querySelector(".nova-w-spark-figure")?.getAttribute("data-mood")).toBe("break");
    expect(called("dock_alert")).toHaveLength(0);
    view.unmount();
  });
});

describe("Funke: its seasons", () => {
  const day = (year: number, month: number, date: number, hour = 12, minute = 0) => new Date(year, month, date, hour, minute);

  it("knows when Easter is (also its earliest and latest dates)", () => {
    expect(easterSunday(2024)).toEqual(new Date(2024, 2, 31));
    expect(easterSunday(2025)).toEqual(new Date(2025, 3, 20));
    expect(easterSunday(2026)).toEqual(new Date(2026, 3, 5));
    expect(easterSunday(2027)).toEqual(new Date(2027, 2, 28));
    expect(easterSunday(2038)).toEqual(new Date(2038, 3, 25));
    expect(easterSunday(2285)).toEqual(new Date(2285, 2, 22));
  });

  it("wears a red cap in December and a party hat around New Year – across the year's end", () => {
    expect(sparkSeason(day(2026, 10, 30, 23, 59))).toBeNull();
    expect(sparkSeason(day(2026, 11, 1, 0))).toBe("santa");
    expect(sparkSeason(day(2026, 11, 24))).toBe("santa");
    expect(sparkSeason(day(2026, 11, 27, 23, 59))).toBe("santa");
    expect(sparkSeason(day(2026, 11, 28, 0))).toBe("party");
    expect(sparkSeason(day(2026, 11, 31, 23, 59))).toBe("party");
    expect(sparkSeason(day(2027, 0, 1, 0))).toBe("party");
    expect(sparkSeason(day(2027, 0, 2, 23, 59))).toBe("party");
    expect(sparkSeason(day(2027, 0, 3, 0))).toBeNull();
    expect(sparkSeason(day(2027, 1, 14))).toBeNull();
  });

  it("wears a flower in the Easter weeks, a pumpkin in Halloween's week and sunglasses in summer", () => {
    // Easter 2026 is on 5 April: from Palm Sunday (29 March) to the Sunday after (12 April).
    expect(sparkSeason(day(2026, 2, 28, 23, 59))).toBeNull();
    expect(sparkSeason(day(2026, 2, 29, 0))).toBe("flower");
    expect(sparkSeason(day(2026, 3, 5))).toBe("flower");
    expect(sparkSeason(day(2026, 3, 12, 23, 59))).toBe("flower");
    expect(sparkSeason(day(2026, 3, 13, 0))).toBeNull();
    // Easter 2027 is on 28 March: its weeks reach across the months.
    expect(sparkSeason(day(2027, 2, 20))).toBeNull();
    expect(sparkSeason(day(2027, 2, 21))).toBe("flower");
    expect(sparkSeason(day(2027, 3, 4))).toBe("flower");
    expect(sparkSeason(day(2027, 3, 5))).toBeNull();
    expect(sparkSeason(day(2026, 9, 24, 23, 59))).toBeNull();
    expect(sparkSeason(day(2026, 9, 25, 0))).toBe("pumpkin");
    expect(sparkSeason(day(2026, 9, 31, 23, 59))).toBe("pumpkin");
    expect(sparkSeason(day(2026, 10, 1, 0))).toBeNull();
    expect(sparkSeason(day(2026, 4, 31, 23, 59))).toBeNull();
    expect(sparkSeason(day(2026, 5, 1, 0))).toBe("shades");
    expect(sparkSeason(day(2026, 7, 31, 23, 59))).toBe("shades");
    expect(sparkSeason(day(2026, 8, 1, 0))).toBeNull();
  });

  it("wears its season only when it wears nothing else – and not when switched off", () => {
    const december = day(2026, 11, 14);
    expect(sparkLook(sparkConfig({}), 1, december)).toEqual({ color: SPARK_COLORS[0]!.color, wear: "santa" });
    expect(sparkLook(sparkConfig({}), 1).wear).toBe("none");
    expect(sparkLook(sparkConfig({ wear: "scarf" }), 2, december).wear).toBe("scarf");
    // What isn't open yet isn't worn: its season shows instead.
    expect(sparkLook(sparkConfig({ wear: "crown" }), 3, december).wear).toBe("santa");
    expect(sparkLook(sparkConfig({ seasonal: false }), 1, december).wear).toBe("none");
    expect(sparkLook(sparkConfig({}), 1, day(2026, 2, 3)).wear).toBe("none");
    expect(sparkLook(sparkConfig({}), 1, day(2026, 6, 20)).wear).toBe("shades");
  });

  it("shows it on its tile and in its card, and says so in its look view", () => {
    vi.useFakeTimers({ now: day(2026, 11, 14) });
    const tile = render(wrap(<sparkWidget.Tile {...propsFor("s")} />));
    expect(tile.container.querySelector(".nova-w-spark-figure")).toHaveAttribute("data-wear", "santa");
    expect(tile.container.querySelector(".nova-w-spark-santa")).not.toBeNull();
    tile.unmount();
    const plain = render(wrap(<sparkWidget.Tile {...propsFor("s", { config: { seasonal: false } })} />));
    expect(plain.container.querySelector(".nova-w-spark-figure")).toHaveAttribute("data-wear", "none");
    plain.unmount();

    const Card = sparkWidget.Card!;
    const card = render(wrap(<Card {...propsFor("m")} />));
    const figure = () => card.container.querySelector(".nova-w-spark-figure");
    expect(figure()).toHaveAttribute("data-wear", "santa");
    fireEvent.click(screen.getByRole("button", { name: /Aussehen/ }));
    expect(card.container.querySelector(".nova-w-spark-options")?.textContent).toContain("Nikolausmütze");
    // Switched off in the picture: it takes the cap off (only there).
    fireEvent.click(screen.getByRole("button", { name: "Saisonal" }));
    expect(figure()).toHaveAttribute("data-wear", "none");
    card.unmount();
  });
});

describe("Funke: its sounds", () => {
  const audio = { made: 0, tones: [] as number[] };
  const realAudio = (window as unknown as { AudioContext?: unknown }).AudioContext;
  const param = () => ({ value: 0, setValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() });
  class FakeAudio {
    currentTime = 0;
    destination = {};
    constructor() {
      audio.made++;
    }
    resume = () => Promise.resolve();
    suspend = () => Promise.resolve();
    createGain() {
      return { gain: param(), connect: (to: unknown) => to };
    }
    createOscillator() {
      const frequency = param();
      return {
        type: "sine",
        frequency,
        connect: (to: unknown) => to,
        start: () => audio.tones.push(frequency.setValueAtTime.mock.calls[0]?.[0] as number),
        stop: vi.fn(),
      };
    }
  }
  beforeAll(() => {
    (window as unknown as { AudioContext?: unknown }).AudioContext = FakeAudio;
  });
  afterAll(() => {
    (window as unknown as { AudioContext?: unknown }).AudioContext = realAudio;
  });
  beforeEach(() => {
    audio.tones = [];
  });

  it("is soft and short: a few quiet notes, catches climbing a little scale", () => {
    for (const kind of ["pet", "feed", "catch"] as const) {
      const notes = sparkTones(kind);
      expect(notes.length).toBeGreaterThan(0);
      for (const note of notes) {
        expect(note.gain).toBeLessThanOrEqual(0.05);
        expect((note.at ?? 0) + note.ms).toBeLessThanOrEqual(400);
      }
    }
    const scale = [0, 1, 2, 3].map((step) => sparkTones("catch", step)[0]!.f);
    expect(scale).toEqual([...scale].sort((a, b) => a - b));
    expect(new Set(scale).size).toBe(4);
    // After its top note it starts over.
    expect(sparkTones("catch", 8)[0]!.f).toBe(scale[0]);
    sparkSound("pet", false);
    expect(audio.tones).toHaveLength(0);
  });

  it("stays quiet until its switch is on – then purrs at a pet, nibbles a snack and tinks at each spark", () => {
    vi.useFakeTimers({ now: new Date(2026, 11, 14, 12) });
    const Card = sparkWidget.Card!;
    const quietProps = propsFor("m", { preview: false, id: "spark-sound" });
    const quietCard = render(wrap(<Card {...quietProps} />));
    fireEvent.click(screen.getByRole("button", { name: /Streicheln/ }));
    fireEvent.click(screen.getByRole("button", { name: /Füttern/ }));
    fireEvent.click(screen.getByRole("button", { name: /Sternkeks/ }));
    expect(audio.tones).toHaveLength(0);
    // Its switch, in its look view: off at first.
    fireEvent.click(screen.getByRole("button", { name: /Aussehen/ }));
    const toggle = screen.getByRole("button", { name: "Töne" });
    expect(toggle).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(toggle);
    expect(quietProps.setConfig).toHaveBeenCalledWith({ sound: true });
    quietCard.unmount();

    const loudCard = render(wrap(<Card {...propsFor("m", { preview: false, id: "spark-sound-on", config: { sound: true } })} />));
    fireEvent.click(screen.getByRole("button", { name: /Streicheln/ }));
    expect(audio.tones).toEqual(sparkTones("pet").map((note) => note.f));
    audio.tones = [];
    fireEvent.click(screen.getByRole("button", { name: /Füttern/ }));
    fireEvent.click(screen.getByRole("button", { name: /Sternkeks/ }));
    expect(audio.tones).toEqual(sparkTones("feed").map((note) => note.f));
    audio.tones = [];
    fireEvent.click(screen.getByRole("button", { name: /Spielen/ }));
    fireEvent.pointerDown(screen.getAllByRole("button", { name: "Funken fangen" })[0]!);
    // The next spark rises a moment later.
    act(() => void vi.advanceTimersByTime(500));
    fireEvent.pointerDown(screen.getAllByRole("button", { name: "Funken fangen" })[0]!);
    expect(audio.tones).toEqual([sparkTones("catch", 0)[0]!.f, sparkTones("catch", 1)[0]!.f]);
    loudCard.unmount();
  });

  it("never makes a sound in a picture, even switched on", () => {
    vi.useFakeTimers({ now: new Date(2026, 11, 14, 12) });
    const made = audio.made;
    const Card = sparkWidget.Card!;
    const view = render(wrap(<Card {...propsFor("m", { config: { sound: true } })} />));
    fireEvent.click(screen.getByRole("button", { name: /Streicheln/ }));
    fireEvent.click(view.container.querySelector(".nova-w-spark-scene")!);
    fireEvent.click(screen.getByRole("button", { name: /Füttern/ }));
    fireEvent.click(screen.getByRole("button", { name: /Glühbeere/ }));
    fireEvent.click(screen.getByRole("button", { name: /Spielen/ }));
    fireEvent.pointerDown(screen.getAllByRole("button", { name: "Funken fangen" })[0]!);
    view.unmount();
    expect(audio.tones).toHaveLength(0);
    expect(audio.made).toBe(made);
  });
});
