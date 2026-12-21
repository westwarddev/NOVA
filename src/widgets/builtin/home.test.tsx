import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useNotifications } from "@/features/notifications/store";
import type { Task } from "@/features/productivity/model";
import { useProductivity } from "@/features/productivity/store";
import { nextRun, relativeRun, type Routine, routineWhen, upcoming } from "@/features/routines/api";
import { useMetricHistory } from "@/features/system/history";
import { formatBytesDe, formatFrequencyDe } from "@/lib/format";
import * as native from "@/lib/native";
import { NativeUnavailableError } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { renderWidget } from "@/test/render";
import { todayEntries } from "./CalendarWidget";
import { stepsText } from "./RoutinesWidget";
import { sparkPath, windowsDrive } from "./SystemOverviewWidget";

const GB = 1024 ** 3;

const SNAPSHOT = { timestampMs: 1_793_000_000_000, cpuUsage: 37.4, cpuPerCore: [], cpuFrequencyMhz: 3600, memoryUsed: 17.2 * GB, memoryTotal: 32 * GB, swapUsed: 0, swapTotal: 0, uptimeSeconds: 7200, gpus: [], network: null };
const INFO = { osName: "Windows 11", osVersion: "26200", kernelVersion: null, hostName: "PC", arch: "x86_64", cpuBrand: "AMD Ryzen 7", physicalCores: 8, logicalCores: 16, totalMemory: 32 * GB, userName: null };
const VOLUMES = [
  { name: "Daten", mountPoint: "D:\\", fileSystem: "NTFS", totalBytes: 2000 * GB, availableBytes: 1000 * GB, kind: "hdd", removable: false },
  { name: "", mountPoint: "C:\\", fileSystem: "NTFS", totalBytes: 930 * GB, availableBytes: 574 * GB, kind: "ssd", removable: false },
];

function answer(responses: Record<string, unknown>) {
  return vi.spyOn(native, "callNative").mockImplementation(async (command: string) => {
    if (command in responses) return responses[command];
    throw new Error(`unexpected command ${command}`);
  });
}

const routine = (overrides: Partial<Routine>): Routine => ({ id: "r", name: "Routine", steps: [], prompt: null, time: null, days: [], ...overrides });

describe("German numbers", () => {
  it("drop empty decimals and use a comma", () => {
    expect(formatBytesDe(17.2 * GB)).toBe("17,2 GB");
    expect(formatBytesDe(32 * GB)).toBe("32 GB");
    expect(formatFrequencyDe(3600)).toBe("3,6 GHz");
    expect(formatFrequencyDe(3000)).toBe("3 GHz");
    expect(formatFrequencyDe(800)).toBe("800 MHz");
  });
});

describe("Systemübersicht", () => {
  beforeEach(() => useMetricHistory.getState().clear());
  afterEach(() => vi.restoreAllMocks());

  it("shows processor, memory and the Windows drive in German words", async () => {
    answer({ system_snapshot: SNAPSHOT, system_info: INFO, storage_volumes: VOLUMES });
    renderWidget("system-overview");

    expect(await screen.findByRole("meter", { name: "Prozessor: 37 Prozent" })).toBeInTheDocument();
    expect(screen.getByRole("meter", { name: "Arbeitsspeicher: 54 Prozent" })).toBeInTheDocument();
    expect(await screen.findByText("8 Kerne · 3,6 GHz")).toBeInTheDocument();
    expect(screen.getByText("17,2 GB von 32 GB")).toBeInTheDocument();
    // C: is the Windows drive, even when another one comes first.
    expect(await screen.findByText("356 GB von 930 GB")).toBeInTheDocument();
  });

  it("explains itself in a browser", async () => {
    vi.spyOn(native, "callNative").mockRejectedValue(new NativeUnavailableError("system_snapshot"));
    renderWidget("system-overview");
    expect(await screen.findByText("Braucht die Desktop-App")).toBeInTheDocument();
  });

  it("finds the Windows drive and draws a line only from two values on", () => {
    expect(windowsDrive(VOLUMES as never)?.mountPoint).toBe("C:\\");
    expect(windowsDrive([{ ...VOLUMES[0]!, removable: true }] as never)).toBeNull();
    expect(sparkPath([50], 100, 20)).toBeNull();
    expect(sparkPath([0, 100], 100, 20)).toBe("M0.0,20.0 L100.0,0.0");
    expect(sparkPath([-5, 150], 100, 20)).toBe("M0.0,20.0 L100.0,0.0");
  });
});

