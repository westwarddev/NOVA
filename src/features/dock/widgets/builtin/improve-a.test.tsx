import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Forecast, HourlyWeather } from "@/features/live/api";
import type { MediaState } from "@/features/media/api";
import type { DockWidget, DockWidgetSize } from "../../types";
import { forgetWidgetData, todayKey } from "../runtime";
import type { DockWidgetDefinition } from "../types";
import { mixerName, placeClock, playedAt, playerWidget, playsHere, rainOutlook, rainText, sampleForecast, skyWidget, smoothPath, tempColor, upcomingHours, weatherWidget } from "./media";
import { addPing, canEnd, cpuTemperature, cpuWidget, drivesWidget, endText, gpuWidget, groupPrograms, heatColor, memoryWidget, networkWidget, pingQuality, pingStats, topPrograms } from "./system";
import { calendarWidget, countdownWidget, creditFocus, focusMessage, focusStats, focusTime, focusWidget, stopwatchWidget, timerSpan, timerWidget, worldClockWidget } from "./time";

// NOVA's backend as the dock's page sees it, faked: every call is noted, `handle` answers.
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

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const propsFor = (definition: DockWidgetDefinition, size: DockWidgetSize, change: { id?: string; preview?: boolean; config?: Record<string, unknown> } = {}) => {
  const widget: DockWidget = { id: change.id ?? `${definition.kind}-a-test`, kind: definition.kind, size, zone: "tail", index: 0, config: {} };
  return { widget, config: { ...definition.defaults, ...change.config }, setConfig: vi.fn(), size, vertical: false, preview: change.preview ?? true, keyboard: vi.fn(), closeCard: vi.fn() };
};

const MINUTE = 60_000;
const HOUR = 3_600_000;
const QUARTER = 900_000;

afterEach(() => {
  vi.useRealTimers();
  forgetWidgetData();
  native.calls = [];
  native.handle = () => null;
});

// ---------------------------------------------------------------------------
// Wetter
// ---------------------------------------------------------------------------

const hour = (atMs: number, change: Partial<HourlyWeather> = {}): HourlyWeather => ({ time: "", atMs, temperature: 10, weatherCode: 3, precipitationProbability: 0, precipitation: 0, isDay: true, ...change });
const forecastWith = (change: Partial<Forecast>): Forecast => ({ ...sampleForecast(0), hourly: [], minutely: [], utcOffsetSeconds: 0, ...change });

