import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { DockView } from "../DockView";
import { SAMPLE_DOCK_APPS } from "../sampleApps";
import { DEFAULT_DOCK_LOOK, type DockWidget } from "../types";
import { DockFind } from "../DockFind";
import { timeWords } from "./builtin/clocks";
import { distanceFromEarth, longitudeAt, PLANETS } from "./builtin/space";
import { countMinute, NEWS_SOURCES } from "./builtin/daily";
import { uptimeText } from "./builtin/device";
import { joyNow, moodOf } from "./builtin/fun";
import { QUOTES } from "./builtin/sound";
import { colorTexts } from "./builtin/tools";
import { breathAt, streakOf } from "./builtin/well";
import { todayKey } from "./runtime";
import { moonPath, moonPhase, sunTimes } from "./builtin/media";
import { formatRate } from "./builtin/system";
import { daysUntil, easter, germanHolidays, isoWeek, nextFocusPhase, nextHoliday, zoneTime } from "./builtin/time";
import { calcWidget, evaluate, formatNumber } from "./builtin/work";
import { DOCK_WIDGETS, dockWidget, findDockWidgets } from "./registry";
import { WIDGET_SETS, widgetsOfSet } from "./sets";
import { afterUnpin, formatSpan, makeWidget, nearestSpot, placeWidget, widgetsAt } from "./runtime";

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const widget = (kind: string, change: Partial<DockWidget> = {}): DockWidget => ({ id: `${kind}-1`, kind, size: "s", zone: "tail", index: 0, config: {}, ...change });