describe("Routinen", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    // Thursday, 15 January 2026, 07:00.
    vi.setSystemTime(new Date(2026, 0, 15, 7, 0));
    useNotifications.setState({ items: [], toasts: [] });
    useUi.setState({ route: "home" });
    useSettings.setState({ use24HourClock: true });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  const AUTOMATION = {
    routines: [
      routine({ id: "morning", name: "Morgenroutine", time: "08:00", steps: [{ tool: "open_app", input: { name: "Spotify" } }, { tool: "wait", input: { seconds: 5 } }] }),
      routine({ id: "gaming", name: "Gaming-Modus", steps: [{ tool: "start_game", input: { name: "Fortnite" } }] }),
    ],
    watchers: [
      { id: "w1", say: "Fertig", condition: { type: "downloadsDone" }, repeat: false, routine: null },
      { id: "w2", say: "Heiß", condition: { type: "cpuAbove", percent: 90 }, repeat: true, routine: null },
    ],
  };

  it("shows the real routines, the next one first, and starts one on a click", async () => {
    const calls = answer({ automation_list: AUTOMATION, automation_run: null });
    renderWidget("routines");

    expect(await screen.findByText("Täglich um 08:00 · 2 Schritte")).toBeInTheDocument();
    expect(screen.getByText("Auf Zuruf · 1 Schritt")).toBeInTheDocument();
    expect(screen.getByText(/Als Nächstes:/).textContent).toBe("Als Nächstes: Morgenroutine, heute um 08:00");
    expect(screen.getByText("NOVA behält 2 Sachen für dich im Auge")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Gaming-Modus starten" }));
    await waitFor(() => expect(calls).toHaveBeenCalledWith("automation_run", { id: "gaming" }));
    await waitFor(() => expect(useNotifications.getState().items[0]).toMatchObject({ title: "„Gaming-Modus“ läuft", kind: "success" }));

    await userEvent.click(screen.getByRole("button", { name: "Alle Routinen" }));
    expect(useUi.getState().route).toBe("routines");
  });

  it("says how to make one when there is none", async () => {
    answer({ automation_list: { routines: [], watchers: [] } });
    renderWidget("routines");
    expect(await screen.findByText("Noch keine Routinen.")).toBeInTheDocument();
    expect(screen.queryByText(/Als Nächstes/)).not.toBeInTheDocument();
  });

  it("says when a routine runs, Monday first", () => {
    expect(routineWhen(routine({}), true)).toBe("Auf Zuruf");
    expect(routineWhen(routine({ time: "08:00" }), true)).toBe("Täglich um 08:00");
    expect(routineWhen(routine({ time: "08:00", days: [0, 1, 2, 3, 4, 5, 6] }), true)).toBe("Täglich um 08:00");
    expect(routineWhen(routine({ time: "14:30", days: [3, 0, 1] }), true)).toBe("Mo, Mi, So um 14:30");
    expect(routineWhen(routine({ time: "07:30", days: [5, 4, 3, 2, 1] }), true)).toBe("Werktags um 07:30");
    expect(routineWhen(routine({ time: "10:00", days: [6, 0] }), true)).toBe("Am Wochenende um 10:00");
    expect(stepsText(routine({}))).toBe("Ohne Schritte");
    expect(stepsText(routine({ prompt: "Sag das Wetter" }))).toBe("Auftrag an NOVA");
  });

  it("knows when a routine runs next", () => {
    const now = new Date(2026, 0, 15, 9, 0); // Thursday
    expect(nextRun(routine({}), now)).toBeNull();
    // Today's 08:00 is past: tomorrow.
    expect(nextRun(routine({ time: "08:00" }), now)).toEqual(new Date(2026, 0, 16, 8, 0));
    // Mondays only: next Monday.
    expect(nextRun(routine({ time: "08:00", days: [1] }), now)).toEqual(new Date(2026, 0, 19, 8, 0));
    const soonest = upcoming([routine({ id: "a", time: "20:00" }), routine({ id: "b", time: "10:00" }), routine({ id: "c" })], now);
    expect(soonest?.routine.id).toBe("b");
    expect(relativeRun(new Date(2026, 0, 15, 10, 0), now, true)).toBe("heute um 10:00");
    expect(relativeRun(new Date(2026, 0, 16, 8, 0), now, true)).toBe("morgen um 08:00");
    expect(relativeRun(new Date(2026, 0, 19, 8, 0), now, true)).toBe("Mo um 08:00");
  });
});

