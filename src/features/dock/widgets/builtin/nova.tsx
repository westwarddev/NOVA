import { type QueryClient, useQuery, useQueryClient } from "@tanstack/react-query";
import { emit, emitTo, listen } from "@tauri-apps/api/event";
import { ArrowUp, Check, ExternalLink, LoaderCircle, MessageCircleQuestion, Play, Square, Star, Volume2, X } from "lucide-react";
import { RoutineIcon } from "@/components/icons";
import { useEffect, useMemo, useRef, useState } from "react";
import { create } from "zustand";
import markUrl from "@/assets/nova-mark.png";
import { ENGINE_LABEL, ISLAND_ASSISTANT_EVENTS, type IslandAssistant, type IslandCommand } from "@/features/island/assistant";
import type { AssistantState } from "@/features/nova-assistant/types";
import { addDays, groupTasks, isOverdue, type Note, type Project, type Task, toISODate } from "@/features/productivity/model";
import { type Automation, nextRun, type Routine, relativeRun, routineWhen, type Step, upcoming } from "@/features/routines/api";
import { callNative, isDesktop } from "@/lib/native";
import { Btn, CardHead, TileBox } from "../kit";
import { alertWidget, useNow, useWidgetData, widgetHost } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./nova.css";

// ===========================================================================
// NOVA's tasks and notes ("Aufgaben & Notizen"), as the dock's To-dos, Notizzettel and Kalender
// see them: read with NOVA's own commands, again every minute, when a card opens and whenever
// NOVA (its AI) changed something; written straight into NOVA's store.
// ===========================================================================

/** Mirrors `ProductivityData` in src-tauri/src/storage/productivity.rs. */
export interface NovaData {
  projects: Project[];
  tasks: Task[];
  notes: Note[];
}

