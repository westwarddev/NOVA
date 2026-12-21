import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DockWidget, DockWidgetSize } from "../../types";
import type { DockWidgetDefinition } from "../types";
import { flushWidgetData, forgetWidgetData } from "../runtime";
import { agoWords, audioOutWidget, brightnessAt, brightnessWidget, bytesWords, CONFIRM_PAUSE, DAY, deviceKind, HOUR, inUse, MINUTE, nextDevice, privacyWidget, quickWidget, samplePc, samplePrivacy, screenName, sensorAppName, sinceWords, splitDeviceName, uptimeWords, type SensorUse } from "./extra";
import {
  alarmDue,
  alarmWidget,
  daysWords,
  fileSize,
  folderLabel,
  foldersWidget,
  gameName,
  gameTimeWidget,
  gameTotals,
  itemsWords,
  limitDue,
  nextAlarm,
  nextDue,
  parseTime,
  playedIn,
  qrWidget,
  recordGame,
  ringDue,
  ringOver,
  sampleShots,
  shotsWidget,
  untilWords,
  wifiText,
  type Alarm,
  type AlarmData,
  type GameData,
} from "./extra-more";

// The desktop, mocked: every native call is only noted (nothing runs, nothing is switched).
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
/** Calls other than reading what a widget kept. */
const sideCalls = () => native.calls.filter((c) => !(c.command === "dock_widget_data" && c.args?.value == null));

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const widget = (kind: string, size: DockWidgetSize = "s", config: Record<string, unknown> = {}): DockWidget => ({ id: `${kind}-test`, kind, size, zone: "tail", index: 0, config });
const props = (definition: DockWidgetDefinition, size: DockWidgetSize, keyboard = vi.fn()) => ({
  widget: widget(definition.kind, size, definition.defaults),
  config: definition.defaults,
  setConfig: () => {},
  size,
  vertical: false,
  preview: true,
  keyboard,
  closeCard: () => {},
  hold: () => {},
});

beforeEach(() => {
  native.calls = [];
  native.handle = () => null;
});
afterEach(() => {
  vi.useRealTimers();
  forgetWidgetData();
});

// A Monday in December, 17:30 local time.
const MONDAY = new Date(2026, 11, 14, 17, 30).getTime();

describe("the fifth wave's words", () => {
  it("say how long ago and since when", () => {
    expect(agoWords(MONDAY - 20_000, MONDAY)).toBe("gerade eben");
    expect(agoWords(MONDAY - 4 * MINUTE, MONDAY)).toBe("vor 4 Min.");
    expect(agoWords(MONDAY - 2 * HOUR, MONDAY)).toBe("vor 2 Std.");
    expect(agoWords(MONDAY - DAY, MONDAY)).toBe("gestern");
    expect(agoWords(MONDAY - 3 * DAY, MONDAY)).toBe("vor 3 Tagen");
    expect(agoWords(new Date(2026, 10, 12, 9).getTime(), MONDAY)).toBe("12.11.");
    expect(agoWords(MONDAY + MINUTE, MONDAY)).toBe("gerade eben");
    expect(sinceWords(MONDAY - 23 * MINUTE, MONDAY)).toBe("seit 23 Min.");
    expect(sinceWords(MONDAY - DAY - HOUR, MONDAY)).toBe("seit 1 Tag");
    expect(sinceWords(MONDAY - 3 * DAY, MONDAY)).toBe("seit 3 Tagen");
  });

  it("say sizes and uptimes in German", () => {
    expect(uptimeWords(12 * MINUTE)).toBe("12 Min.");
    expect(uptimeWords(5 * HOUR + 12 * MINUTE)).toBe("5 Std. 12 Min.");
    expect(uptimeWords(3 * DAY + 4 * HOUR)).toBe("3 Tage 4 Std.");
    expect(uptimeWords(DAY)).toBe("1 Tag");
    expect(uptimeWords(-5)).toBe("0 Min.");
    expect(bytesWords(980)).toBe("980 Bytes");
    expect(bytesWords(12 * 1024)).toBe("12 KB");
    expect(bytesWords(1.24 * 1024 ** 3)).toBe("1,2 GB");
    expect(bytesWords(340 * 1024 ** 2)).toBe("340 MB");
    expect(fileSize(500)).toBe("1 KB");
    expect(fileSize(182 * 1024)).toBe("182 KB");
    expect(fileSize(1.4 * 1024 * 1024)).toBe("1,4 MB");
    expect(itemsWords(null)).toBe("");
    expect(itemsWords(0)).toBe("leer");
    expect(itemsWords(1)).toBe("1 Element");
    expect(itemsWords(1234)).toBe("1.234 Elemente");
    expect(itemsWords(10_000)).toBe("9999+ Elemente");
  });
});