describe("the weather's hours", () => {
  it("start with the current hour and run 25 hours", () => {
    const now = 10 * HOUR + 20 * MINUTE;
    const hours = Array.from({ length: 30 }, (_, i) => hour((8 + i) * HOUR));
    const coming = upcomingHours(hours, now);
    expect(coming[0]!.atMs).toBe(10 * HOUR);
    expect(coming).toHaveLength(25);
    expect(upcomingHours(undefined, now)).toEqual([]);
  });

  it("tell the time the way the place tells it", () => {
    // 16:30 UTC is 17:30 in Berlin in winter.
    expect(placeClock(Date.UTC(2026, 11, 14, 16, 30), 3600)).toBe("17:30");
    expect(placeClock(Date.UTC(2026, 11, 14, 23, 45), 3600)).toBe("00:45");
  });

  it("know whether it rains in the next hour, from the quarter hours", () => {
    const now = Date.UTC(2026, 11, 14, 16, 5);
    const quarters = (mm: number[]) => mm.map((precipitation, i) => ({ time: "", atMs: Date.UTC(2026, 11, 14, 16, 15) + i * QUARTER, precipitation }));
    expect(rainOutlook(forecastWith({ minutely: quarters([0, 0, 0, 0, 0, 0.4]) }), now)).toMatchObject({ kind: "dry" });
    // The quarter that ends 17:15 begins within the hour: it counts.
    expect(rainOutlook(forecastWith({ minutely: quarters([0, 0, 0, 0, 0.4]) }), now)).toMatchObject({ kind: "starts", at: Date.UTC(2026, 11, 14, 17, 0) });
    const starts = rainOutlook(forecastWith({ minutely: quarters([0, 0, 0.3, 0.5]) }), now);
    expect(starts).toMatchObject({ kind: "starts", at: Date.UTC(2026, 11, 14, 16, 30) });
    expect(rainText(starts!, 3600, now)).toBe("Regen ab etwa 17:30 Uhr.");
    const stops = rainOutlook(forecastWith({ minutely: quarters([0.6, 0.2, 0, 0]) }), now);
    expect(stops).toMatchObject({ kind: "stops", at: Date.UTC(2026, 11, 14, 16, 30) });
    expect(rainText(stops!, 3600, now)).toBe("Der Regen hört gegen 17:30 Uhr auf.");
    expect(rainOutlook(forecastWith({ minutely: quarters([0.2, 0.2, 0.3, 0.1]) }), now)).toMatchObject({ kind: "ongoing" });
    // Rain that starts within ten minutes: "gleich".
    expect(rainText(rainOutlook(forecastWith({ minutely: quarters([0.4, 0.4, 0, 0]) }), now)!, 3600, now)).toBe("Der Regen hört gegen 17:30 Uhr auf.");
    expect(rainText({ kind: "starts", at: now + 5 * MINUTE, snow: false }, 3600, now)).toBe("Gleich fängt es an zu regnen.");
  });

  it("say snow when it snows, and fall back to the next hour's chance", () => {
    const now = Date.UTC(2026, 11, 14, 16, 5);
    const snowy = forecastWith({ hourly: [hour(Date.UTC(2026, 11, 14, 16)), hour(Date.UTC(2026, 11, 14, 17), { weatherCode: 73, precipitationProbability: 80 })] });
    const chance = rainOutlook(snowy, now);
    expect(chance).toEqual({ kind: "chance", probability: 80, snow: true });
    expect(rainText(chance!, 0, now)).toBe("Schnee in der nächsten Stunde: 80 % wahrscheinlich.");
    expect(rainOutlook(forecastWith({ hourly: [hour(Date.UTC(2026, 11, 14, 17), { precipitationProbability: 10 })] }), now)).toMatchObject({ kind: "dry" });
    expect(rainOutlook(forecastWith({}), now)).toBeNull();
  });

  it("draw a smooth curve that never swings past its values", () => {
    const points = [
      [0, 40],
      [10, 10],
      [20, 10],
      [30, 30],
    ] as const;
    const path = smoothPath(points);
    expect(path.startsWith("M0 40")).toBe(true);
    expect(path.match(/C/g)).toHaveLength(3);
    // Between two equal values the line stays flat: both control points at y 10.
    expect(path).toContain("C13.33 10 16.67 10 20 10");
    expect(smoothPath([])).toBe("");
    expect(smoothPath([[5, 5]])).toBe("M5 5");
  });

  it("colour temperatures from frost to heat", () => {
    const [frost, mild, heat] = [tempColor(-12), tempColor(12), tempColor(36)];
    expect(frost).toBe("rgb(196 181 253)");
    expect(heat).toBe("rgb(248 113 113)");
    expect(mild).toMatch(/^rgb\(\d+ \d+ \d+\)$/);
    expect(new Set([frost, mild, heat]).size).toBe(3);
  });
});

// ---------------------------------------------------------------------------
// Mini-Player
// ---------------------------------------------------------------------------

const TRACK: MediaState = {
  sourceAppId: "Spotify.exe",
  title: "Testlied",
  artist: "Testband",
  album: "",
  status: "paused",
  canPlayPause: true,
  canNext: true,
  canPrevious: true,
  canSeek: true,
  positionMs: 30_000,
  durationMs: 200_000,
  sampledAtMs: 1_000,
  artworkKey: null,
};