describe("the dock's widgets", () => {
  it("are a catalogue Rust can keep: unique kinds of its shape, each with a tile and a size it knows", () => {
    expect(DOCK_WIDGETS.length).toBeGreaterThanOrEqual(17);
    expect(new Set(DOCK_WIDGETS.map((w) => w.kind)).size).toBe(DOCK_WIDGETS.length);
    for (const definition of DOCK_WIDGETS) {
      expect(definition.kind).toMatch(/^[a-z0-9-]{1,40}$/);
      expect(definition.sizes).toContain(definition.defaultSize);
      expect(definition.Tile).toBeTypeOf("function");
    }
    // The focus timer is found by the word too, beside the pack's own Pomodoro.
    expect(findDockWidgets("pomodoro", null).map((w) => w.kind)).toContain("focus");
    expect(findDockWidgets("", "system").every((w) => w.category === "system")).toBe(true);
    expect(dockWidget("from-a-newer-nova")).toBeNull();
    expect(makeWidget("weather", "m").id).toMatch(/^[A-Za-z0-9_-]{1,40}$/);
  });

  it("go where they are dropped, and stay beside the same apps when one comes off", () => {
    const a = widget("cpu", { id: "a", zone: "apps", index: 1 });
    const b = widget("note", { id: "b", zone: "apps", index: 3 });
    const c = widget("timer", { id: "c" });
    expect(placeWidget([a, b, c], c, { zone: "apps", index: 3, before: "b" }).map((w) => `${w.id}:${w.zone}:${w.index}`)).toEqual(["a:apps:1", "c:apps:3", "b:apps:3"]);
    expect(placeWidget([a, b], c, { zone: "lead", index: 7, before: null }).at(-1)).toMatchObject({ id: "c", zone: "lead", index: 0 });
    expect(afterUnpin([a, b], 2).map((w) => w.index)).toEqual([1, 2]);
    expect(widgetsAt([a, b], 2, 2).map((w) => w.id)).toEqual(["b"]);
    expect(nearestSpot([{ at: 10, slot: { zone: "lead", index: 0, before: null } }, { at: 60, slot: { zone: "apps", index: 0, before: null } }], 48)?.slot.zone).toBe("apps");
  });

  it("calculate point before line, without eval, and show results the German way", () => {
    expect(evaluate("12,5+3×4")).toBe(24.5);
    expect(evaluate("2+3*4")).toBe(14);
    expect(evaluate("10÷4")).toBe(2.5);
    expect(evaluate("200×10%")).toBe(20);
    expect(evaluate("200+10%")).toBe(220);
    expect(evaluate("200-10%")).toBe(180);
    expect(evaluate("5--3")).toBe(8);
    expect(evaluate("-3+5")).toBe(2);
    expect(evaluate("1÷0")).toBeNull();
    expect(evaluate("3+")).toBeNull();
    expect(evaluate("alert(1)")).toBeNull();
    expect(formatNumber(0.1 + 0.2)).toBe("0,3");
    expect(formatNumber(1234567)).toBe("1.234.567");
  });

  it("give the last number its sign without eating a minus, and leave the keys to a page around a picture", () => {
    const Card = calcWidget.Card!;
    const props = { widget: widget("calc", { id: "calc-test" }), config: {}, setConfig: () => {}, size: "s" as const, vertical: false, keyboard: () => {}, closeCard: () => {} };
    const { unmount } = render(wrap(<Card {...props} preview={false} />));
    for (const key of ["5", "-", "3", "±"]) fireEvent.click(screen.getByRole("button", { name: key }));
    expect(screen.getByText("5−−3")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "=" }));
    expect(screen.getByText("5--3 = 8")).toBeInTheDocument();
    unmount();
    const picture = render(wrap(<Card {...props} widget={widget("calc", { id: "calc-picture" })} preview />));
    fireEvent.keyDown(window, { key: "7" });
    expect(picture.container.querySelector(".nova-w-calc-expr")?.textContent).toBe("0");
  });

  it("know the holidays, the week and how long until a day", () => {
    expect(easter(2026)).toEqual(new Date(2026, 3, 5));
    const holidays = germanHolidays(2026);
    expect(holidays.get("2026-05-14")).toBe("Christi Himmelfahrt");
    expect(holidays.get("2026-10-03")).toBe("Tag der Deutschen Einheit");
    expect(isoWeek(new Date(2026, 11, 13))).toBe(50);
    expect(nextHoliday(new Date(2026, 11, 13))).toEqual({ name: "Heiligabend", days: 11 });
    expect(daysUntil("2026-12-24", new Date(2026, 11, 13))).toBe(11);
    expect(daysUntil("kein Datum", new Date())).toBeNull();
    expect(zoneTime("Asia/Tokyo", Date.UTC(2026, 0, 1, 0, 0)).hours).toBe(9);
  });

  it("count down in rounds of focus and pause", () => {
    const config = { focus: 25, pause: 5, long: 15, rounds: 4 };
    const start = { phase: "focus" as const, endsAt: null, left: null, round: 1, ringing: false };
    expect(nextFocusPhase(start, config).phase).toBe("pause");
    expect(nextFocusPhase({ ...start, phase: "pause" }, config)).toMatchObject({ phase: "focus", round: 2 });
    expect(nextFocusPhase({ ...start, round: 4 }, config).phase).toBe("long");
    expect(nextFocusPhase({ ...start, phase: "long", round: 4 }, config)).toMatchObject({ phase: "focus", round: 1 });
    expect(formatSpan(65_000)).toBe("1:05");
    expect(formatSpan(3_725_000)).toBe("1:02:05");
    expect(formatSpan(1234, 2)).toBe("0:01,23");
  });

  it("work out the sun and the moon without the internet", () => {
    const berlin = sunTimes(new Date(2026, 5, 21), 52.52, 13.405);
    const utcHours = (ms: number | null) => (ms === null ? NaN : new Date(ms).getUTCHours() + new Date(ms).getUTCMinutes() / 60);
    expect(utcHours(berlin.rise)).toBeGreaterThan(2.5);
    expect(utcHours(berlin.rise)).toBeLessThan(3);
    expect(utcHours(berlin.set)).toBeGreaterThan(19.3);
    expect(utcHours(berlin.set)).toBeLessThan(19.8);
    expect(sunTimes(new Date(2026, 5, 21), 80, 0).rise).toBeNull();
    expect(moonPhase(Date.UTC(2024, 0, 25, 17, 54)).name).toBe("Vollmond");
    expect(moonPhase(Date.UTC(2024, 0, 11, 11, 57)).name).toBe("Neumond");
    expect(moonPath(0.25)).toContain("A0.00 10");
  });

  it("let Funke's joy fade slowly and let it sleep at night", () => {
    const at = Date.UTC(2026, 0, 1, 12);
    expect(joyNow({ joy: 70, at, pets: 0, fed: 0 }, at + 60 * 60_000)).toBe(60);
    expect(joyNow({ joy: 70, at: 0, pets: 0, fed: 0 }, at)).toBe(70);
    expect(moodOf(80, 12)).toBe("happy");
    expect(moodOf(80, 23)).toBe("sleeping");
    expect(moodOf(20, 12)).toBe("bored");
    expect(formatRate(1536)).toBe("1,5 KB/s");
    expect(formatRate(500)).toBe("500 B/s");
    expect(formatRate(2_500_000, true)).toBe("2,4M");
  });

  it("breathe in rhythm, count streaks, read colours and uptimes, and quote only with a source", () => {
    expect(breathAt("box", 0)).toMatchObject({ step: "Einatmen", round: 0 });
    expect(breathAt("box", 2000).size).toBeCloseTo(0.5, 1);
    expect(breathAt("box", 5000)).toMatchObject({ step: "Halten", size: 1 });
    expect(breathAt("box", 16_500).round).toBe(1);
    const today = new Date(2026, 11, 13);
    const day = (offset: number) => todayKey(new Date(2026, 11, 13 + offset));
    expect(streakOf([day(0), day(-1), day(-2), day(-4)], today)).toBe(3);
    expect(streakOf([day(-1), day(-2)], today)).toBe(2);
    expect(streakOf([day(-2)], today)).toBe(0);
    expect(colorTexts("#3a7bd5")).toEqual({ hex: "#3a7bd5", rgb: "rgb(58, 123, 213)", hsl: "hsl(215, 65%, 53%)" });
    expect(uptimeText(3 * 86_400 + 4 * 3600)).toBe("3 T. 4 Std.");
    expect(uptimeText(8 * 60)).toBe("8 Min.");
    expect(QUOTES.every((q) => q.text && q.by)).toBe(true);
  });

  it("search the dock's own way: arrow keys, Enter opens, and what opened keeps the keyboard", async () => {
    const onFind = vi.fn(async (query: string) => ({ apps: query ? [{ kind: "app" as const, id: "a1", name: "Spotify", detail: "App", tag: "", icon: null }, { kind: "app" as const, id: "a2", name: "Steam", detail: "App", tag: "", icon: null }] : [], places: [], files: [], recent: !query }));
    const onOpen = vi.fn();
    const keyboard = vi.fn();
    const onClose = vi.fn();
    render(<DockFind onFind={onFind} onOpen={onOpen} keyboard={keyboard} onClose={onClose} />);
    expect(keyboard).toHaveBeenCalledWith(true);
    const field = screen.getByRole("combobox", { name: "Suchen" });
    fireEvent.change(field, { target: { value: "s" } });
    // Two apps and the web.
    await waitFor(() => expect(screen.getAllByRole("option")).toHaveLength(3));
    fireEvent.keyDown(field, { key: "ArrowDown" });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(onOpen).toHaveBeenCalledWith("app", "a2");
    expect(keyboard).toHaveBeenLastCalledWith(false, false);
    expect(onClose).toHaveBeenCalled();
    expect(screen.getByText("„s“ im Web suchen")).toBeInTheDocument();
  });

  it("count screen time per app and day, keep a week, and know where the news come from", () => {
    let data = { days: {} as Record<string, Record<string, { name: string; minutes: number }>> };
    data = countMinute(data, "2026-12-13", { id: "a", name: "Roblox" });
    data = countMinute(data, "2026-12-13", { id: "a", name: "Roblox" });
    data = countMinute(data, "2026-12-13", { id: "b", name: "Edge" });
    expect(data.days["2026-12-13"]).toEqual({ a: { name: "Roblox", minutes: 2 }, b: { name: "Edge", minutes: 1 } });
    for (let day = 1; day <= 12; day++) data = countMinute(data, `2026-12-${String(day).padStart(2, "0")}`, { id: "a", name: "Roblox" });
    expect(Object.keys(data.days)).toHaveLength(8);
    expect(Object.keys(data.days).sort().at(-1)).toBe("2026-12-13");
    expect(Object.values(NEWS_SOURCES).every((s) => s.url.startsWith("https://"))).toBe(true);
  });

  it("put the planets where they are and know how far Mars is", () => {
    // At J2000 the mean longitudes are the table's own.
    expect(longitudeAt(PLANETS[2], Date.UTC(2000, 0, 1, 12))).toBeCloseTo(100.46, 2);
    // A year later the Earth is round once more (within a degree).
    expect(Math.abs(longitudeAt(PLANETS[2], Date.UTC(2001, 0, 1, 18)) - 100.46)).toBeLessThan(1.5);
    const mars = distanceFromEarth(PLANETS[3], Date.UTC(2026, 11, 13));
    expect(mars).toBeGreaterThan(0.52);
    expect(mars).toBeLessThan(2.53);
  });

  it("say the time in German words, as one does", () => {
    expect(timeWords(15, 15)).toEqual(["ES", "IST", "VIERTEL", "NACH", "DREI"]);
    expect(timeWords(13, 0)).toEqual(["ES", "IST", "EIN", "UHR"]);
    expect(timeWords(13, 32)).toEqual(["ES", "IST", "HALB", "ZWEI"]);
    expect(timeWords(0, 27)).toEqual(["ES", "IST", "FÜNF·", "VOR", "HALB", "EINS"]);
    expect(timeWords(23, 58)).toEqual(["ES", "IST", "FÜNF·", "VOR", "ZWÖLF"]);
  });

  it("fill a dock from a set: only known widgets, each once, in sizes they have", () => {
    for (const set of WIDGET_SETS) {
      const widgets = widgetsOfSet(set.id);
      expect(new Set(widgets.map((w) => w.kind)).size).toBe(widgets.length);
      for (const w of widgets) expect(dockWidget(w.kind)?.sizes).toContain(w.size);
    }
    expect(widgetsOfSet("calm").map((w) => w.kind)).toEqual(["calendar", "weather", "battery"]);
    expect(widgetsOfSet("nope")).toEqual([]);
  });

  it("all draw their tile and their card", () => {
    for (const definition of DOCK_WIDGETS) {
      const instance = widget(definition.kind, { size: definition.defaultSize });
      const props = { widget: instance, config: definition.defaults, setConfig: () => {}, size: definition.defaultSize, vertical: false, preview: true, keyboard: () => {}, closeCard: () => {} };
      const { unmount } = render(wrap(<definition.Tile {...props} />));
      unmount();
      if (definition.Card) {
        const card = render(wrap(<definition.Card {...props} />));
        card.unmount();
      }
    }
  });

  it("sit in the bar, open their card on a click and change size or go from their menu", () => {
    const onWidgets = vi.fn();
    const widgets = [widget("focus", { id: "f", size: "m" }), widget("cpu", { id: "c", zone: "apps", index: 1 })];
    render(wrap(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} widgets={widgets} onWidgets={onWidgets} onReorder={() => {}} />));
    // Among the apps: after the first pinned one.
    const cpu = screen.getByRole("button", { name: "Prozessor" });
    const firstApp = screen.getByRole("button", { name: new RegExp(SAMPLE_DOCK_APPS[0]!.name) });
    expect(firstApp.compareDocumentPosition(cpu) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Fokus" }));
    expect(screen.getByRole("dialog", { name: "Fokus" })).toBeInTheDocument();
    fireEvent.contextMenu(cpu);
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Groß" }));
    expect(onWidgets).toHaveBeenLastCalledWith([widgets[0], { ...widgets[1], size: "l" }]);
    fireEvent.contextMenu(cpu);
    fireEvent.click(screen.getByRole("menuitem", { name: "Entfernen" }));
    expect(onWidgets).toHaveBeenLastCalledWith([widgets[0]]);
  });

  it("come from the drawer of the edit mode, and leave with their ×", () => {
    const onWidgets = vi.fn();
    const onEditing = vi.fn();
    const widgets = [widget("note", { id: "n" })];
    render(wrap(<DockView look={DEFAULT_DOCK_LOOK} apps={SAMPLE_DOCK_APPS} widgets={widgets} onWidgets={onWidgets} editing onEditing={onEditing} />));
    expect(screen.getByRole("dialog", { name: "Widgets hinzufügen" })).toBeInTheDocument();
    const timer = screen.getByTitle(/Eieruhr/);
    fireEvent.pointerDown(timer, { button: 0, buttons: 1, clientX: 10, clientY: 10 });
    fireEvent.pointerUp(timer, { button: 0, clientX: 10, clientY: 10 });
    expect(onWidgets).toHaveBeenLastCalledWith([widgets[0], expect.objectContaining({ kind: "timer", zone: "tail" })]);
    fireEvent.click(screen.getByRole("button", { name: "Notizzettel entfernen" }));
    expect(onWidgets).toHaveBeenLastCalledWith([]);
    fireEvent.click(screen.getByRole("button", { name: "Fertig" }));
    expect(onEditing).toHaveBeenCalledWith(false);
  });
});