describe("Privatsphäre", () => {
  it("names apps the way people know them", () => {
    expect(sensorAppName("WhatsAppDesktop", true)).toBe("WhatsApp");
    expect(sensorAppName("msedge", false)).toBe("Edge");
    expect(sensorAppName("nova", false)).toBe("NOVA");
    expect(sensorAppName("MyGreatApp", true)).toBe("My Great App");
    expect(sensorAppName("obs64", false)).not.toBe("");
    expect(sensorAppName("tool", false)).toBe("Tool");
  });

  it("puts the camera first and NOVA's own listening last", () => {
    const use = (sensor: SensorUse["sensor"], name: string, last: number, on = true): SensorUse => ({ sensor, name, packaged: false, inUse: on, last });
    const order = inUse([use("mic", "nova", 9), use("loc", "maps", 5), use("mic", "discord", 3), use("cam", "obs64", 1), use("mic", "old", 99, false)]);
    expect(order.map((u) => u.name)).toEqual(["obs64", "discord", "maps", "nova"]);
    expect(inUse(samplePrivacy(MONDAY).uses).map((u) => u.name)).toEqual(["Discord", "nova"]);
  });
});

describe("Audioausgang", () => {
  it("knows a headset from a speaker and splits Windows' names", () => {
    expect(deviceKind("Kopfhörer (HyperX Cloud II)")).toBe("headset");
    expect(deviceKind("Kopfhörer (WH-1000XM4)")).toBe("headphones");
    expect(deviceKind("HP 32 (NVIDIA High Definition Audio)")).toBe("monitor");
    expect(deviceKind("Lautsprecher (Realtek(R) Audio)")).toBe("speaker");
    expect(deviceKind("CABLE Input (VB-Cable)")).toBe("other");
    expect(splitDeviceName("Lautsprecher (Realtek(R) Audio)")).toEqual({ title: "Lautsprecher", detail: "Realtek(R) Audio" });
    expect(splitDeviceName("Soundbar")).toEqual({ title: "Soundbar", detail: null });
    expect(splitDeviceName("  ")).toEqual({ title: "Ausgabegerät", detail: null });
  });

  it("switches round to the next output", () => {
    const devices = [
      { id: "a", name: "A", default: false },
      { id: "b", name: "B", default: true },
      { id: "c", name: "C", default: false },
    ];
    expect(nextDevice(devices)?.id).toBe("c");
    expect(nextDevice(devices.map((d) => ({ ...d, default: d.id === "c" })))?.id).toBe("a");
    expect(nextDevice(devices.slice(0, 1))).toBeNull();
  });
});

