import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { IDLE_ASSISTANT, type IslandAssistant } from "@/features/island/assistant";
import { addDays, type Note, type Task, toISODate } from "@/features/productivity/model";
import type { Routine } from "@/features/routines/api";
import type { DockWidget, DockWidgetSize } from "../../types";
import { forgetWidgetData } from "../runtime";
import type { DockWidgetDefinition } from "../types";
import {
  agendaOf,
  agoWords,
  askNovaWidget,
  careWords,
  dockTodos,
  dueWords,
  featuredRoutine,
  forgetNovaLive,
  hearNova,
  needsCare,
  newNovaNote,
  newNovaTask,
  notesInOrder,
  noteName,
  novaBusy,
  routinesWidget,
  routineSummary,
  stepWords,
  todosToTasks,
  tookQuestion,
} from "./nova";
import { todoWidget } from "./tools";
import { noteWidget } from "./work";

// NOVA's backend, as the dock's page sees it: commands and events, faked here.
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
const events = vi.hoisted(() => ({
  handlers: new Map<string, (event: { payload: unknown }) => void>(),
  sent: [] as { event: string; payload: unknown; target?: string }[],
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (event: string, handler: (event: { payload: unknown }) => void) => {
    events.handlers.set(event, handler);
    return () => events.handlers.delete(event);
  },
  emit: async (event: string, payload?: unknown) => void events.sent.push({ event, payload }),
  emitTo: async (target: string, event: string, payload?: unknown) => void events.sent.push({ event, payload, target }),
}));

const RoutinesCard = routinesWidget.Card!;
const AskCard = askNovaWidget.Card!;
const TodoCard = todoWidget.Card!;
const NoteCard = noteWidget.Card!;
const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const propsFor = (definition: DockWidgetDefinition, size: DockWidgetSize, change: { id?: string; preview?: boolean; config?: Record<string, unknown> } = {}) => {
  const widget: DockWidget = { id: change.id ?? `${definition.kind}-test`, kind: definition.kind, size, zone: "tail", index: 0, config: {} };
  return { widget, config: { ...definition.defaults, ...change.config }, setConfig: vi.fn(), size, vertical: false, preview: change.preview ?? true, keyboard: vi.fn(), closeCard: vi.fn() };
};
const called = (command: string) => native.calls.filter((c) => c.command === command);
/** What a store with these tasks and notes answers. */
function store(start: { tasks?: Task[]; notes?: Note[]; kept?: Record<string, string> } = {}) {
  const state = { tasks: [...(start.tasks ?? [])], notes: [...(start.notes ?? [])], kept: { ...start.kept } };
  native.handle = (command, args) => {
    switch (command) {
      case "productivity_load":
        return { projects: [], tasks: state.tasks, notes: state.notes };
      case "task_save": {
        const task = { ...(args!.task as Task), updatedAt: Date.now() };
        state.tasks = [...state.tasks.filter((t) => t.id !== task.id), task];
        return task;
      }
      case "note_save": {
        const note = { ...(args!.note as Note), updatedAt: Date.now() };
        state.notes = [...state.notes.filter((n) => n.id !== note.id), note];
        return note;
      }
      case "productivity_delete":
        state.tasks = state.tasks.filter((t) => t.id !== args!.id);
        return null;
      case "dock_widget_data":
        if (args!.value === null) return state.kept[args!.id as string] ?? null;
        state.kept[args!.id as string] = args!.value as string;
        return null;
      default:
        return null;
    }
  };
  return state;
}
const WRITES = ["task_save", "note_save", "productivity_delete", "automation_run", "dock_nova_ask"];

beforeEach(() => {
  native.calls = [];
  native.handle = () => null;
  events.handlers.clear();
  events.sent = [];
});
afterEach(() => {
  vi.useRealTimers();
  forgetWidgetData();
  forgetNovaLive();
});

const NOW = new Date(2026, 11, 14, 10, 30);
const task = (title: string, change: Partial<Task> = {}): Task => ({ ...newNovaTask(title, null, 1000), id: `t-${title}`, ...change });