describe("the mini-player", () => {
  it("runs the position on only while it plays, never past the end", () => {
    expect(playedAt(TRACK, 9_000)).toBe(30_000);
    expect(playedAt({ ...TRACK, status: "playing" }, 9_000)).toBe(38_000);
    expect(playedAt({ ...TRACK, status: "playing" }, 999_000)).toBe(200_000);
    expect(playedAt(null, 1)).toBeNull();
  });

  it("names the mixer's programs and finds the one that plays", () => {
    expect(mixerName("system sounds")).toBe("Systemklänge");
    expect(mixerName("msedge")).toBe("Edge");
    expect(mixerName("obscureapp")).toBe("Obscureapp");
    expect(playsHere("spotify", "Spotify.exe")).toBe(true);
    expect(playsHere("chrome", "Chrome")).toBe(true);
    expect(playsHere("zunemusic", "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic")).toBe(true);
    expect(playsHere("discord", "Spotify.exe")).toBe(false);
    expect(playsHere("system sounds", "System")).toBe(false);
  });

  it("jumps where the bar is let go, but only where the player lets it", async () => {
    native.handle = (command) => (command === "media_state" ? TRACK : null);
    const Card = playerWidget.Card!;
    render(wrap(<Card {...propsFor(playerWidget, "l", { preview: false })} />));
    const bar = await screen.findByRole("slider", { name: "Position im Titel" });
    bar.getBoundingClientRect = () => ({ left: 0, width: 200, top: 0, height: 14, right: 200, bottom: 14, x: 0, y: 0, toJSON: () => ({}) });
    fireEvent.pointerDown(bar, { clientX: 150, button: 0 });
    fireEvent.pointerUp(bar, { clientX: 150 });
    await waitFor(() => expect(called("media_seek")).toEqual([{ command: "media_seek", args: { positionMs: 150_000 } }]));
    // Shown there at once, before the player reports it.
    expect(bar).toHaveAttribute("aria-valuenow", "150");
  });

  it("doesn't pretend to seek in a player that can't", async () => {
    native.handle = (command) => (command === "media_state" ? { ...TRACK, canSeek: false } : null);
    const Card = playerWidget.Card!;
    render(wrap(<Card {...propsFor(playerWidget, "l", { preview: false })} />));
    const bar = await screen.findByRole("slider", { name: "Position im Titel" });
    expect(bar).toHaveAttribute("aria-disabled", "true");
    fireEvent.pointerDown(bar, { clientX: 150, button: 0 });
    fireEvent.pointerUp(bar, { clientX: 150 });
    expect(called("media_seek")).toEqual([]);
  });

  it("sets a program's own volume and mutes it from the mixer", async () => {
    native.handle = (command) =>
      command === "media_state"
        ? TRACK
        : command === "media_mixer"
          ? [
              { name: "chrome", level: 0.5, muted: false },
              { name: "spotify", level: 1, muted: false },
            ]
          : null;
    const Card = playerWidget.Card!;
    render(wrap(<Card {...propsFor(playerWidget, "l", { preview: false })} />));
    fireEvent.click(await screen.findByRole("button", { name: "Lautstärke je Programm" }));
    const spotify = await screen.findByRole("slider", { name: "Lautstärke Spotify" });
    // The player that plays comes first.
    expect(screen.getAllByRole("listitem")[0]).toHaveTextContent("Spotify");
    fireEvent.change(spotify, { target: { value: "40" } });
    await waitFor(() => expect(called("media_mixer_set").at(-1)?.args).toEqual({ name: "spotify", level: 0.4 }));
    fireEvent.click(screen.getByRole("button", { name: "Chrome stumm" }));
    await waitFor(() => expect(called("media_mixer_set").at(-1)?.args).toEqual({ name: "chrome", muted: true }));
    expect(screen.getByRole("button", { name: "Chrome wieder laut" })).toBeInTheDocument();
  });

  it("asks for the song's text only when it is opened, and jumps to a line", async () => {
    native.handle = (command) =>
      command === "media_state"
        ? TRACK
        : command === "media_lyrics"
          ? [
              { atMs: 10_000, text: "Erste Zeile" },
              { atMs: 25_000, text: "Zweite Zeile" },
              { atMs: 40_000, text: "Dritte Zeile" },
            ]
          : null;
    const Card = playerWidget.Card!;
    render(wrap(<Card {...propsFor(playerWidget, "l", { preview: false })} />));
    await screen.findByText("Testlied");
    expect(called("media_lyrics")).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Songtext" }));
    const line = await screen.findByRole("button", { name: "Zweite Zeile" });
    expect(called("media_lyrics")[0]!.args).toEqual({ title: "Testlied", artist: "Testband", durationMs: 200_000 });
    // At 0:30 the second line is sung.
    expect(line).toHaveAttribute("data-current");
    fireEvent.click(screen.getByRole("button", { name: "Dritte Zeile" }));
    await waitFor(() => expect(called("media_seek").at(-1)?.args).toEqual({ positionMs: 40_000 }));
  });
});