describe("Helligkeit", () => {
  it("gives Windows' generic screens a number", () => {
    expect(screenName({ name: "HP 32 Display" }, 0)).toBe("HP 32 Display");
    expect(screenName({ name: "Generic PnP Monitor" }, 1)).toBe("Bildschirm 2");
    expect(screenName({ name: "Generischer PnP-Monitor" }, 2)).toBe("Bildschirm 3");
    expect(screenName({ name: "" }, 0)).toBe("Bildschirm 1");
  });

  it("turns every screen a step from where it is on the wheel (screens set apart stay apart)", async () => {
    const screens = [
      { id: "\\\\.\\DISPLAY1#0", name: "HP 32", primary: true, width: 2560, height: 1440, level: 70 },
      { id: "\\\\.\\DISPLAY2#0", name: "Generic PnP Monitor", primary: false, width: 1920, height: 1080, level: 30 },
    ];
    native.handle = (command, args) => (command === "dock_extras_screens" ? screens : command === "dock_extras_brightness" ? screens.filter((s) => s.id === args?.id).map((s) => ({ ...s, level: args?.level })) : null);
    const BrightnessTile = brightnessWidget.Tile;
    const { container } = render(wrap(<BrightnessTile {...props(brightnessWidget, "m")} preview={false} />));
    await screen.findByText("70 %");
    await act(async () => {
      fireEvent.wheel(container.querySelector(".nova-w-fill")!, { deltaY: -100 });
    });
    const set = native.calls.filter((c) => c.command === "dock_extras_brightness").map((c) => c.args);
    expect(set).toEqual([
      { id: screens[0]!.id, level: 75 },
      { id: screens[1]!.id, level: 35 },
    ]);
  });

  it("knows how bright each hour of the day is, without a jump anywhere", () => {
    const plan = { day: 80, night: 25, morning: 8, evening: 21 };
    const at = (hour: number, minute = 0) => brightnessAt(new Date(2026, 11, 21, hour, minute), plan);
    expect([at(0), at(3), at(6, 30), at(8), at(13), at(18), at(21), at(23, 59)]).toEqual([25, 25, 25, 80, 80, 80, 25, 25]);
    expect(at(19, 30)).toBeGreaterThan(45);
    expect(at(19, 30)).toBeLessThan(60);
    for (let minute = 1; minute < 24 * 60; minute++) expect(Math.abs(at(0, minute) - at(0, minute - 1))).toBeLessThanOrEqual(1);
  });

  it("follows the time of day by itself, and keeps what was turned by hand", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true, now: new Date(2026, 11, 21, 13, 0) });
    try {
      let screens = [
        { id: "\\\\.\\DISPLAY1#0", name: "HP 32", primary: true, width: 2560, height: 1440, level: 40 },
        { id: "\\\\.\\DISPLAY2#0", name: "Laptop", primary: false, width: 1920, height: 1080, level: null as number | null },
      ];
      native.handle = (command, args) => {
        if (command === "dock_extras_screens") return screens;
        if (command !== "dock_extras_brightness") return null;
        screens = screens.map((s) => (s.id === args?.id ? { ...s, level: args?.level as number } : s));
        return screens.filter((s) => s.id === args?.id);
      };
      const levels = () => native.calls.filter((c) => c.command === "dock_extras_brightness").map((c) => c.args?.level);
      const BrightnessTile = brightnessWidget.Tile;
      const config = { ...brightnessWidget.defaults, auto: true };
      const { container } = render(wrap(<BrightnessTile {...props(brightnessWidget, "m")} config={config} preview={false} />));
      // At noon as bright as by day; the screen that can't be told stays out of it.
      await vi.waitFor(() => expect(levels()).toEqual([80]));
      expect(screen.getByText("Automatisch")).toBeTruthy();
      await act(() => vi.advanceTimersByTimeAsync(30 * MINUTE));
      expect(levels()).toEqual([80]);
      // Ten darker by hand: by night it is ten darker as well.
      await act(async () => {
        fireEvent.wheel(container.querySelector(".nova-w-fill")!, { deltaY: 100 });
      });
      await act(() => vi.advanceTimersByTimeAsync(4000));
      await act(async () => {
        fireEvent.wheel(container.querySelector(".nova-w-fill")!, { deltaY: 100 });
      });
      await act(() => vi.advanceTimersByTimeAsync(4000));
      expect(levels().at(-1)).toBe(70);
      for (let minute = 0; minute < 8 * 60; minute++) await act(() => vi.advanceTimersByTimeAsync(MINUTE));
      expect(levels().at(-1)).toBe(15);
      // Down a soft slope: small steps, and not one for every minute.
      const slope = levels().slice(levels().lastIndexOf(70));
      expect(slope.length).toBeLessThan(25);
      slope.forEach((level, i) => i > 0 && expect(Number(slope[i - 1]) - Number(level)).toBeLessThanOrEqual(5));
    } finally {
      flushWidgetData();
      vi.useRealTimers();
    }
  });

  it("touches no screen while it is switched off, and says so in its card", async () => {
    native.handle = (command) => (command === "dock_extras_screens" ? [{ id: "a", name: "HP 32", primary: true, width: 2560, height: 1440, level: 40 }] : null);
    const setConfig = vi.fn();
    const [BrightnessTile, BrightnessCard] = [brightnessWidget.Tile, brightnessWidget.Card!];
    render(wrap(<><BrightnessTile {...props(brightnessWidget, "m")} preview={false} /><BrightnessCard {...props(brightnessWidget, "m")} setConfig={setConfig} preview={false} /></>));
    const auto = await screen.findByRole("switch", { name: /Automatisch/ });
    expect(auto.getAttribute("aria-checked")).toBe("false");
    fireEvent.click(auto);
    expect(setConfig).toHaveBeenCalledWith({ auto: true });
    expect(native.calls.some((c) => c.command === "dock_extras_brightness")).toBe(false);
    flushWidgetData();
  });
});