describe("Kalender mit Heute", () => {
  const task = (overrides: Partial<Task>): Task => ({ id: "t", title: "Aufgabe", notes: "", projectId: null, priority: 0, dueDate: null, dueTime: null, remind: false, completedAt: null, createdAt: 1, updatedAt: 1, ...overrides });
  const NOW = new Date(2026, 0, 15, 12, 0);
  const TASKS = [
    task({ id: "later", title: "Morgen erledigen", dueDate: "2026-01-16" }),
    task({ id: "today", title: "Paket abholen", dueDate: "2026-01-15" }),
    task({ id: "timed", title: "Zahnarzt", dueDate: "2026-01-15", dueTime: "16:30" }),
    task({ id: "late", title: "Rechnung zahlen", dueDate: "2026-01-14" }),
    task({ id: "done", title: "Erledigt", dueDate: "2026-01-15", completedAt: 5 }),
  ];

  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
    useUi.setState({ route: "home" });
    useSettings.setState({ use24HourClock: true });
  });
  afterEach(() => vi.useRealTimers());

  it("lists what is overdue first, then today's, and nothing else", () => {
    expect(todayEntries(TASKS, NOW).map((entry) => [entry.task.id, entry.late])).toEqual([
      ["late", true],
      ["timed", false],
      ["today", false],
    ]);
  });

  it("shows today's tasks under the month, from NOVA's own tasks", async () => {
    useProductivity.setState({ status: "ready", tasks: TASKS });
    renderWidget("calendar");

    const list = screen.getByRole("region", { name: "Heute" });
    expect(within(list).getByText("Rechnung zahlen")).toBeInTheDocument();
    expect(within(list).getByText("überfällig")).toBeInTheDocument();
    expect(within(list).getByText("16:30")).toBeInTheDocument();
    expect(within(list).getByText("Paket abholen")).toBeInTheDocument();
    expect(within(list).queryByText("Morgen erledigen")).not.toBeInTheDocument();
    expect(within(list).queryByText("Erledigt")).not.toBeInTheDocument();

    await userEvent.click(within(list).getByRole("button", { name: "Alle Aufgaben" }));
    expect(useUi.getState().route).toBe("productivity");
  });

  it("says so when nothing is planned, and can be switched off", () => {
    useProductivity.setState({ status: "ready", tasks: [] });
    const { unmount } = renderWidget("calendar");
    expect(screen.getByText("Heute ist nichts geplant.")).toBeInTheDocument();
    unmount();

    renderWidget("calendar", { showToday: false });
    expect(screen.queryByRole("region", { name: "Heute" })).not.toBeInTheDocument();
  });
});

describe("Begrüßung", () => {
  beforeEach(() => {
    vi.spyOn(native, "callNative").mockRejectedValue(new NativeUnavailableError("system_snapshot"));
    useUi.setState({ route: "home", paletteOpen: false });
  });
  afterEach(() => vi.restoreAllMocks());

  it("asks what you want to do and offers only what NOVA really does", async () => {
    renderWidget("welcome");
    expect(screen.getByText("NOVA ist bereit. Was möchtest du heute tun?")).toBeInTheDocument();
    const actions = screen.getByRole("navigation", { name: "Schnellzugriff" });
    expect(within(actions).getAllByRole("button").map((button) => button.getAttribute("aria-label") ?? button.textContent)).toEqual(["Routinen", "Aufräumen", "System ansehen", "Mehr Befehle"]);

    await userEvent.click(within(actions).getByRole("button", { name: "Aufräumen" }));
    expect(useUi.getState().route).toBe("cleanup");
    await userEvent.click(within(actions).getByRole("button", { name: "Mehr Befehle" }));
    expect(useUi.getState().paletteOpen).toBe(true);
  });

  it("leaves the actions out when switched off", () => {
    renderWidget("welcome", { showActions: false });
    expect(screen.queryByRole("navigation", { name: "Schnellzugriff" })).not.toBeInTheDocument();
  });
});