describe("NOVA's tasks in the dock", () => {
  it("say when something is due, the short German way", () => {
    expect(dueWords({ dueDate: "2026-12-14", dueTime: "14:30" }, NOW)).toBe("heute 14:30");
    expect(dueWords({ dueDate: "2026-12-15", dueTime: null }, NOW)).toBe("morgen");
    expect(dueWords({ dueDate: "2026-12-13", dueTime: null }, NOW)).toBe("gestern");
    expect(dueWords({ dueDate: "2026-12-19", dueTime: null }, NOW)).toBe("Sa 19.12.");
    expect(dueWords({ dueDate: "2027-01-08", dueTime: "09:00" }, NOW)).toBe("Fr 8.1.2027 09:00");
    expect(dueWords({ dueDate: null, dueTime: null }, NOW)).toBeNull();
  });

  it("list what is open in NOVA's order, the newest undated first, and what got done today", () => {
    const today = toISODate(NOW);
    const tasks = [
      task("später", { dueDate: addDays(today, 3) }),
      task("irgendwann alt", { createdAt: 1 }),
      task("irgendwann neu", { createdAt: 9 }),
      task("überfällig", { dueDate: addDays(today, -2) }),
      task("heute", { dueDate: today }),
      task("gestern erledigt", { completedAt: NOW.getTime() - 86_400_000 }),
      task("heute erledigt", { completedAt: NOW.getTime() - 60_000 }),
    ];
    const { open, done } = dockTodos(tasks, NOW);
    expect(open.map((t) => t.title)).toEqual(["überfällig", "heute", "später", "irgendwann neu", "irgendwann alt"]);
    expect(done.map((t) => t.title)).toEqual(["heute erledigt"]);
  });

  it("take the widget's own list of before into NOVA, oldest first, the empty ones left out", () => {
    const tasks = todosToTasks([{ id: "a", text: "Neu", done: false }, { id: "b", text: "Älter", done: true }, { id: "c", text: "  ", done: false }, "Unsinn"], 500);
    expect(tasks.map((t) => [t.title, t.completedAt])).toEqual([
      ["Älter", 500],
      ["Neu", null],
    ]);
    expect(todosToTasks(undefined)).toEqual([]);
    expect(new Set(tasks.map((t) => t.id)).size).toBe(2);
  });

  it("make an agenda of dated tasks for the Kalender: earlier days, today, the next two weeks, by day", () => {
    const today = toISODate(NOW);
    const agenda = agendaOf(
      {
        projects: [{ id: "p", name: "Arbeit", color: "#3d7bff", archived: false, createdAt: 0, updatedAt: 0 }],
        tasks: [
          task("Bericht", { dueDate: today, dueTime: "09:00", projectId: "p" }),
          task("Anruf", { dueDate: today, dueTime: "16:00" }),
          task("Erledigt", { dueDate: today, completedAt: 5 }),
          task("Vergessen", { dueDate: addDays(today, -3) }),
          task("Bald", { dueDate: addDays(today, 5) }),
          task("Weit weg", { dueDate: addDays(today, 40) }),
          task("Ohne Datum"),
        ],
      },
      NOW,
    );
    expect(agenda.overdue.map((i) => i.title)).toEqual(["Vergessen"]);
    expect(agenda.today.map((i) => [i.title, i.overdue, i.done])).toEqual([
      ["Bericht", true, false],
      ["Anruf", false, false],
      ["Erledigt", false, true],
    ]);
    expect(agenda.today[0]!.color).toBe("#3d7bff");
    expect(agenda.upcoming.map((i) => i.title)).toEqual(["Bald"]);
    expect(agenda.days.get(addDays(today, 40))?.map((i) => i.title)).toEqual(["Weit weg"]);
    expect([...agenda.days.values()].flat()).toHaveLength(6);
  });

  it("name notes by their title or first line, pinned and latest first", () => {
    expect(noteName({ title: "", body: "# Einkauf\nMilch" })).toBe("Einkauf");
    expect(noteName({ title: " Ideen ", body: "x" })).toBe("Ideen");
    expect(noteName({ title: "", body: "" })).toBe("Leere Notiz");
    const notes = [newNovaNote("a", 1), { ...newNovaNote("b", 1), updatedAt: 9 }, { ...newNovaNote("c", 1), pinned: true }];
    expect(notesInOrder(notes).map((n) => n.body)).toEqual(["c", "b", "a"]);
  });
});