describe("Schnellaktionen", () => {
  it("has a sample with a reason to restart", () => {
    const pc = samplePc(MONDAY);
    expect(pc.reboot).toContain("update");
    expect(pc.planned).toBeNull();
    expect(MONDAY - pc.bootedAt).toBeGreaterThan(3 * DAY);
  });

  it("restarts only on a real second click, never on a double click", async () => {
    const clock = vi.spyOn(Date, "now").mockReturnValue(MONDAY);
    native.handle = (command) => (command.startsWith("dock_extras_p") ? samplePc(MONDAY) : null);
    const QuickCard = quickWidget.Card!;
    render(wrap(<QuickCard {...props(quickWidget, "m")} preview={false} />));
    const restart = screen.getByRole("button", { name: /Neustart/ });
    const power = () => native.calls.filter((c) => c.command === "dock_extras_power");
    await act(async () => {
      // A double click: armed by the first, the second comes too soon to count.
      fireEvent.click(restart);
      clock.mockReturnValue(MONDAY + 120);
      fireEvent.click(restart);
    });
    expect(restart.textContent).toContain("Sicher?");
    expect(power()).toEqual([]);
    await act(async () => {
      clock.mockReturnValue(MONDAY + CONFIRM_PAUSE + 200);
      fireEvent.click(restart);
    });
    expect(power()).toEqual([{ command: "dock_extras_power", args: { action: "restart", sure: true } }]);
    clock.mockRestore();
  });

  it("lets the tile leave the recycle bin alone", async () => {
    native.handle = () => samplePc(MONDAY);
    const QuickTile = quickWidget.Tile;
    render(wrap(<QuickTile {...props(quickWidget, "m")} preview={false} />));
    await act(async () => {});
    expect(native.calls.find((c) => c.command === "dock_extras_pc")?.args).toEqual({ trash: false });
  });
});

describe("Screenshots", () => {
  it("shows sample screenshots, the newest first", () => {
    const shots = sampleShots(MONDAY).shots;
    expect(shots.length).toBeGreaterThanOrEqual(4);
    expect(shots.every((s, i) => i === 0 || s.at < shots[i - 1]!.at)).toBe(true);
    expect(shots[0]!.thumb).toMatch(/^data:image\/svg\+xml/);
  });

  it("has the tile ask only for the thumbnails it shows", async () => {
    native.handle = () => ({ found: true, shots: [] });
    const ShotsTile = shotsWidget.Tile;
    const small = render(wrap(<ShotsTile {...props(shotsWidget, "s")} preview={false} />));
    await act(async () => {});
    small.unmount();
    const large = render(wrap(<ShotsTile {...props(shotsWidget, "l")} preview={false} />));
    await act(async () => {});
    large.unmount();
    expect(native.calls.filter((c) => c.command === "dock_extras_shots").map((c) => c.args)).toEqual([{ most: 1 }, { most: 3 }]);
  });

  it("hands a picture to the Discord tab, and stays open with the reason when that fails", async () => {
    const shot = sampleShots(MONDAY).shots[0]!;
    let fails = true;
    native.handle = (command) => {
      if (command === "dock_extras_shots") return { found: true, shots: [{ ...shot, id: "a1" }] };
      if (command === "dock_discord_shot" && fails) throw new Error("Das Bild gibt es nicht mehr.");
      return null;
    };
    const closeCard = vi.fn();
    const ShotsCard = shotsWidget.Card!;
    const card = render(wrap(<ShotsCard {...props(shotsWidget, "m")} preview={false} closeCard={closeCard} />));
    await act(async () => {});
    const button = await card.findByRole("button", { name: "An Discord" });
    await act(async () => button.click());
    expect(card.getByText("Das Bild gibt es nicht mehr.")).toBeInTheDocument();
    expect(closeCard).not.toHaveBeenCalled();
    fails = false;
    await act(async () => button.click());
    expect(closeCard).toHaveBeenCalledOnce();
    expect(native.calls.filter((c) => c.command === "dock_discord_shot").map((c) => c.args)).toEqual([{ id: "a1" }, { id: "a1" }]);
    card.unmount();
  });
});