// ---------------------------------------------------------------------------
// Prozessor, Arbeitsspeicher, Grafikkarte
// ---------------------------------------------------------------------------

describe("the programs that work hardest", () => {
  const processes = [
    { pid: 11, name: "chrome.exe", cpu: 3, memory: 500 },
    { pid: 12, name: "chrome.exe", cpu: 2, memory: 700 },
    { pid: 20, name: "Code.exe", cpu: 4, memory: 900 },
    { pid: 4, name: "System", cpu: 0.5, memory: 10 },
  ];

  it("are counted per program, not per process", () => {
    const programs = groupPrograms(processes);
    expect(programs.find((p) => p.name === "chrome")).toEqual({ name: "chrome", label: "Chrome", pids: [11, 12], cpu: 5, memory: 1200 });
    expect(topPrograms(programs, "cpu", 2).map((p) => p.name)).toEqual(["chrome", "code"]);
    expect(topPrograms(programs, "memory", 1).map((p) => p.name)).toEqual(["chrome"]);
  });

  it("never offer to end Windows, its shell or NOVA", () => {
    for (const name of ["csrss", "svchost", "explorer", "dwm", "lsass", "nova", "msedgewebview2", "system"]) expect(canEnd(name)).toBe(false);
    for (const name of ["chrome", "code", "spotify", "steam"]) expect(canEnd(name)).toBe(true);
  });

  it("say what ending did", () => {
    expect(endText("Chrome", { ended: 12, gone: 0, refused: 0, reason: null })).toEqual({ text: "Chrome ist beendet.", ok: true });
    expect(endText("Chrome", { ended: 0, gone: 3, refused: 0, reason: null }).text).toBe("Chrome war schon beendet.");
    expect(endText("Chrome", { ended: 2, gone: 0, refused: 1, reason: "denied" }).text).toBe("Chrome ist beendet – ein Teil lief weiter.");
    expect(endText("Spiel", { ended: 0, gone: 0, refused: 1, reason: "denied" }).text).toContain("Adminrechten");
    expect(endText("Dienst", { ended: 0, gone: 0, refused: 1, reason: "foreign" }).text).toContain("anderen Benutzer");
  });

  it("end a program only after asking, with what the list showed", async () => {
    native.handle = (command) =>
      command === "system_processes" ? { measuring: false, processes } : command === "dock_process_end" ? { ended: 2, gone: 0, refused: 0, reason: null } : command === "system_temperatures" ? [] : null;
    const Card = cpuWidget.Card!;
    render(wrap(<Card {...propsFor(cpuWidget, "s", { preview: false })} />));
    fireEvent.click(await screen.findByRole("button", { name: "Chrome beenden" }));
    expect(called("dock_process_end")).toEqual([]);
    const ask = screen.getByRole("alertdialog", { name: "Chrome beenden?" });
    expect(ask).toHaveTextContent("wirklich beenden?");
    fireEvent.click(within(ask).getByRole("button", { name: "Beenden" }));
    await waitFor(() => expect(called("dock_process_end")).toHaveLength(1));
    const args = called("dock_process_end")[0]!.args!;
    expect(args).toMatchObject({ pids: [11, 12], name: "chrome" });
    expect(args.seenAtMs).toBeTypeOf("number");
    expect(await screen.findByRole("status")).toHaveTextContent("Chrome ist beendet.");
    // Windows' own has no button at all.
    expect(screen.queryByRole("button", { name: "System beenden" })).toBeNull();
  });

  it("can be asked and left running", async () => {
    native.handle = (command) => (command === "system_processes" ? { measuring: false, processes } : command === "system_temperatures" ? [] : null);
    const Card = memoryWidget.Card!;
    render(wrap(<Card {...propsFor(memoryWidget, "s", { preview: false })} />));
    fireEvent.click(await screen.findByRole("button", { name: "VS Code beenden" }));
    fireEvent.click(screen.getByRole("button", { name: "Abbrechen" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(called("dock_process_end")).toEqual([]);
  });
});

describe("temperatures", () => {
  it("find the processor among Windows' sensors, and none where there is none", () => {
    const sensor = (label: string, celsius: number) => ({ label, celsius, maxCelsius: null, criticalCelsius: null });
    expect(cpuTemperature([sensor("GPU Hotspot", 80), sensor("CPU Package", 61), sensor("Core 0", 58)])).toBe(61);
    expect(cpuTemperature([sensor("ACPI\\ThermalZone\\TZ00_0", 44), sensor("NVMe", 50)])).toBe(44);
    expect(cpuTemperature([])).toBeNull();
    expect(cpuTemperature(undefined)).toBeNull();
    expect([heatColor(40), heatColor(75), heatColor(90)]).toEqual(["#4ade80", "#fbbf24", "#f87171"]);
  });

  it("show the graphics card's temperature and fan from its driver", async () => {
    native.handle = (command) => (command === "dock_gpu_sensors" ? [{ name: "AMD Radeon RX 6600", celsius: 61.5, fanRpm: 1210 }] : null);
    const Card = gpuWidget.Card!;
    render(wrap(<Card {...propsFor(gpuWidget, "s", { preview: false })} />));
    expect(await screen.findByText("1.210 U/min")).toBeInTheDocument();
    expect(screen.getAllByText("62 °C").length).toBeGreaterThan(0);
  });
});

// ---------------------------------------------------------------------------
// Netzwerk: Ping
// ---------------------------------------------------------------------------

describe("the ping", () => {
  it("feels like a game would", () => {
    expect(pingQuality(14)).toMatchObject({ label: "Super für Spiele", bars: 4 });
    expect(pingQuality(45).bars).toBe(3);
    expect(pingQuality(80).bars).toBe(2);
    expect(pingQuality(200)).toMatchObject({ label: "Hoch", bars: 1 });
    expect(pingQuality(null)).toMatchObject({ label: "Keine Antwort", bars: 0 });
  });

  it("keeps a short history and knows jitter and loss", () => {
    let samples = addPing([], { at: 0, ms: 10 });
    samples = addPing(samples, { at: 500, ms: 99 });
    expect(samples).toHaveLength(1);
    for (let i = 1; i <= 50; i++) samples = addPing(samples, { at: i * 2000, ms: i % 10 === 0 ? null : 20 + (i % 2) * 4 });
    expect(samples).toHaveLength(40);
    const stats = pingStats(samples.slice(-10));
    expect(stats.loss).toBe(10);
    expect(stats.jitter).toBe(4);
    expect(pingStats([])).toEqual({ jitter: null, loss: 0, average: null });
  });

  it("is measured in the card and can go into the tile", async () => {
    native.handle = (command) => (command === "dock_ping" ? { bestMs: 14.2, hosts: [{ name: "Cloudflare", address: "1.1.1.1", ms: 14.2 }], atMs: Date.now() } : null);
    const Card = networkWidget.Card!;
    const props = propsFor(networkWidget, "m", { preview: false });
    render(wrap(<Card {...props} />));
    expect(await screen.findByText("14 ms")).toBeInTheDocument();
    expect(screen.getByText("Super für Spiele")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("radio", { name: "Ping" }));
    expect(props.setConfig).toHaveBeenCalledWith({ show: "ping" });
  });
});

// ---------------------------------------------------------------------------
// Zeit: Fokus and Timer
// ---------------------------------------------------------------------------

describe("focus statistics", () => {
  it("count rounds and minutes per day and keep five weeks", () => {
    let log = creditFocus(undefined, "2026-12-14", 25 * MINUTE, true);
    log = creditFocus(log, "2026-12-14", 10 * MINUTE, false);
    expect(log["2026-12-14"]).toEqual({ rounds: 1, ms: 35 * MINUTE });
    expect(creditFocus(log, "2026-12-14", 0, false)).toEqual(log);
    for (let d = 1; d <= 40; d++) log = creditFocus(log, `2027-01-${String(d).padStart(2, "0")}`, MINUTE, false);
    expect(Object.keys(log)).toHaveLength(35);
    expect(log["2026-12-14"]).toBeUndefined();
  });

  it("add up today and the week from Monday", () => {
    const thursday = new Date(2026, 11, 17, 15);
    const log = {
      "2026-12-13": { rounds: 9, ms: 999 * MINUTE }, // Sunday before: last week
      "2026-12-14": { rounds: 2, ms: 50 * MINUTE },
      "2026-12-17": { rounds: 1, ms: 30 * MINUTE },
    };
    const stats = focusStats(log, thursday);
    expect(stats.today).toEqual({ rounds: 1, ms: 30 * MINUTE });
    expect(stats.week).toEqual({ rounds: 3, ms: 80 * MINUTE });
    expect(stats.days.map((d) => d.label)).toEqual(["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]);
    expect(stats.days.find((d) => d.today)?.key).toBe("2026-12-17");
    expect([focusTime(0), focusTime(25 * MINUTE), focusTime(75 * MINUTE), focusTime(120 * MINUTE)]).toEqual(["0 Min.", "25 Min.", "1 Std. 15 Min.", "2 Std."]);
  });

  it("say what comes next when a phase is over", () => {
    const config = { focus: 25, pause: 5, long: 15, rounds: 4 };
    expect(focusMessage("focus", 2, config)).toBe("Runde 2 geschafft – jetzt 5 Minuten Pause.");
    expect(focusMessage("focus", 4, config)).toBe("Alle 4 Runden geschafft! Gönn dir 15 Minuten lange Pause.");
    expect(focusMessage("pause", 2, config)).toBe("Pause vorbei – auf in Runde 3.");
    expect(focusMessage("long", 1, config)).toContain("Lange Pause vorbei");
    expect([timerSpan(45_000), timerSpan(MINUTE), timerSpan(5 * MINUTE), timerSpan(90 * MINUTE), timerSpan(90_000)]).toEqual(["45 Sekunden", "1 Minute", "5 Minuten", "1 Std. 30 Min.", "1:30"]);
  });
});

describe("timer and focus at their end", () => {
  it("the timer says so once, with a badge and a message", async () => {
    const ended = Date.now() - 2_000;
    native.handle = (command, args) => (command === "dock_widget_data" && args?.value === null ? JSON.stringify({ endsAt: ended, left: null, total: 5 * MINUTE, ringing: false }) : null);
    const Tile = timerWidget.Tile;
    const view = render(wrap(<Tile {...propsFor(timerWidget, "m", { id: "timer-end", preview: false })} />));
    await waitFor(() => expect(called("dock_alert")).toHaveLength(1));
    expect(called("dock_alert")[0]!.args).toEqual({ title: "Timer abgelaufen", text: "Dein Timer über 5 Minuten ist abgelaufen." });
    expect(await screen.findByText("Fertig")).toBeInTheDocument();
    view.rerender(wrap(<Tile {...propsFor(timerWidget, "m", { id: "timer-end", preview: false })} />));
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    expect(called("dock_alert")).toHaveLength(1);
  });

  it("a finished round of focus is counted for today and announced once", async () => {
    const ended = Date.now() - 1_000;
    native.handle = (command, args) => (command === "dock_widget_data" && args?.value === null ? JSON.stringify({ phase: "focus", endsAt: ended, left: null, round: 2, ringing: false }) : null);
    const Tile = focusWidget.Tile;
    render(wrap(<Tile {...propsFor(focusWidget, "m", { id: "focus-end", preview: false })} />));
    await waitFor(() => expect(called("dock_alert")).toHaveLength(1));
    expect(called("dock_alert")[0]!.args).toEqual({ title: "Fokus geschafft", text: "Runde 2 geschafft – jetzt 5 Minuten Pause." });
    const saved = called("dock_widget_data").filter((c) => c.args?.value !== null);
    const data = JSON.parse(String(saved.at(-1)!.args!.value));
    expect(data).toMatchObject({ phase: "pause", endsAt: null, ringing: true, round: 2 });
    expect(data.log[todayKey(new Date(ended))]).toEqual({ rounds: 1, ms: 25 * MINUTE });
  });

  it("a picture never says anything", async () => {
    const ended = Date.now() - 2_000;
    native.handle = (command, args) => (command === "dock_widget_data" && args?.value === null ? JSON.stringify({ endsAt: ended, left: null, total: MINUTE, ringing: false }) : null);
    const Tile = timerWidget.Tile;
    render(wrap(<Tile {...propsFor(timerWidget, "m", { id: "timer-picture", preview: true })} />));
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    expect(called("dock_alert")).toEqual([]);
  });
});

// ---------------------------------------------------------------------------
// Every changed widget, as a picture (the gallery): drawn, and it calls nothing with side effects
// ---------------------------------------------------------------------------

describe("pictures of the improved widgets", () => {
  const ALL: readonly DockWidgetDefinition[] = [playerWidget, weatherWidget, skyWidget, cpuWidget, memoryWidget, gpuWidget, networkWidget, drivesWidget, focusWidget, timerWidget, stopwatchWidget, worldClockWidget, calendarWidget, countdownWidget];
  const SIDE_EFFECTS = ["media_seek", "media_mixer_set", "media_control", "media_lyrics", "dock_process_end", "dock_ping", "dock_alert", "dock_gpu_sensors"];

  it("draw every tile and card", () => {
    for (const definition of ALL) {
      for (const size of definition.sizes) {
        const { unmount } = render(wrap(<definition.Tile {...propsFor(definition, size)} />));
        unmount();
      }
      if (definition.Card) {
        const { unmount } = render(wrap(<definition.Card {...propsFor(definition, definition.defaultSize)} />));
        unmount();
      }
    }
    expect(native.calls.filter((c) => SIDE_EFFECTS.includes(c.command) || (c.command === "dock_widget_data" && c.args?.value !== null))).toEqual([]);
  });

  it("show sample weather, hours and rain instead of an empty card", () => {
    const Card = weatherWidget.Card!;
    render(wrap(<Card {...propsFor(weatherWidget, "m")} />));
    expect(screen.getByText("Nächste 24 Stunden")).toBeInTheDocument();
    expect(screen.getByText("Jetzt")).toBeInTheDocument();
    expect(screen.getAllByRole("listitem")).toHaveLength(7);
  });

  it("show the ping in the tile when asked", () => {
    const { container } = render(wrap(<networkWidget.Tile {...propsFor(networkWidget, "m", { config: { show: "ping" } })} />));
    expect(container).toHaveTextContent("16 ms");
    expect(container).toHaveTextContent("Super für Spiele");
  });

  it("switch the player's card to the song's text and the mixer", () => {
    const Card = playerWidget.Card!;
    render(wrap(<Card {...propsFor(playerWidget, "l")} />));
    expect(screen.getByText("Sommernacht")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Songtext" }));
    expect(screen.getByText("Zeile zwei, gleich dran")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Lautstärke je Programm" }));
    expect(screen.getByRole("slider", { name: "Lautstärke Spotify" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Discord wieder laut" }));
    expect(screen.getByRole("button", { name: "Discord stumm" })).toBeInTheDocument();
    expect(called("media_mixer_set")).toEqual([]);
  });

  it("show the focus week in its card", () => {
    const Card = focusWidget.Card!;
    render(wrap(<Card {...propsFor(focusWidget, "m")} />));
    expect(screen.getByText("Diese Woche")).toBeInTheDocument();
    expect(screen.getByRole("img", { name: /Fokus diese Woche/ })).toBeInTheDocument();
  });
});