describe("NOVA's routines in the dock", () => {
  const routine = (name: string, change: Partial<Routine> = {}): Routine => ({ id: `r-${name}`, name, steps: [], prompt: null, time: null, days: [], ...change });

  it("say in German what a routine does", () => {
    expect(stepWords({ tool: "app_volume", input: { action: "set", program: "Discord", level: 30 } })).toBe("Discord auf 30 %");
    expect(stepWords({ tool: "open_website", input: { url: "https://www.youtube.com/watch?v=1" } })).toBe("youtube.com öffnen");
    expect(stepWords({ tool: "power", input: { action: "shutdown" } })).toBe("PC ausschalten");
    expect(stepWords({ tool: "timer", input: { action: "set", seconds: 600, label: "Tee" } })).toBe("Timer 10 Min. „Tee“");
    expect(stepWords({ tool: "media_control", input: { action: "set_volume", level: 25 } })).toBe("Lautstärke 25 %");
    expect(stepWords({ tool: "end_process", input: null })).toBe("Programm schließen");
    const gaming = routine("Gaming", { steps: [{ tool: "end_process", input: { process: "Chrome" } }, { tool: "wait", input: { seconds: 2 } }, { tool: "start_game", input: { game: "Fortnite" } }] });
    expect(routineSummary(gaming)).toBe("Chrome schließen · Fortnite starten");
    expect(routineSummary(routine("Morgen", { prompt: "Wetter?" }))).toBe("Fragt NOVA: „Wetter?“");
    expect(routineSummary({ ...gaming, prompt: "Und?" })).toBe("Chrome schließen · Fortnite starten · fragt NOVA");
    expect(needsCare(routine("Aus", { steps: [{ tool: "power", input: { action: "shutdown" } }] }))).toBe(true);
    expect(needsCare(routine("Sperren", { steps: [{ tool: "power", input: { action: "lock" } }] }))).toBe(false);
    expect(careWords(routine("Neu", { steps: [{ tool: "power", input: { action: "restart", in_minutes: 1 } }] }))).toBe("Startet den PC neu");
  });

  it("feature the favourite, else the next one on a schedule, and say how long ago", () => {
    const morning = routine("Morgen", { time: "07:30" });
    const evening = routine("Abend", { time: "18:00" });
    const loose = routine("Lose");
    expect(featuredRoutine([loose, morning, evening], null, NOW)?.routine.name).toBe("Abend");
    expect(featuredRoutine([loose, morning, evening], "r-Lose", NOW)).toMatchObject({ routine: { name: "Lose" }, at: null });
    expect(featuredRoutine([loose], null, NOW)?.routine.name).toBe("Lose");
    expect(featuredRoutine([], null, NOW)).toBeNull();
    const at = NOW.getTime();
    expect(agoWords(at - 20_000, at)).toBe("gerade eben");
    expect(agoWords(at - 5 * 60_000, at)).toBe("vor 5 Min.");
    expect(agoWords(at - 3 * 3_600_000, at)).toBe("vor 3 Std.");
    expect(agoWords(at - 26 * 3_600_000, at)).toBe("gestern");
  });

  it("run with one click, and ask once more before one that switches the PC off", async () => {
    const list = {
      routines: [routine("Gaming-Modus", { steps: [{ tool: "start_game", input: { game: "Fortnite" } }] }), routine("Aus", { steps: [{ tool: "power", input: { action: "shutdown" } }] })],
      watchers: [{ id: "w", say: "Fertig", condition: { type: "downloadsDone" }, repeat: false, routine: null }],
    };
    native.handle = (command) => (command === "automation_list" ? list : null);
    const props = propsFor(routinesWidget, "m", { preview: false });
    render(wrap(<RoutinesCard {...props} />));
    fireEvent.click(await screen.findByRole("button", { name: "Gaming-Modus starten" }));
    await waitFor(() => expect(called("automation_run")).toEqual([{ command: "automation_run", args: { id: "r-Gaming-Modus" } }]));
    expect(await screen.findByText("erledigt")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Aus starten" }));
    expect(called("automation_run")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Aus wirklich starten" }));
    await waitFor(() => expect(called("automation_run")).toHaveLength(2));
    fireEvent.click(screen.getByRole("button", { name: "Gaming-Modus als Favorit" }));
    expect(props.setConfig).toHaveBeenCalledWith({ favorite: "r-Gaming-Modus" });
    expect(screen.getByText("Außerdem achtet NOVA auf eine Sache.")).toBeInTheDocument();
  });
});

describe("NOVA fragen", () => {
  const said = (change: Partial<IslandAssistant>): IslandAssistant => ({ ...IDLE_ASSISTANT, active: true, ...change });

  it("know when NOVA is busy and when it took the question from here", () => {
    expect(novaBusy(null)).toBe(false);
    expect(novaBusy(said({ state: "thinking" }))).toBe(true);
    expect(novaBusy(said({ state: "completed", streaming: true }))).toBe(true);
    expect(novaBusy(said({ state: "completed", reply: "Fertig" }))).toBe(false);
    const asked = { text: "Wie spät ist es?", at: 1, before: "Alte Antwort", taken: false };
    expect(tookQuestion(asked, said({ state: "completed", heard: "Wie spät ist es?", reply: "Alte Antwort" }))).toBe(false);
    expect(tookQuestion(asked, said({ state: "thinking", heard: "Wie spät ist es?", reply: "Alte Antwort" }))).toBe(true);
    expect(tookQuestion(asked, said({ state: "completed", heard: "Wie spät ist es?", reply: "Es ist 14:03." }))).toBe(true);
    expect(tookQuestion(asked, said({ state: "thinking", heard: "Etwas anderes" }))).toBe(false);
  });

  it("send a typed question to NOVA, follow the answer as it comes, and stop it", async () => {
    store();
    const props = propsFor(askNovaWidget, "m", { preview: false });
    const { unmount } = render(wrap(<AskCard {...props} />));
    expect(props.keyboard).toHaveBeenCalledWith(true);
    await waitFor(() => expect(events.handlers.has("island://assistant")).toBe(true));
    await waitFor(() => expect(events.sent).toContainEqual({ event: "island://hello", payload: undefined }));
    fireEvent.change(screen.getByRole("textbox", { name: "Frage an NOVA" }), { target: { value: "  Wie spät ist es?  " } });
    fireEvent.submit(screen.getByRole("textbox", { name: "Frage an NOVA" }).closest("form")!);
    await waitFor(() => expect(called("dock_nova_ask")).toEqual([{ command: "dock_nova_ask", args: { text: "Wie spät ist es?" } }]));
    expect(screen.getByText("Einen Moment …")).toBeInTheDocument();
    act(() => hearNova(said({ state: "searching", task: "Schaut auf die Uhr", heard: "Wie spät ist es?" })));
    expect(screen.getByText("Schaut auf die Uhr …")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Stopp/ }));
    expect(events.sent).toContainEqual({ event: "island://command", payload: { kind: "stop" }, target: "assistant" });
    act(() => hearNova(said({ state: "completed", heard: "Wie spät ist es?", reply: "Es ist 14:03." })));
    expect(screen.getByText("Es ist 14:03.")).toBeInTheDocument();
    // The answer is kept for the next time the card opens.
    await waitFor(() => expect(called("dock_widget_data").some((c) => typeof c.args?.value === "string" && (c.args.value as string).includes("Es ist 14:03."))).toBe(true));
    unmount();
    expect(props.keyboard).toHaveBeenLastCalledWith(false);
  });

  it("answer NOVA's question for an OK from the card", async () => {
    store();
    render(wrap(<AskCard {...propsFor(askNovaWidget, "m", { preview: false })} />));
    act(() => hearNova(said({ state: "executing", heard: "Leer den Papierkorb", confirm: { id: "c1", title: "Papierkorb leeren", detail: "12 Dateien", risk: "high" } })));
    expect(screen.getByText("Papierkorb leeren")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Ja, mach das" }));
    expect(events.sent).toContainEqual({ event: "island://command", payload: { kind: "confirm", id: "c1", approved: true }, target: "assistant" });
  });

  it("show the picture NOVA wants to send before anyone says yes", async () => {
    store();
    render(wrap(<AskCard {...propsFor(askNovaWidget, "m", { preview: false })} />));
    act(() => hearNova(said({ state: "executing", heard: "Schick einen Screenshot an die Jungs", confirm: { id: "c2", title: "Screenshot an die Jungs schicken", detail: null, risk: "confirm", picture: "data:image/jpeg;base64,AAAA" } })));
    expect(screen.getByRole("img", { name: "Das Bild, das NOVA schicken will" })).toHaveAttribute("src", "data:image/jpeg;base64,AAAA");
  });
});

describe("To-dos and Notizzettel with NOVA's store", () => {
  it("show NOVA's tasks, add one for today, tick and delete it there, and tell NOVA's window", async () => {
    const today = toISODate(new Date());
    const state = store({ tasks: [task("Alt")] });
    render(wrap(<TodoCard {...propsFor(todoWidget, "m", { preview: false })} />));
    expect(await screen.findByText("Alt")).toBeInTheDocument();
    const field = screen.getByPlaceholderText("Was ist zu tun?");
    fireEvent.change(field, { target: { value: "Brot kaufen" } });
    fireEvent.click(screen.getByRole("radio", { name: "Heute" }));
    fireEvent.submit(field.closest("form")!);
    await waitFor(() => expect(state.tasks.find((t) => t.title === "Brot kaufen")).toMatchObject({ dueDate: today, completedAt: null }));
    expect(events.sent).toContainEqual({ event: "productivity://changed", payload: "dock" });
    expect(await screen.findByText("Brot kaufen")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Alt erledigt" }));
    await waitFor(() => expect(state.tasks.find((t) => t.title === "Alt")?.completedAt).toEqual(expect.any(Number)));
    fireEvent.click(await screen.findByRole("button", { name: "Alt löschen" }));
    await waitFor(() => expect(called("productivity_delete")).toEqual([{ command: "productivity_delete", args: { entity: "task", id: "t-Alt" } }]));
    expect(state.tasks.map((t) => t.title)).toEqual(["Brot kaufen"]);
  });

  it("move the widget's own to-dos into NOVA once, then keep nothing", async () => {
    const state = store({ kept: { "todo-move": JSON.stringify({ items: [{ id: "a", text: "Neu", done: false }, { id: "b", text: "Älter", done: true }] }) } });
    render(wrap(<todoWidget.Tile {...propsFor(todoWidget, "m", { id: "todo-move", preview: false })} />));
    await waitFor(() => expect(state.kept["todo-move"]).toBe("{}"));
    expect(called("task_save").map((c) => (c.args!.task as Task).title)).toEqual(["Älter", "Neu"]);
    expect(state.tasks.find((t) => t.title === "Älter")?.completedAt).toEqual(expect.any(Number));
  });

  it("write the Notizzettel into a new note of NOVA's and remember which", async () => {
    const state = store();
    const props = propsFor(noteWidget, "m", { preview: false });
    render(wrap(<NoteCard {...props} />));
    await waitFor(() => expect(called("productivity_load").length).toBeGreaterThan(0));
    fireEvent.change(await screen.findByPlaceholderText("Schreib etwas auf …"), { target: { value: "Hallo NOVA" } });
    await waitFor(() => expect(state.notes.map((n) => n.body)).toEqual(["Hallo NOVA"]), { timeout: 2000 });
    expect(props.setConfig).toHaveBeenCalledWith({ noteId: state.notes[0]!.id });
  });

  it("let the Notizzettel pick one of NOVA's notes when none is chosen, and move its old text into NOVA", async () => {
    const state = store({ notes: [{ ...newNovaNote("Milch, Brot", 1), id: "n1", title: "Einkauf" }] });
    const props = propsFor(noteWidget, "m", { preview: false });
    render(wrap(<NoteCard {...props} />));
    fireEvent.click(await screen.findByRole("option", { name: /Einkauf/ }));
    expect(props.setConfig).toHaveBeenCalledWith({ noteId: "n1" });
    // An older Notizzettel: its own text becomes a note in NOVA.
    state.kept["note-old"] = JSON.stringify({ text: "Alter Zettel" });
    const old = propsFor(noteWidget, "m", { id: "note-old", preview: false });
    render(wrap(<noteWidget.Tile {...old} />));
    await waitFor(() => expect(state.kept["note-old"]).toBe("{}"));
    const moved = state.notes.find((n) => n.body === "Alter Zettel");
    expect(old.setConfig).toHaveBeenCalledWith({ noteId: moved?.id });
  });

  it("draw every tile and card as a picture that writes nothing and takes no keyboard", () => {
    store();
    for (const definition of [routinesWidget, askNovaWidget, todoWidget, noteWidget]) {
      for (const size of definition.sizes) {
        const { unmount } = render(wrap(<definition.Tile {...propsFor(definition, size)} />));
        unmount();
      }
      const props = propsFor(definition, definition.defaultSize);
      const Card = definition.Card!;
      const { unmount } = render(wrap(<Card {...props} />));
      expect(props.keyboard).not.toHaveBeenCalledWith(true);
      unmount();
    }
    // Sample content where there is nothing of NOVA's yet.
    render(wrap(<AskCard {...propsFor(askNovaWidget, "m")} />));
    expect(screen.getByText(/sonnig bei bis zu 7 Grad/)).toBeInTheDocument();
    expect(native.calls.filter((c) => WRITES.includes(c.command) || (c.command === "dock_widget_data" && c.args?.value !== null))).toEqual([]);
  });
});