describe("Ordner", () => {
  it("names folders in German, drives as drives", () => {
    expect(folderLabel("C:\\Users\\du\\Projekte")).toBe("Projekte");
    expect(folderLabel("C:\\Users\\du\\Documents")).toBe("Dokumente");
    expect(folderLabel("C:\\Users\\du\\Pictures\\")).toBe("Bilder");
    expect(folderLabel("D:\\")).toBe("Laufwerk D:");
    expect(folderLabel("e:")).toBe("Laufwerk E:");
    expect(folderLabel("D:\\Uni\\Semester 5")).toBe("Semester 5");
  });
});

describe("QR-Code", () => {
  it("writes the WLAN code phones join with, escaped", () => {
    expect(wifiText("Zuhause", "geheim123", "WPA")).toBe("WIFI:T:WPA;S:Zuhause;P:geheim123;;");
    expect(wifiText('Café;"5G"', "a:b\\c,d", "SAE")).toBe('WIFI:T:SAE;S:Café\\;\\"5G\\";P:a\\:b\\\\c\\,d;;');
    expect(wifiText("Gast", "ignored", "nopass")).toBe("WIFI:T:nopass;S:Gast;;");
  });
});

describe("Spielzeit", () => {
  it("cleans up window titles into game names", () => {
    expect(gameName("Minecraft* 1.21.4 - Singleplayer")).toBe("Minecraft");
    expect(gameName("Rocket League (64-bit, DX11)")).toBe("Rocket League");
    expect(gameName("Counter-Strike 2")).toBe("Counter-Strike 2");
    expect(gameName("ELDEN RING™")).toBe("ELDEN RING");
    expect(gameName("   ")).toBe("Spiel");
  });

  it("records a run once, growing while it lasts", () => {
    const start = MONDAY - 40 * MINUTE;
    let data: GameData = { sessions: [] };
    data = recordGame(data, { title: "Counter-Strike 2", started: start, ended: null, running: true }, MONDAY - 20 * MINUTE);
    data = recordGame(data, { title: "Counter-Strike 2", started: start, ended: null, running: true }, MONDAY);
    expect(data.sessions).toHaveLength(1);
    expect(data.sessions[0]!.e - data.sessions[0]!.s).toBe(40 * MINUTE);
    // An older reading changes nothing; a game that ended keeps its end.
    expect(recordGame(data, { title: "Counter-Strike 2", started: start, ended: null, running: true }, MONDAY - 30 * MINUTE)).toBe(data);
    const ended = recordGame(data, { title: "Counter-Strike 2", started: start, ended: MONDAY + 5 * MINUTE, running: false }, MONDAY + HOUR);
    expect(ended.sessions[0]!.e).toBe(MONDAY + 5 * MINUTE);
    // A game NOVA lost sight of (no end known) is left as it was.
    expect(recordGame(data, { title: "X", started: start, ended: null, running: false }, MONDAY)).toBe(data);
    // Old runs fall out after about two weeks.
    const old = recordGame({ sessions: [{ k: "1", t: "Alt", s: MONDAY - 20 * DAY, e: MONDAY - 20 * DAY + HOUR }] }, { title: "Neu", started: MONDAY - HOUR, ended: null, running: true }, MONDAY);
    expect(old.sessions.map((s) => s.t)).toEqual(["Neu"]);
  });

  it("adds up time within a span, per game, hidden games left out", () => {
    const midnight = new Date(2026, 11, 14).getTime();
    const sessions = [
      { k: "1", t: "A", s: midnight - HOUR, e: midnight + HOUR },
      { k: "2", t: "B", s: midnight + 2 * HOUR, e: midnight + 6 * HOUR },
      { k: "3", t: "A", s: midnight + 6 * HOUR, e: midnight + 7 * HOUR },
    ];
    expect(playedIn(sessions, midnight, MONDAY)).toBe(6 * HOUR);
    expect(playedIn(sessions, midnight, MONDAY, ["B"])).toBe(2 * HOUR);
    expect(gameTotals(sessions, midnight - DAY, MONDAY)).toEqual([
      { name: "B", ms: 4 * HOUR },
      { name: "A", ms: 3 * HOUR },
    ]);
    expect(limitDue(2 * HOUR, 120, undefined, "2026-12-14")).toBe(true);
    expect(limitDue(2 * HOUR, 120, "2026-12-14", "2026-12-14")).toBe(false);
    expect(limitDue(2 * HOUR, 0, undefined, "2026-12-14")).toBe(false);
    expect(limitDue(HOUR, 120, undefined, "2026-12-14")).toBe(false);
  });
});

