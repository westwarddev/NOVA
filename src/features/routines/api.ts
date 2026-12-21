import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { clockTime } from "@/features/productivity/model";
import { callNative, isDesktop } from "@/lib/native";

/** Mirrors `Automation` in src-tauri/src/agent/auto.rs. */
export interface Step {
  tool: string;
  input: Record<string, unknown> | null;
}

export interface Routine {
  id: string;
  name: string;
  steps: Step[];
  prompt: string | null;
  /** HH:MM, when it runs by itself; null: only when asked. */
  time: string | null;
  /** Weekdays it runs on, 0 = Sunday; empty: every day. */
  days: number[];
  /** Switched off it stays in the list and only runs when the user starts it. Missing means on. */
  enabled?: boolean;
  /** Runs once after each signing in to Windows, so long after it. */
  onStart?: boolean;
  delaySeconds?: number;
}

export type Condition =
  | { type: "gameReady" | "gameUpdate"; game: string }
  | { type: "cpuAbove" | "memoryAbove"; percent: number }
  | { type: "temperatureAbove"; celsius: number }
  | { type: "diskBelow"; gigabytes: number }
  | { type: "programStarts" | "programEnds"; program: string }
  | { type: "downloadsDone" }
  | { type: "newVideo"; channel: string }
  | { type: "aiCheck"; question: string; callsLeft: number };

export interface Watcher {
  id: string;
  say: string;
  condition: Condition;
  repeat: boolean;
  routine: string | null;
}

export interface Automation {
  routines: Routine[];
  watchers: Watcher[];
}

export const AUTOMATION_KEY = ["automation"] as const;
const CHANGED_EVENT = "automation://changed";

/** NOVA's routines and what it keeps an eye on; fresh again whenever NOVA saves one (from a conversation in another window). */
export function useAutomation() {
  const client = useQueryClient();
  useEffect(() => {
    if (!isDesktop()) return;
    const stop = listen(CHANGED_EVENT, () => {
      void client.invalidateQueries({ queryKey: AUTOMATION_KEY });
    });
    return () => void stop.then((unlisten) => unlisten());
  }, [client]);
  return useQuery({ queryKey: AUTOMATION_KEY, queryFn: () => callNative<Automation>("automation_list") });
}

export const runRoutine = (id: string) => callNative<void>("automation_run", { id });

/** An event that starts a routine: one that is saved already (its id), or a new one. */
export interface EventDraft {
  id?: string;
  what?: "game_ready" | "game_update" | "cpu_above" | "memory_above" | "temperature_above" | "disk_below" | "program_starts" | "program_ends" | "downloads_done" | "new_video";
  target?: string;
  value?: number;
}

/** What the editor hands over; mirrors `Draft` in agent/auto.rs. */
export interface RoutineDraft {
  id?: string;
  name: string;
  steps: Step[];
  prompt: string | null;
  time: string | null;
  days: number[];
  enabled: boolean;
  onStart: boolean;
  delaySeconds: number;
  events: EventDraft[];
}

/** Saves it under its id; returns the id. The Rust side checks everything and says what is missing. */
export const saveRoutine = (draft: RoutineDraft) => callNative<string>("automation_save_routine", { draft });
export const setRoutineEnabled = (id: string, enabled: boolean) => callNative<void>("automation_set_enabled", { id, enabled });
export const deleteRoutine = (id: string) => callNative<void>("automation_delete_routine", { id });
export const deleteWatcher = (id: string) => callNative<void>("automation_delete_watcher", { id });

export interface TestedStep {
  tool: string;
  ok: boolean;
  text: string;
}

/** Really does every step once, without saving. */
export const testRoutine = (draft: RoutineDraft) => callNative<TestedStep[]>("automation_test", { draft });

const WEEKDAYS = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"];

/** When a routine runs, in a few German words: "Täglich um 08:00", "Werktags um 07:30", "Nach dem PC-Start", "Auf Zuruf". */
export function routineWhen(routine: Pick<Routine, "time" | "days" | "enabled" | "onStart">, use24Hour: boolean): string {
  if (routine.enabled === false) return "Ausgeschaltet";
  const clock = clockWords(routine, use24Hour);
  if (routine.onStart) return clock ? `${clock} und nach dem PC-Start` : "Nach dem PC-Start";
  return clock ?? "Auf Zuruf";
}

function clockWords(routine: Pick<Routine, "time" | "days">, use24Hour: boolean): string | null {
  if (!routine.time) return null;
  const time = clockTime(routine.time, use24Hour, "de-DE");
  const days = [...new Set(routine.days)].filter((day) => day >= 0 && day <= 6);
  if (days.length === 0 || days.length === 7) return `Täglich um ${time}`;
  const which = [...days].sort((a, b) => a - b).join(",");
  if (which === "1,2,3,4,5") return `Werktags um ${time}`;
  if (which === "0,6") return `Am Wochenende um ${time}`;
  // Monday first, the way German calendars count.
  const ordered = days.sort((a, b) => ((a + 6) % 7) - ((b + 6) % 7));
  return `${ordered.map((day) => WEEKDAYS[day]).join(", ")} um ${time}`;
}

/** The next moment a routine runs by itself, from `now` on; null when it only runs when asked. */
export function nextRun(routine: Pick<Routine, "time" | "days" | "enabled">, now: Date): Date | null {
  if (!routine.time || routine.enabled === false) return null;
  const [hours, minutes] = routine.time.split(":").map(Number);
  if (!Number.isFinite(hours) || !Number.isFinite(minutes)) return null;
  const days = routine.days.length === 0 ? [0, 1, 2, 3, 4, 5, 6] : routine.days;
  for (let ahead = 0; ahead <= 7; ahead++) {
    const candidate = new Date(now.getFullYear(), now.getMonth(), now.getDate() + ahead, hours, minutes);
    if (candidate.getTime() > now.getTime() && days.includes(candidate.getDay())) return candidate;
  }
  return null;
}

/** The routine that runs next by itself, and when; null when none is scheduled. */
export function upcoming(routines: readonly Routine[], now: Date): { routine: Routine; at: Date } | null {
  let soonest: { routine: Routine; at: Date } | null = null;
  for (const routine of routines) {
    const at = nextRun(routine, now);
    if (at && (!soonest || at.getTime() < soonest.at.getTime())) soonest = { routine, at };
  }
  return soonest;
}

/** "heute um 08:00", "morgen um 07:30", "Fr um 18:00". */
export function relativeRun(at: Date, now: Date, use24Hour: boolean): string {
  const time = clockTime(`${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`, use24Hour, "de-DE");
  const startOf = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  const days = Math.round((startOf(at) - startOf(now)) / 86_400_000);
  if (days === 0) return `heute um ${time}`;
  if (days === 1) return `morgen um ${time}`;
  return `${WEEKDAYS[at.getDay()]} um ${time}`;
}
