import { describe, expect, it } from "vitest";
import { clockTime, relativeDueLabel } from "@/features/productivity/model";
import { nextRun, routineWhen } from "./api";
import { careText, conditionText, eventText, missingField, STEP_KINDS, stepText, tidyInput } from "./words";

describe("the words of Routinen", () => {
  it("says steps in a few words", () => {
    expect(stepText({ tool: "open_app", input: { name: "Discord" } })).toBe("Discord öffnen");
    expect(stepText({ tool: "app_volume", input: { action: "set", program: "discord", level: 30 } })).toBe("discord auf 30 %");
    expect(stepText({ tool: "open_website", input: { url: "https://www.example.com/" } })).toBe("example.com öffnen");
    expect(stepText({ tool: "timer", input: { action: "set", seconds: 600, label: "Pause" } })).toBe("Timer 10 Min. (Pause)");
    expect(stepText({ tool: "power", input: { action: "shutdown", in_minutes: 5 } })).toBe("PC herunterfahren in 5 Min.");
    expect(stepText({ tool: "window_action", input: { window: "Discord", action: "move_to_display", display: 2 } })).toBe("Discord auf Bildschirm 2");
    expect(stepText({ tool: "something_new", input: null })).toBe("something_new");
  });

  it("says what a watcher waits for, saved or not", () => {
    expect(conditionText({ type: "gameReady", game: "Fortnite" })).toBe("Fortnite ist fertig geladen");
    expect(conditionText({ type: "cpuAbove", percent: 90 })).toContain("90 %");
    expect(conditionText({ type: "downloadsDone" })).toContain("Downloads");
    expect(conditionText({ type: "newVideo", channel: "MrBeast" })).toContain("MrBeast");
    expect(eventText({ what: "program_starts", target: "discord" })).toBe("discord startet");
    expect(eventText({ what: "disk_below", value: 20 })).toBe("Der Speicher wird knapp: weniger als 20 GB frei");
  });

  it("says when a routine runs, on the user's clock", () => {
    expect(routineWhen({ time: null, days: [] }, true)).toBe("Auf Zuruf");
    expect(routineWhen({ time: "08:00", days: [] }, true)).toBe("Täglich um 08:00");
    expect(routineWhen({ time: "07:30", days: [1, 2, 3, 4, 5] }, true)).toBe("Werktags um 07:30");
    expect(routineWhen({ time: null, days: [], onStart: true }, true)).toBe("Nach dem PC-Start");
    expect(routineWhen({ time: "08:00", days: [], onStart: true }, true)).toBe("Täglich um 08:00 und nach dem PC-Start");
    expect(routineWhen({ time: "08:00", days: [], enabled: false }, true)).toBe("Ausgeschaltet");
    expect(nextRun({ time: "08:00", days: [], enabled: false }, new Date(2026, 0, 1))).toBeNull();
  });

  it("knows what a step still needs, and keeps only what it shows", () => {
    expect(missingField({ tool: "open_app", input: { name: " " } })?.label).toBe("Programm");
    expect(missingField({ tool: "app_volume", input: { action: "mute", program: "discord" } })).toBeNull();
    expect(missingField({ tool: "youtube", input: { action: "play", channel: "MrBeast" } })).toBeNull();
    expect(tidyInput("app_volume", { action: "mute", program: "discord", level: 30 })).toEqual({ action: "mute", program: "discord" });
    expect(tidyInput("timer", { action: "set", seconds: 60, label: "" })).toEqual({ action: "set", seconds: 60 });
    // A new step of each kind only lacks what the user has to say themselves.
    for (const [tool, kind] of Object.entries(STEP_KINDS)) {
      const missing = missingField({ tool, input: kind.fresh });
      expect(missing === null || missing.kind === "text", tool).toBe(true);
    }
  });

  it("warns before the PC goes off", () => {
    expect(careText([{ tool: "power", input: { action: "restart" } }])).toContain("neu gestartet");
    expect(careText([{ tool: "power", input: { action: "lock" } }, { tool: "open_app", input: { name: "x" } }])).toBeNull();
  });
});

describe("the 24-hour setting", () => {
  it("shows task times as the user's clock does", () => {
    expect(clockTime("14:30", true, "en-US")).toBe("14:30");
    expect(clockTime("14:30", false, "en-US")).toMatch(/^2:30\sPM$/);
    expect(clockTime("00:05", false, "en-US")).toMatch(/^12:05\sAM$/);
    const now = new Date(2026, 10, 7, 9, 0);
    expect(relativeDueLabel({ dueDate: "2026-11-07", dueTime: "14:30" }, now, "en-US", false)).toMatch(/^Heute 2:30\sPM$/);
    expect(relativeDueLabel({ dueDate: "2026-11-07", dueTime: "14:30" }, now, "en-US")).toBe("Heute 14:30");
  });
});