describe("Wecker", () => {
  const alarm = (patch: Partial<Alarm> = {}): Alarm => ({ id: "a", h: 7, m: 0, days: [1, 2, 3, 4, 5], label: "", on: true, since: MONDAY - 2 * DAY, ...patch });
  const data = (alarms: Alarm[], patch: Partial<AlarmData> = {}): AlarmData => ({ alarms, ringing: null, snooze: null, fired: {}, ...patch });

  it("finds the next time on the chosen weekdays", () => {
    const at = (d: number, h: number, m = 0) => new Date(2026, 11, d, h, m).getTime();
    expect(nextDue({ h: 7, m: 0, days: [1, 2, 3, 4, 5] }, MONDAY)).toBe(at(15, 7));
    expect(nextDue({ h: 18, m: 0, days: [] }, MONDAY)).toBe(at(14, 18));
    // Friday evening: the next weekday alarm is Monday.
    expect(nextDue({ h: 7, m: 0, days: [1, 2, 3, 4, 5] }, at(18, 20))).toBe(at(21, 7));
    expect(nextDue({ h: 9, m: 30, days: [0, 6] }, MONDAY)).toBe(at(19, 9, 30));
    // Not before it was set, not twice for one time.
    expect(alarmDue(alarm({ h: 17, m: 0, since: MONDAY - 2 * HOUR }), {})).toBe(at(14, 17));
    expect(alarmDue(alarm({ h: 17, m: 0, since: MONDAY - 2 * HOUR }), { a: at(14, 17) })).toBe(at(15, 17));
  });

  it("picks the soonest alarm, a snooze included", () => {
    const set = MONDAY - 1000;
    const list = [alarm({ id: "a", h: 7, since: set }), alarm({ id: "b", h: 18, days: [], since: set }), alarm({ id: "c", h: 17, m: 45, on: false, since: set })];
    const next = nextAlarm(data(list, { fired: {} }));
    expect(next?.alarm.id).toBe("b");
    expect(next?.at).toBe(new Date(2026, 11, 14, 18).getTime());
    expect(nextAlarm(data(list, { snooze: { id: "a", until: MONDAY + 5 * MINUTE } }))?.at).toBe(MONDAY + 5 * MINUTE);
    expect(nextAlarm(data([]))).toBeNull();
  });

  it("rings when due, once, a one-off then off; a missed alarm stays silent", () => {
    const due = new Date(2026, 11, 14, 18, 0).getTime();
    const once = data([alarm({ id: "b", h: 18, days: [], since: MONDAY - HOUR })]);
    expect(ringDue(once, due - MINUTE).rings).toBeNull();
    const rung = ringDue(once, due + 20_000);
    expect(rung.rings?.id).toBe("b");
    expect(rung.data.ringing).toEqual({ id: "b", at: due, since: due + 20_000 });
    expect(rung.data.alarms[0]!.on).toBe(false);
    expect(ringDue(rung.data, due + 30_000).rings).toBeNull();
    const late = ringDue(once, due + HOUR);
    expect(late.rings).toBeNull();
    expect(late.missed?.id).toBe("b");
    expect(late.data.ringing).toBeNull();
    // Weekday alarms stay on and ring again the next day.
    const daily = ringDue(data([alarm({ id: "d", h: 18 })]), due + 1000);
    expect(daily.data.alarms[0]!.on).toBe(true);
    expect(nextAlarm(daily.data)?.at).toBe(new Date(2026, 11, 15, 18).getTime());
    // A snooze rings again when it runs out.
    const snoozed = ringDue(data([alarm({ id: "d", h: 18 })], { fired: { d: due }, snooze: { id: "d", until: due + 5 * MINUTE } }), due + 5 * MINUTE + 1000);
    expect(snoozed.rings?.id).toBe("d");
    expect(snoozed.data.snooze).toBeNull();
  });

  it("keeps another alarm's snooze when one rings, and rings its full while even when found late", () => {
    const due = new Date(2026, 11, 14, 18, 0).getTime();
    const two = data([alarm({ id: "a", h: 17, m: 55 }), alarm({ id: "b", h: 18 })], { fired: { a: due - 5 * MINUTE }, snooze: { id: "a", until: due + 2 * MINUTE } });
    const b = ringDue(two, due + 1000);
    expect(b.rings?.id).toBe("b");
    expect(b.data.snooze).toEqual({ id: "a", until: due + 2 * MINUTE });
    const a = ringDue(b.data, due + 2 * MINUTE + 1000);
    expect(a.rings?.id).toBe("a");
    expect(a.data.snooze).toBeNull();
    // Found eight minutes late (the PC slept): it still rings for five minutes from then.
    const late = ringDue(data([alarm({ id: "c", h: 18, days: [], since: MONDAY - HOUR })]), due + 8 * MINUTE);
    expect(late.rings?.id).toBe("c");
    expect(ringOver(late.data.ringing!, due + 12 * MINUTE)).toBe(false);
    expect(ringOver(late.data.ringing!, due + 14 * MINUTE)).toBe(true);
    // Kept from before the dock was away (no start noted): over five minutes after its time.
    expect(ringOver({ id: "c", at: due }, due + 6 * MINUTE)).toBe(true);
  });

  it("never drops an alarm for a new one when the list is full, nor saves twice on a held Enter", async () => {
    const eight = Array.from({ length: 8 }, (_, i) => alarm({ id: `x${i}`, h: 6 + i }));
    let kept = data(eight);
    native.handle = (command, args) => (command === "dock_widget_data" && args?.value == null ? JSON.stringify(kept) : null);
    const writes = () => native.calls.filter((c) => c.command === "dock_widget_data" && c.args?.value != null);
    const AlarmCard = alarmWidget.Card!;
    const full = render(wrap(<AlarmCard {...props(alarmWidget, "m")} preview={false} />));
    await screen.findByText("06:00");
    const name = screen.getByLabelText("Name");
    fireEvent.change(name, { target: { value: "Noch einer" } });
    fireEvent.keyDown(name, { key: "Enter" });
    expect(writes()).toEqual([]);
    full.unmount();
    forgetWidgetData();
    kept = data(eight.slice(0, 2));
    render(wrap(<AlarmCard {...props(alarmWidget, "m")} preview={false} />));
    await screen.findByText("06:00");
    const field = screen.getByLabelText("Name");
    fireEvent.change(field, { target: { value: "Neu" } });
    fireEvent.keyDown(field, { key: "Enter" });
    fireEvent.keyDown(field, { key: "Enter", repeat: true });
    fireEvent.keyDown(field, { key: "Enter", repeat: true });
    expect(writes()).toHaveLength(1);
    expect((JSON.parse(String(writes()[0]!.args!.value)) as AlarmData).alarms).toHaveLength(3);
  });

  it("says days and spans short", () => {
    expect(daysWords([])).toBe("Einmal");
    expect(daysWords([0, 1, 2, 3, 4, 5, 6])).toBe("Täglich");
    expect(daysWords([5, 4, 3, 2, 1])).toBe("Mo–Fr");
    expect(daysWords([6, 0])).toBe("Sa, So");
    expect(daysWords([5, 1, 3])).toBe("Mo, Mi, Fr");
    expect(daysWords([0, 2])).toBe("Di, So");
    expect(untilWords(30_000)).toBe("in 1 Min.");
    expect(untilWords(5 * MINUTE)).toBe("in 5 Min.");
    expect(untilWords(9 * HOUR + 12 * MINUTE)).toBe("in 9 Std. 12 Min.");
    expect(untilWords(2 * DAY)).toBe("in 2 Tagen");
    expect(parseTime("07:30")).toEqual([7, 30]);
    expect(parseTime("7:05")).toEqual([7, 5]);
    expect(parseTime("24:00")).toBeNull();
    expect(parseTime("abc")).toBeNull();
  });
});