export const NOVA_DATA_KEY = ["dock", "nova", "productivity"] as const;
const PRODUCTIVITY_CHANGED = "productivity://changed";
const AUTOMATION_CHANGED = "automation://changed";
/** Reads a query again when NOVA says it changed (not when this very window said so: its name is sent along). */
function useChangedEvent(event: string, key: readonly unknown[], enabled: boolean) {
  const client = useQueryClient();
  useEffect(() => {
    if (!enabled || !isDesktop()) return;
    const stop = listen<unknown>(event, ({ payload }) => {
      if (payload !== widgetHost()) void client.invalidateQueries({ queryKey: key });
    });
    return () => void stop.then((unlisten) => unlisten()).catch(() => {});
    // `key` is a constant of this file.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client, enabled, event]);
}

/** NOVA's projects, tasks and notes. Reading has no side effects, so pictures read too. */
export function useNovaData(enabled = true, live = true) {
  useChangedEvent(PRODUCTIVITY_CHANGED, NOVA_DATA_KEY, enabled && live);
  return useQuery({
    queryKey: NOVA_DATA_KEY,
    queryFn: async () => {
      const data = await callNative<Partial<NovaData>>("productivity_load");
      return { projects: data.projects ?? [], tasks: data.tasks ?? [], notes: data.notes ?? [] } satisfies NovaData;
    },
    enabled: enabled && isDesktop(),
    refetchInterval: live ? 60_000 : false,
    staleTime: 10_000,
    retry: false,
  });
}

/** A card opened: what NOVA's main window changed meanwhile shows at once. */
export function useFreshOnOpen(preview: boolean, key: readonly unknown[] = NOVA_DATA_KEY) {
  const client = useQueryClient();
  useEffect(() => {
    if (!preview && isDesktop()) void client.invalidateQueries({ queryKey: key });
    // Once, when the card opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
}

function upsert<T extends { id: string }>(list: readonly T[], item: T): T[] {
  return list.some((x) => x.id === item.id) ? list.map((x) => (x.id === item.id ? item : x)) : [...list, item];
}

function patchData(client: QueryClient, change: (data: NovaData) => NovaData) {
  client.setQueryData<NovaData>(NOVA_DATA_KEY, (data) => (data ? change(data) : data));
}

/** NOVA's main window (and whoever else listens) reads the store again. */
function announce() {
  void emit(PRODUCTIVITY_CHANGED, widgetHost()).catch(() => {});
}

/** Shows a change at once, saves it, and keeps what NOVA saved (or reads afresh when it failed). */
async function write<T>(client: QueryClient, before: (data: NovaData) => NovaData, work: () => Promise<T>, after?: (data: NovaData, saved: T) => NovaData): Promise<T> {
  // A read under way would bring back the store from before this change (the very first read
  // isn't stopped: it would stay unanswered; it is simply read again afterwards).
  const had = client.getQueryData<NovaData>(NOVA_DATA_KEY) !== undefined;
  if (had) await client.cancelQueries({ queryKey: NOVA_DATA_KEY });
  patchData(client, before);
  try {
    const saved = await work();
    if (after) patchData(client, (data) => after(data, saved));
    if (!had) void client.invalidateQueries({ queryKey: NOVA_DATA_KEY });
    announce();
    return saved;
  } catch (error) {
    void client.invalidateQueries({ queryKey: NOVA_DATA_KEY });
    throw error;
  }
}

export function saveNovaTask(client: QueryClient, task: Task): Promise<Task> {
  return write(
    client,
    (data) => ({ ...data, tasks: upsert(data.tasks, task) }),
    () => callNative<Task>("task_save", { task }),
    (data, saved) => ({ ...data, tasks: upsert(data.tasks, saved) }),
  );
}

export function deleteNovaTask(client: QueryClient, id: string): Promise<void> {
  return write(
    client,
    (data) => ({ ...data, tasks: data.tasks.filter((t) => t.id !== id) }),
    () => callNative<void>("productivity_delete", { entity: "task", id }),
  );
}

export function saveNovaNote(client: QueryClient, note: Note): Promise<Note> {
  return write(
    client,
    (data) => ({ ...data, notes: upsert(data.notes, note) }),
    () => callNative<Note>("note_save", { note }),
    (data, saved) => ({ ...data, notes: upsert(data.notes, saved) }),
  );
}

/** A new task as NOVA keeps it (NOVA sets the real times when it saves it). */
export function newNovaTask(title: string, dueDate: string | null = null, at = Date.now()): Task {
  return { id: crypto.randomUUID(), title: title.trim().slice(0, 200), notes: "", projectId: null, priority: 0, dueDate, dueTime: null, remind: false, completedAt: null, createdAt: at, updatedAt: at };
}

export function newNovaNote(body = "", at = Date.now()): Note {
  return { id: crypto.randomUUID(), title: "", body, projectId: null, pinned: false, createdAt: at, updatedAt: at };
}

/** One of NOVA's pages in its main window. */
export function openNovaPage(page: "productivity" | "routines", preview: boolean): Promise<void> {
  if (preview || !isDesktop()) return Promise.resolve();
  return callNative<void>("dock_nova_open", { page }).catch(() => {});
}

const WEEKDAYS = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"];

/** When a task is due, the short German way: "heute 14:30", "morgen", "gestern", "Fr 19.12.". */
export function dueWords(task: Pick<Task, "dueDate" | "dueTime">, now: Date): string | null {
  if (!task.dueDate) return null;
  const today = toISODate(now);
  const time = task.dueTime ? ` ${task.dueTime}` : "";
  if (task.dueDate === today) return `heute${time}`;
  if (task.dueDate === addDays(today, 1)) return `morgen${time}`;
  if (task.dueDate === addDays(today, -1)) return `gestern${time}`;
  const [y, m, d] = task.dueDate.split("-").map(Number);
  if (!y || !m || !d) return null;
  const date = new Date(y, m - 1, d);
  return `${WEEKDAYS[date.getDay()]} ${d}.${m}.${y === now.getFullYear() ? "" : y}${time}`;
}

/** The dock's list: what is open, in NOVA's order (overdue, today, later, someday; someday the
 * newest first, so what was just added is near the top), then what got done today. */
export function dockTodos(tasks: readonly Task[], now: Date): { open: Task[]; done: Task[] } {
  const groups = groupTasks(tasks, now);
  const someday = [...groups.someday].sort((a, b) => b.priority - a.priority || b.createdAt - a.createdAt);
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  return { open: [...groups.overdue, ...groups.today, ...groups.upcoming, ...someday], done: groups.completed.filter((t) => (t.completedAt ?? 0) >= start) };
}

/** What pictures (the gallery) show: a believable day. */
export function sampleTasks(now: Date): Task[] {
  const today = toISODate(now);
  const at = now.getTime();
  const task = (title: string, change: Partial<Task> = {}, ago = 0): Task => ({ ...newNovaTask(title, null, at - ago), id: `sample-${title.length}-${ago}`, ...change });
  return [
    task("Präsentation fertig machen", { dueDate: today, dueTime: "14:00", priority: 2 }, 4),
    task("Mama zurückrufen", { dueDate: today }, 3),
    task("Geschenk für Lea besorgen", { dueDate: addDays(today, 1) }, 2),
    task("Steuerunterlagen sortieren", {}, 1),
    task("Wasser trinken", { completedAt: at - 3_600_000 }, 5),
  ];
}

export const SAMPLE_NOTE: Note = { id: "sample-note", title: "", body: "Einkaufen:\nMilch, Brot, Zimtsterne\n\nIdee: Fotobuch vom Sommer", projectId: null, pinned: false, createdAt: 0, updatedAt: 0 };

/** A note's name: its title, else its first line. */
export function noteName(note: Pick<Note, "title" | "body">): string {
  return note.title.trim() || note.body.trim().split("\n")[0]?.replace(/^#+\s*/, "").slice(0, 60) || "Leere Notiz";
}

/** NOVA's notes for a picker: pinned first, then the latest. */
export function notesInOrder(notes: readonly Note[]): Note[] {
  return [...notes].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updatedAt - a.updatedAt);
}

// ---------------------------------------------------------------------------
// Before NOVA's store: what the To-dos and the Notizzettel kept themselves goes there once.
// ---------------------------------------------------------------------------

interface LegacyTodo {
  text: string;
  done: boolean;
}

/** Tried once per page: what failed stays where it was, for the next start. */
const moved = new Set<string>();

/** The widget's old to-dos, oldest first, as NOVA's tasks. */
export function todosToTasks(items: unknown, at = Date.now(), idBase?: string): Task[] {
  if (!Array.isArray(items)) return [];
  const valid = items.filter((item): item is LegacyTodo => typeof item === "object" && item !== null && typeof (item as LegacyTodo).text === "string" && (item as LegacyTodo).text.trim() !== "");
  // Kept newest first: saved oldest first, so NOVA's order stays theirs. With `idBase` every
  // to-do has the same id each time: a move that stopped halfway and runs again overwrites.
  const base = idBase?.replace(/[^A-Za-z0-9_-]/g, "").slice(0, 52);
  return valid.reverse().map((item, i) => ({ ...newNovaTask(item.text, null, at + i), ...(base ? { id: `${base}-todo-${i}` } : {}), completedAt: item.done === true ? at : null }));
}

/** The To-dos widget kept its own list before it showed NOVA's tasks: those go to NOVA once,
 * then the widget keeps nothing. */
export function useTodoMove(widgetId: string, preview: boolean) {
  const client = useQueryClient();
  const [legacy, setLegacy] = useWidgetData<{ items?: unknown }>(widgetId, {}, !preview);
  const items = legacy && typeof legacy === "object" && Array.isArray(legacy.items) ? legacy.items : [];
  useEffect(() => {
    if (preview || !isDesktop() || items.length === 0 || moved.has(widgetId)) return;
    moved.add(widgetId);
    void (async () => {
      for (const task of todosToTasks(items, Date.now(), widgetId)) {
        try {
          await saveNovaTask(client, task);
        } catch {
          // NOVA's store isn't there right now: the list stays for the next start.
          return;
        }
      }
      setLegacy({});
    })();
  }, [client, items, preview, setLegacy, widgetId]);
}

/** The Notizzettel kept its own text before it showed one of NOVA's notes: it becomes a note
 * in NOVA once (the one the widget shows from then on), and the widget keeps nothing. */
export function useNoteMove(widgetId: string, noteId: string | null, setConfig: (patch: { noteId: string }) => void, preview: boolean) {
  const client = useQueryClient();
  const [legacy, setLegacy] = useWidgetData<{ text?: unknown }>(widgetId, {}, !preview);
  const text = legacy && typeof legacy === "object" && typeof legacy.text === "string" ? legacy.text : "";
  useEffect(() => {
    if (preview || !isDesktop() || !text.trim() || moved.has(widgetId)) return;
    moved.add(widgetId);
    // Already one of NOVA's notes (the text moved before, forgetting it failed): only forget.
    if (noteId) {
      setLegacy({});
      return;
    }
    saveNovaNote(client, newNovaNote(text)).then(
      (note) => {
        setConfig({ noteId: note.id });
        setLegacy({});
      },
      () => {},
    );
  }, [client, noteId, preview, setConfig, setLegacy, text, widgetId]);
}

// ---------------------------------------------------------------------------
// useNovaAgenda: what is due, for the Kalender
// ---------------------------------------------------------------------------

export interface NovaAgendaItem {
  id: string;
  title: string;
  /** YYYY-MM-DD (local). */
  date: string;
  /** HH:MM, or null for the whole day. */
  time: string | null;
  done: boolean;
  overdue: boolean;
  /** 0–3, as in NOVA. */
  priority: number;
  /** Its project's colour in NOVA, if it has one. */
  color: string | null;
}

export interface NovaAgenda {
  /** NOVA's store was read (a picture: always). */
  ready: boolean;
  /** Open and due on an earlier day, the oldest first. */
  overdue: NovaAgendaItem[];
  /** Due today: open ones first (by time; those whose time has passed are marked `overdue`), then the done ones. */
  today: NovaAgendaItem[];
  /** Open, due after today within the horizon, in order. */
  upcoming: NovaAgendaItem[];
  /** Every task with a date (open and done), by day, each day in order: for marking a month. */
  days: ReadonlyMap<string, readonly NovaAgendaItem[]>;
}

const byWhen = (a: NovaAgendaItem, b: NovaAgendaItem) => a.date.localeCompare(b.date) || (a.time ?? "99:99").localeCompare(b.time ?? "99:99") || b.priority - a.priority;

/** NOVA's dated tasks as an agenda (NOVA keeps no appointments of its own: tasks with a due date are them). */
export function agendaOf(data: Pick<NovaData, "tasks" | "projects"> | undefined, now: Date, horizonDays = 14): Omit<NovaAgenda, "ready"> {
  const today = toISODate(now);
  const last = addDays(today, Math.max(1, horizonDays));
  const colors = new Map((data?.projects ?? []).map((p) => [p.id, p.color || null]));
  const items = (data?.tasks ?? [])
    .filter((t) => t.dueDate)
    .map(
      (t): NovaAgendaItem => ({
        id: t.id,
        title: t.title,
        date: t.dueDate!,
        time: t.dueTime,
        done: t.completedAt !== null,
        overdue: isOverdue(t, now),
        priority: t.priority,
        color: t.projectId ? (colors.get(t.projectId) ?? null) : null,
      }),
    )
    .sort(byWhen);
  const days = new Map<string, NovaAgendaItem[]>();
  for (const item of items) days.set(item.date, [...(days.get(item.date) ?? []), item]);
  return {
    overdue: items.filter((i) => i.overdue && i.date < today),
    today: items.filter((i) => i.date === today).sort((a, b) => Number(a.done) - Number(b.done) || byWhen(a, b)),
    upcoming: items.filter((i) => !i.done && i.date > today && i.date <= last),
    days,
  };
}

/**
 * Today's and the coming days' tasks from NOVA's "Aufgaben & Notizen" (those with a due date),
 * read again every minute and whenever NOVA changes them. A picture (`preview`) without any
 * shows a sample day.
 */
export function useNovaAgenda(options: { preview?: boolean; horizonDays?: number } = {}): NovaAgenda {
  const { preview = false, horizonDays = 14 } = options;
  const nova = useNovaData(true, !preview);
  const now = useNow(60_000);
  const minute = Math.floor(now / 60_000);
  const data = nova.data;
  return useMemo(() => {
    const at = new Date(minute * 60_000);
    const sample = preview && !data?.tasks.some((t) => t.dueDate);
    return { ready: preview || nova.isSuccess, ...agendaOf(sample ? { tasks: sampleTasks(at), projects: [] } : data, at, horizonDays) };
  }, [data, horizonDays, minute, nova.isSuccess, preview]);
}

// ===========================================================================
// Routinen: NOVA's routines as one-click buttons
// ===========================================================================

/** As NOVA keeps it (`lastRun` is only the day a schedule ran it). */
type NovaRoutine = Routine & { lastRun?: string | null };

const AUTOMATION_KEY = ["dock", "nova", "automation"] as const;

function useNovaRoutines(enabled: boolean, live = true) {
  useChangedEvent(AUTOMATION_CHANGED, AUTOMATION_KEY, enabled && live);
  return useQuery({
    queryKey: AUTOMATION_KEY,
    queryFn: async () => {
      const data = await callNative<Partial<Automation>>("automation_list");
      return { routines: (data.routines ?? []) as NovaRoutine[], watchers: data.watchers ?? [] };
    },
    enabled: enabled && isDesktop(),
    refetchInterval: live ? 5 * 60_000 : false,
    staleTime: 30_000,
    retry: false,
  });
}

const text = (input: Record<string, unknown> | null, key: string): string => (typeof input?.[key] === "string" ? (input[key] as string).trim() : "");
const amount = (input: Record<string, unknown> | null, key: string): number | null => (typeof input?.[key] === "number" && Number.isFinite(input[key]) ? (input[key] as number) : null);

const MEDIA_WORDS: Record<string, string> = { play: "Musik weiter", pause: "Musik pausieren", next: "Nächster Titel", previous: "Voriger Titel", volume_up: "Lauter", volume_down: "Leiser", mute: "Ton aus", unmute: "Ton an", seek: "Im Titel springen" };
const WINDOW_WORDS: Record<string, string> = { focus: "nach vorn", minimize: "minimieren", maximize: "maximieren", restore: "wiederherstellen", close: "schließen", move_to_display: "verschieben" };
const POWER_WORDS: Record<string, string> = { shutdown: "PC ausschalten", restart: "PC neu starten", sleep: "Energie sparen", lock: "PC sperren", cancel: "Ausschalten abbrechen", status: "PC prüfen" };

/** One step of a routine in a few German words: "Discord auf 30 %", "Fortnite starten". */
export function stepWords(step: Step): string {
  const input = step.input && typeof step.input === "object" ? step.input : null;
  switch (step.tool) {
    case "open_app":
      return text(input, "name") ? `${text(input, "name")} öffnen` : "App öffnen";
    case "open_website": {
      const url = text(input, "url");
      const host = /^(?:https?:\/\/)?(?:www\.)?([^/?#]+)/i.exec(url)?.[1];
      return host ? `${host} öffnen` : "Website öffnen";
    }
    case "start_game":
      return text(input, "game") ? `${text(input, "game")} starten` : "Spiel starten";
    case "media_control": {
      const action = text(input, "action");
      if (action === "set_volume" && amount(input, "level") !== null) return `Lautstärke ${Math.round(amount(input, "level")!)} %`;
      return MEDIA_WORDS[action] ?? "Musik";
    }
    case "spotify_play":
      return text(input, "query") ? `Spotify: ${text(input, "query")}` : "Spotify";
    case "youtube": {
      const what = text(input, "query") || text(input, "channel") || text(input, "video");
      return what ? `YouTube: ${what}` : "YouTube";
    }
    case "app_volume": {
      const program = text(input, "program") || "App";
      const action = text(input, "action");
      if (action === "mute") return `${program} stumm`;
      if (action === "unmute") return `${program} laut`;
      return amount(input, "level") !== null ? `${program} auf ${Math.round(amount(input, "level")!)} %` : `${program} Lautstärke`;
    }
    case "audio_output":
      return text(input, "device") ? `Ton über ${text(input, "device")}` : "Tonausgabe";
    case "timer": {
      if (text(input, "action") === "cancel") return "Timer aus";
      const seconds = amount(input, "seconds");
      const label = text(input, "label");
      const span = seconds === null ? "" : seconds >= 60 ? ` ${Math.round(seconds / 60)} Min.` : ` ${Math.round(seconds)} s`;
      return `Timer${span}${label ? ` „${label}“` : ""}`;
    }
    case "window_action": {
      const window = text(input, "window");
      const action = WINDOW_WORDS[text(input, "action")] ?? "anordnen";
      return window ? `${window} ${action}` : `Fenster ${action}`;
    }
    case "end_process":
      return text(input, "process") ? `${text(input, "process")} schließen` : "Programm schließen";
    case "power":
      return POWER_WORDS[text(input, "action")] ?? "PC";
    case "wait":
      return `${Math.round(amount(input, "seconds") ?? 1)} s warten`;
    default:
      return step.tool.replace(/_/g, " ");
  }
}

/** What a routine does, in one short line. */
export function routineSummary(routine: Pick<Routine, "steps" | "prompt">): string {
  const steps = routine.steps.filter((s) => s.tool !== "wait").map(stepWords);
  const shown = steps.length > 3 ? [...steps.slice(0, 3), `+${steps.length - 3}`] : steps;
  const prompt = routine.prompt?.trim();
  if (!shown.length) return prompt ? `Fragt NOVA: „${prompt}“` : "Nichts zu tun";
  return prompt ? `${shown.join(" · ")} · fragt NOVA` : shown.join(" · ");
}

/** A routine that may switch the PC off, restart it or put it to sleep: asked once more. */
export function needsCare(routine: Pick<Routine, "steps">): boolean {
  return careWords(routine) !== null;
}

/** What asks once more: "Schaltet den PC aus", "Startet den PC neu", "Schickt den PC schlafen". */
export function careWords(routine: Pick<Routine, "steps">): string | null {
  const actions = routine.steps.filter((s) => s.tool === "power").map((s) => text(s.input, "action"));
  if (actions.includes("shutdown")) return "Schaltet den PC aus";
  if (actions.includes("restart")) return "Startet den PC neu";
  if (actions.includes("sleep")) return "Schickt den PC schlafen";
  return null;
}

/** "gerade eben", "vor 5 Min.", "vor 2 Std.", "gestern", "am 12.12.". */
export function agoWords(at: number, now: number): string {
  const minutes = Math.max(0, Math.round((now - at) / 60_000));
  if (minutes < 1) return "gerade eben";
  if (minutes < 60) return `vor ${minutes} Min.`;
  if (minutes < 12 * 60) return `vor ${Math.round(minutes / 60)} Std.`;
  const day = new Date(at);
  const today = new Date(now);
  if (toISODate(day) === toISODate(today)) return `heute ${String(day.getHours()).padStart(2, "0")}:${String(day.getMinutes()).padStart(2, "0")}`;
  if (toISODate(day) === addDays(toISODate(today), -1)) return "gestern";
  return `am ${day.getDate()}.${day.getMonth() + 1}.`;
}

/** The routine the tile shows: the favourite, else the one that runs next, else the first. */
export function featuredRoutine(routines: readonly NovaRoutine[], favorite: string | null, now: Date): { routine: NovaRoutine; at: Date | null } | null {
  const liked = favorite ? routines.find((r) => r.id === favorite) : undefined;
  const next = upcoming(routines, now);
  if (liked) return { routine: liked, at: nextRun(liked, now) };
  if (next) return { routine: next.routine as NovaRoutine, at: next.at };
  return routines[0] ? { routine: routines[0], at: null } : null;
}

type RunPhase = "running" | "done" | "failed";
interface RunState {
  phase: RunPhase;
  error?: string;
}

/** Runs under way or just over, shared by the tile and its card (the card may close meanwhile). */
const useRuns = create<{ runs: Record<string, RunState> }>(() => ({ runs: {} }));
const setRun = (id: string, state: RunState | null) =>
  useRuns.setState((s) => {
    const runs = { ...s.runs };
    if (state) runs[id] = state;
    else delete runs[id];
    return { runs };
  });

/** Runs a routine as the Routinen page does; true when NOVA ran it. */
async function runRoutine(id: string): Promise<boolean> {
  if (useRuns.getState().runs[id]?.phase === "running") return false;
  setRun(id, { phase: "running" });
  let ok = false;
  try {
    await callNative<void>("automation_run", { id });
    setRun(id, { phase: "done" });
    ok = true;
  } catch (error) {
    setRun(id, { phase: "failed", error: error instanceof Error ? error.message : String(error) });
  }
  setTimeout(() => {
    if (useRuns.getState().runs[id]?.phase !== "running") setRun(id, null);
  }, ok ? 4000 : 7000);
  return ok;
}

interface RoutinesConfig {
  favorite: string | null;
}
interface RoutinesData {
  /** When each routine was last started from here. */
  runs: Record<string, number>;
}

const SAMPLE_ROUTINES: NovaRoutine[] = [
  { id: "sample-gaming", name: "Gaming-Modus", steps: [{ tool: "end_process", input: { process: "Chrome" } }, { tool: "app_volume", input: { action: "set", program: "Discord", level: 30 } }, { tool: "start_game", input: { game: "Fortnite" } }], prompt: null, time: null, days: [] },
  { id: "sample-morning", name: "Guten Morgen", steps: [{ tool: "spotify_play", input: { query: "Morning Chill" } }], prompt: "Sag mir das Wetter und meine Aufgaben für heute.", time: "07:30", days: [1, 2, 3, 4, 5] },
  { id: "sample-evening", name: "Feierabend", steps: [{ tool: "end_process", input: { process: "Teams" } }, { tool: "media_control", input: { action: "set_volume", level: 25 } }, { tool: "open_website", input: { url: "https://www.netflix.com" } }], prompt: null, time: "18:00", days: [1, 2, 3, 4, 5] },
];

function useRoutineList(preview: boolean) {
  const query = useNovaRoutines(true, !preview);
  const routines = query.data?.routines ?? [];
  const sample = preview && routines.length === 0;
  return { query, routines: sample ? SAMPLE_ROUTINES : routines, watchers: sample ? 0 : (query.data?.watchers.length ?? 0) };
}

function RoutinesTile({ config, size, preview }: DockWidgetProps<RoutinesConfig>) {
  const { routines } = useRoutineList(preview);
  const runs = useRuns((s) => s.runs);
  const now = new Date(useNow(60_000));
  const featured = featuredRoutine(routines, config.favorite, now);
  const running = routines.some((r) => runs[r.id]?.phase === "running");
  const shownRun = featured ? runs[featured.routine.id] : undefined;
  return (
    <TileBox className="nova-w-routines">
      <span className="nova-w-routines-glyph" data-running={running || undefined}>
        <Play size="1.05em" fill="currentColor" />
        {routines.length > 0 && <i>{routines.length}</i>}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{featured?.routine.name ?? "Routinen"}</b>
          <span className="nova-w-small">{!featured ? "noch keine" : shownRun?.phase === "running" ? "läuft …" : shownRun?.phase === "done" ? "erledigt" : featured.at ? relativeRun(featured.at, now, true) : "auf Zuruf"}</span>
        </span>
      )}
    </TileBox>
  );
}

function RoutinesCard({ widget, config, setConfig, preview, closeCard }: DockWidgetProps<RoutinesConfig>) {
  const { query, routines, watchers } = useRoutineList(preview);
  useFreshOnOpen(preview, AUTOMATION_KEY);
  const [data, setData] = useWidgetData<RoutinesData>(widget.id, { runs: {} }, !preview);
  const runs = useRuns((s) => s.runs);
  const now = useNow(30_000);
  const [careful, setCareful] = useState<string | null>(null);
  useEffect(() => {
    if (!careful) return;
    const timer = setTimeout(() => setCareful(null), 4000);
    return () => clearTimeout(timer);
  }, [careful]);
  const ordered = [...routines].sort((a, b) => Number(b.id === config.favorite) - Number(a.id === config.favorite));
  const start = (routine: NovaRoutine) => {
    if (preview) return;
    if (needsCare(routine) && careful !== routine.id) {
      setCareful(routine.id);
      return;
    }
    setCareful(null);
    void runRoutine(routine.id).then((ok) => {
      // Only routines that still exist are remembered.
      if (ok) setData((before) => ({ runs: { ...Object.fromEntries(Object.entries(before.runs ?? {}).filter(([id]) => routines.some((r) => r.id === id))), [routine.id]: Date.now() } }));
    });
  };
  const open = () => void openNovaPage("routines", preview).then(closeCard);
  return (
    <div className="nova-w-card nova-w-routines-card">
      <CardHead icon={RoutineIcon} title="Routinen">
        <button type="button" className="nova-w-link nova-w-novalink" onClick={open}>
          In NOVA <ExternalLink size={11} />
        </button>
      </CardHead>
      {!preview && query.isPending && isDesktop() ? (
        <p className="nova-w-empty">Lädt deine Routinen …</p>
      ) : !preview && query.isError ? (
        <p className="nova-w-empty">NOVA hat die Routinen gerade nicht geliefert. Versuch es gleich noch einmal.</p>
      ) : ordered.length === 0 ? (
        <p className="nova-w-empty">Noch keine Routinen. Sag NOVA zum Beispiel: „Mach mir einen Gaming-Modus: schließ Chrome, stell Discord auf 30 Prozent und starte Fortnite.“</p>
      ) : (
        <ul className="nova-w-routines-list">
          {ordered.map((routine) => {
            const run = runs[routine.id];
            const ranAt = data.runs?.[routine.id];
            const asking = careful === routine.id;
            const status = run?.phase === "running" ? "läuft …" : run?.phase === "done" ? (routine.prompt ? "NOVA antwortet …" : "erledigt") : run?.phase === "failed" ? "hat nicht geklappt" : null;
            return (
              <li key={routine.id} data-phase={run?.phase} data-careful={asking || undefined}>
                <button
                  type="button"
                  className="nova-w-routines-run"
                  data-phase={run?.phase}
                  aria-label={asking ? `${routine.name} wirklich starten` : `${routine.name} starten`}
                  title={run?.phase === "failed" ? run.error : asking ? "Noch einmal klicken: startet wirklich" : "Starten"}
                  disabled={run?.phase === "running"}
                  onClick={() => start(routine)}
                >
                  {run?.phase === "running" ? <LoaderCircle size={15} className="nova-w-routines-spin" /> : run?.phase === "done" ? <Check size={15} strokeWidth={3} /> : run?.phase === "failed" ? <X size={15} strokeWidth={3} /> : <Play size={14} fill="currentColor" />}
                </button>
                <span className="nova-w-routines-text">
                  <b>{routine.name}</b>
                  <span>{routineSummary(routine)}</span>
                  <small data-status={run?.phase}>
                    {asking ? `${careWords(routine)} – noch einmal klicken` : (status ?? [routineWhen(routine, true), ranAt ? `zuletzt ${agoWords(ranAt, now)}` : null].filter(Boolean).join(" · "))}
                  </small>
                </span>
                <button type="button" className="nova-w-routines-star" aria-pressed={routine.id === config.favorite} aria-label={routine.id === config.favorite ? `${routine.name} nicht mehr Favorit` : `${routine.name} als Favorit`} title="Favorit: steht vorn und auf der Kachel" onClick={() => setConfig({ favorite: routine.id === config.favorite ? null : routine.id })}>
                  <Star size={13} fill={routine.id === config.favorite ? "currentColor" : "none"} />
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {watchers > 0 && (
        <p className="nova-w-foot">
          Außerdem achtet NOVA auf {watchers === 1 ? "eine Sache" : `${watchers} Dinge`}.
        </p>
      )}
    </div>
  );
}

export const routinesWidget = defineWidget<RoutinesConfig>({
  kind: "routines",
  name: "Routinen",
  description: "NOVAs Routinen auf Knopfdruck: Gaming-Modus, Guten Morgen, Feierabend.",
  category: "work",
  icon: RoutineIcon,
  sizes: ["s", "m"],
  defaultSize: "m",
  defaults: { favorite: null },
  keywords: "nova routine automation ablauf modus starten knopf makro",
  cardWidth: 310,
  Tile: RoutinesTile,
  Card: RoutinesCard,
});

// ===========================================================================
// NOVA fragen: a typed question to NOVA, straight from the dock
// ===========================================================================

/** A question sent from here: until NOVA `took` it, then until it answered. */
export interface AskedQuestion {
  text: string;
  at: number;
  /** The reply on screen when it was sent (a new one is the sign NOVA took it). */
  before: string;
  taken: boolean;
}

/** What NOVA is doing, as the island sees it (its engine tells every window that listens), and
 * the question sent from here. Shared by the tile and the card (which may close meanwhile). */
const useLive = create<{ live: IslandAssistant | null; asked: AskedQuestion | null; missed: boolean }>(() => ({ live: null, asked: null, missed: false }));
let listening = 0;
let unlisten: Promise<() => void> | null = null;

const WORKING: readonly AssistantState[] = ["activating", "processing", "thinking", "searching", "analyzingScreen", "executing"];

/** NOVA is answering, listening or waiting for an OK: a new question would get lost now. */
export function novaBusy(live: IslandAssistant | null): boolean {
  return !!live && (live.streaming || live.confirm !== null || live.state === "listening" || WORKING.includes(live.state));
}

/** NOVA took the question sent from here: it is the one it works on, or already answered anew. */
export function tookQuestion(asked: AskedQuestion, live: IslandAssistant): boolean {
  return live.heard.trim() === asked.text && (novaBusy(live) || live.reply !== asked.before || live.problem !== null);
}

/** A new word from NOVA's engine. */
export function hearNova(live: IslandAssistant): void {
  useLive.setState((s) => ({ live, asked: s.asked && !s.asked.taken && tookQuestion(s.asked, live) ? { ...s.asked, taken: true } : s.asked }));
}

/** Follows NOVA's conversation while a tile or card of this widget is up (one listener for all). */
function useNovaLive(enabled: boolean) {
  useEffect(() => {
    if (!enabled || !isDesktop()) return;
    listening++;
    if (!unlisten) {
      unlisten = listen<IslandAssistant>(ISLAND_ASSISTANT_EVENTS.state, ({ payload }) => hearNova(payload));
      // The engine says everything again (as for an island that was reloaded).
      void unlisten.then(() => emit("island://hello")).catch(() => {});
    }
    return () => {
      listening--;
      if (listening === 0 && unlisten) {
        void unlisten.then((stop) => stop()).catch(() => {});
        unlisten = null;
      }
    };
  }, [enabled]);
  return useLive();
}

/** What NOVA is doing, in a few words. */
export function workingWords(live: Pick<IslandAssistant, "state" | "task">): string {
  if (live.task) return `${live.task} …`;
  switch (live.state) {
    case "listening":
    case "activating":
      return "Hört zu …";
    case "searching":
      return "Sucht …";
    case "analyzingScreen":
      return "Schaut auf den Bildschirm …";
    case "executing":
      return "Erledigt das …";
    default:
      return "Denkt nach …";
  }
}

/** The tile's line while NOVA is at it: "Sucht Dateien", "Antwortet", "Wartet auf dein OK". */
export function tileWords(live: IslandAssistant | null): string {
  if (!live || !novaBusy(live)) return "Einen Moment";
  if (live.confirm) return "Wartet auf dein OK";
  if (live.reply.trim()) return live.state === "speaking" ? "Spricht" : "Antwortet";
  return workingWords(live).replace(" …", "");
}

/** Something of a conversation to show (an engine at rest says nothing). */
const hasTalk = (live: IslandAssistant | null): live is IslandAssistant => !!live && Boolean(live.heard.trim() || live.reply.trim() || live.task || live.problem || live.confirm);

interface AskData {
  /** The last answer to a question from here. */
  last: { q: string; a: string; at: number } | null;
  /** Asked lately, newest first. */
  recent: string[];
}
const ASK_START: AskData = { last: null, recent: [] };
const SUGGESTIONS = ["Wie wird das Wetter morgen?", "Was steht heute an?", "Stell einen Timer auf 10 Minuten", "Mach die Musik leiser"];
/** How long NOVA may take to pick a question up (its engine may have to start first). */
const TAKE_MS = 20_000;
const SAMPLE_LIVE: IslandAssistant = {
  state: "completed",
  active: true,
  heard: "Wie wird das Wetter morgen?",
  reply: "Morgen wird es in Berlin sonnig bei bis zu 7 Grad, am Abend ziehen ein paar Wolken auf. Eine Jacke reicht.",
  streaming: false,
  speech: null,
  task: null,
  confirm: null,
  result: null,
  problem: null,
  line: null,
};

/** The widget's card is open (its tile then puts no dot on itself). */
let askOpen = 0;

/** NOVA answered the question from here: the answer is kept for the card (and, with the card
 * closed, the tile gets a dot until it opens). Tile and card both look; the first one keeps it. */
function useKeepAnswer(widgetId: string, live: IslandAssistant | null, asked: AskedQuestion | null, setData: (next: (now: AskData) => AskData) => void, preview: boolean) {
  useEffect(() => {
    if (preview || !asked?.taken || !live || novaBusy(live) || live.heard.trim() !== asked.text) return;
    const reply = live.reply.trim();
    if (!reply && !live.problem) return;
    if (useLive.getState().asked?.at !== asked.at) return;
    useLive.setState({ asked: null });
    if (reply) setData((now) => ({ ...now, last: { q: asked.text, a: reply, at: Date.now() } }));
    if (askOpen === 0) alertWidget(widgetId, { badge: true });
  }, [asked, live, preview, setData, widgetId]);
  // Sent, but NOVA never picked it up (its engine didn't start): the question is given up.
  useEffect(() => {
    if (preview || !asked || asked.taken) return;
    const timer = setTimeout(
      () => {
        const now = useLive.getState().asked;
        if (now?.at === asked.at && !now.taken) useLive.setState({ asked: null, missed: true });
      },
      Math.max(0, asked.at + TAKE_MS - Date.now()),
    );
    return () => clearTimeout(timer);
  }, [asked, preview]);
}

function AskTile({ widget, size, preview }: DockWidgetProps) {
  const [, setData] = useWidgetData<AskData>(widget.id, ASK_START, !preview);
  const { live, asked } = useNovaLive(!preview);
  useKeepAnswer(widget.id, live, asked, setData, preview);
  const busy = !preview && (novaBusy(live) || (asked !== null && !asked.taken));
  return (
    <TileBox className="nova-w-asknova">
      <span className="nova-w-asknova-orb" data-busy={busy || undefined}>
        <img src={markUrl} alt="" draggable={false} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Frag mich</b>
          <span className="nova-w-small">{busy ? tileWords(live) : "einfach tippen"}</span>
        </span>
      )}
    </TileBox>
  );
}

function AskCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useWidgetData<AskData>(widget.id, ASK_START, !preview);
  const { live, asked, missed } = useNovaLive(!preview);
  useKeepAnswer(widget.id, live, asked, setData, preview);
  const [draft, setDraft] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const talk = useRef<HTMLDivElement>(null);
  // A picture shows its sample, whatever NOVA does meanwhile.
  const busy = !preview && novaBusy(live);
  const waiting = !preview && asked !== null && !asked.taken ? asked.text : null;
  const trouble = problem ?? (missed && !preview ? "NOVA hat nicht reagiert. Ist die KI in NOVA eingerichtet?" : null);

  // The card is for typing: it takes the keyboard when it opens and gives it back when it closes.
  useEffect(() => {
    if (preview) return;
    askOpen++;
    keyboard(true);
    const focus = setTimeout(() => field.current?.focus(), 140);
    return () => {
      askOpen--;
      clearTimeout(focus);
      keyboard(false);
    };
  }, [keyboard, preview]);

  // Just sent: the conversation before it steps aside until NOVA took the new question.
  const shown: IslandAssistant | null = preview ? SAMPLE_LIVE : !waiting && hasTalk(live) ? live : null;
  const question = waiting ?? shown?.heard.trim() ?? "";
  const reply = shown?.reply.trim() ?? "";
  const last = !shown && !waiting ? data.last : null;
  // Follow the reply as it comes in.
  useEffect(() => {
    const box = talk.current;
    if (box) box.scrollTop = box.scrollHeight;
  }, [reply, question, shown?.confirm, shown?.task, last]);

  const command = (next: IslandCommand) => {
    if (!preview && isDesktop()) void emitTo(ENGINE_LABEL, ISLAND_ASSISTANT_EVENTS.command, next).catch(() => {});
  };
  const send = async (typed: string) => {
    const text = typed.trim().slice(0, 4000);
    if (!text || preview) return;
    if (busy || waiting) {
      setProblem("NOVA ist noch bei der letzten Frage. Einen Moment.");
      return;
    }
    setProblem(null);
    setDraft("");
    const at = Date.now();
    useLive.setState((s) => ({ asked: { text, at, before: s.live?.reply ?? "", taken: false }, missed: false }));
    setData((now) => ({ ...now, recent: [text, ...(now.recent ?? []).filter((r) => r !== text)].slice(0, 3) }));
    try {
      await callNative<void>("dock_nova_ask", { text });
    } catch {
      if (useLive.getState().asked?.at === at) useLive.setState({ asked: null });
      setProblem("NOVA ist gerade nicht erreichbar.");
    }
  };
  const fresh = () => {
    command({ kind: "newChat" });
    setData((now) => ({ ...now, last: null }));
    setProblem(null);
    useLive.setState({ missed: false });
    field.current?.focus();
  };

  const suggestions = [...(data.recent ?? []), ...SUGGESTIONS.filter((s) => !(data.recent ?? []).includes(s))].slice(0, 4);
  const working = waiting !== null || (shown !== null && !reply && !shown.confirm && !shown.problem && busy);
  return (
    <div className="nova-w-card nova-w-asknova-card">
      <CardHead icon={MessageCircleQuestion} title="NOVA fragen">
        {busy || waiting ? (
          <button type="button" className="nova-w-link nova-w-novalink" onClick={() => command({ kind: "stop" })}>
            <Square size={9} fill="currentColor" /> Stopp
          </button>
        ) : (
          (shown || last) && (
            <button type="button" className="nova-w-link" onClick={fresh}>
              Neues Gespräch
            </button>
          )
        )}
      </CardHead>
      <div className="nova-w-asknova-talk" ref={talk} aria-live="polite">
        {question || last ? (
          <>
            <p className="nova-w-asknova-you">{question || last!.q}</p>
            {(reply || last || working || shown?.problem || shown?.speech) && (
              <div className="nova-w-asknova-nova">
                <img src={markUrl} alt="" draggable={false} />
                <div className="nova-w-asknova-said">
                  {reply || last ? (
                    <p data-streaming={shown?.streaming || undefined}>{reply || last!.a}</p>
                  ) : working ? (
                    <p className="nova-w-asknova-working">{waiting || !shown ? "Einen Moment …" : workingWords(shown)}</p>
                  ) : null}
                  {shown?.problem && <p className="nova-w-asknova-problem">{shown.problem}</p>}
                  {shown?.speech && (
                    <button type="button" className="nova-w-asknova-speaking" onClick={() => command({ kind: "stop" })}>
                      <Volume2 size={12} /> spricht – stoppen
                    </button>
                  )}
                  {last && <small>{agoWords(last.at, Date.now())}</small>}
                </div>
              </div>
            )}
            {shown?.confirm && (
              <div className="nova-w-asknova-confirm" data-risk={shown.confirm.risk}>
                <b>{shown.confirm.title}</b>
                {shown.confirm.detail && <span>{shown.confirm.detail}</span>}
                {shown.confirm.picture && <img src={shown.confirm.picture} alt="Das Bild, das NOVA schicken will" draggable={false} />}
                <div className="nova-w-row">
                  <Btn onClick={() => command({ kind: "confirm", id: shown.confirm!.id, approved: false })}>Nein</Btn>
                  <Btn tone={shown.confirm.risk === "high" ? "danger" : "primary"} onClick={() => command({ kind: "confirm", id: shown.confirm!.id, approved: true })}>
                    Ja, mach das
                  </Btn>
                </div>
              </div>
            )}
          </>
        ) : (
          <div className="nova-w-asknova-hello">
            <p>Frag NOVA, was du sonst sagen würdest – die Antwort kommt gleich hier.</p>
            <div className="nova-w-asknova-ideas">
              {suggestions.map((idea) => (
                <button key={idea} type="button" onClick={() => void send(idea)}>
                  {idea}
                </button>
              ))}
            </div>
          </div>
        )}
      </div>
      {trouble && <p className="nova-w-asknova-problem">{trouble}</p>}
      <form
        className="nova-w-add nova-w-asknova-ask"
        onSubmit={(event) => {
          event.preventDefault();
          void send(draft);
        }}
      >
        <input
          ref={field}
          value={draft}
          maxLength={4000}
          placeholder={busy ? "NOVA antwortet gerade …" : "Frag NOVA etwas …"}
          aria-label="Frage an NOVA"
          onPointerDown={() => keyboard(true)}
          onFocus={() => keyboard(true)}
          onChange={(event) => {
            setDraft(event.target.value);
            if (trouble) {
              setProblem(null);
              useLive.setState({ missed: false });
            }
          }}
        />
        <button type="submit" aria-label="Fragen" disabled={!draft.trim() || busy || waiting !== null}>
          <ArrowUp size={16} strokeWidth={2.6} />
        </button>
      </form>
    </div>
  );
}

export const askNovaWidget = defineWidget<Record<string, unknown>>({
  kind: "asknova",
  name: "NOVA fragen",
  description: "Eine Frage an NOVA tippen, ohne zu sprechen – die Antwort kommt gleich hier.",
  category: "work",
  icon: MessageCircleQuestion,
  sizes: ["s", "m"],
  defaultSize: "m",
  defaults: {},
  keywords: "nova ki ai assistent frage chat tippen schreiben antwort",
  cardWidth: 320,
  Tile: AskTile,
  Card: AskCard,
});

/** Tests start with NOVA at rest and nothing asked. */
export function forgetNovaLive(): void {
  useLive.setState({ live: null, asked: null, missed: false });
}