describe("the fifth wave's widgets in a picture", () => {
  const all = [privacyWidget, audioOutWidget, brightnessWidget, quickWidget, shotsWidget, foldersWidget, qrWidget, gameTimeWidget, alarmWidget];

  it("have unique kinds, German descriptions and fitting sizes", () => {
    expect(new Set(all.map((d) => d.kind)).size).toBe(all.length);
    for (const definition of all) {
      expect(definition.sizes).toContain(definition.defaultSize);
      expect(definition.description.length).toBeGreaterThan(20);
      expect(definition.cardWidth ?? 0).toBeLessThanOrEqual(320);
    }
  });

  it("draw every tile and card with sample data, calling nothing", () => {
    for (const definition of all) {
      for (const size of definition.sizes) {
        const Tile = definition.Tile;
        const { container, unmount } = render(wrap(<Tile {...props(definition, size)} />));
        expect(container.querySelector(".nova-dock-tile")).not.toBeNull();
        unmount();
      }
      const Card = definition.Card!;
      const keyboard = vi.fn();
      const { container, unmount } = render(wrap(<Card {...props(definition, "m", keyboard)} />));
      expect(container.querySelector(".nova-w-card")).not.toBeNull();
      expect(container.textContent?.length ?? 0).toBeGreaterThan(20);
      // Even clicked all over, a picture changes nothing and asks the PC for nothing.
      container.querySelectorAll("button").forEach((button) => fireEvent.click(button));
      unmount();
      // A card gives the keyboard back when it closes (never takes it in a picture).
      expect(keyboard).not.toHaveBeenCalledWith(true);
    }
    expect(sideCalls()).toEqual([]);
  });

  it("show the sample content in the gallery", () => {
    const ShotsCard = shotsWidget.Card!;
    const QrCard = qrWidget.Card!;
    const AlarmCard = alarmWidget.Card!;
    const GameCard = gameTimeWidget.Card!;
    const PrivacyCard = privacyWidget.Card!;
    const FoldersTile = foldersWidget.Tile;
    const shots = render(wrap(<ShotsCard {...props(shotsWidget, "m")} />));
    expect(shots.container.querySelectorAll(".nova-w-shots-grid button").length).toBeGreaterThan(3);
    shots.unmount();
    const qr = render(wrap(<QrCard {...props(qrWidget, "m")} />));
    expect(qr.container.querySelector(".nova-w-qr-code path")?.getAttribute("d")).toMatch(/^M0 0h7/);
    qr.unmount();
    const folders = render(wrap(<FoldersTile {...props(foldersWidget, "l")} />));
    expect(folders.container.textContent).toContain("Projekte");
    folders.unmount();
    const alarms = render(wrap(<AlarmCard {...props(alarmWidget, "m")} />));
    expect(alarms.container.textContent).toContain("Aufstehen");
    expect(alarms.container.textContent).toContain("Mo–Fr");
    alarms.unmount();
    const game = render(wrap(<GameCard {...props(gameTimeWidget, "m")} />));
    expect(game.container.textContent).toContain("Counter-Strike 2");
    game.unmount();
    const privacy = render(wrap(<PrivacyCard {...props(privacyWidget, "m")} />));
    expect(privacy.container.textContent).toContain("Discord");
    privacy.unmount();
  });
});
