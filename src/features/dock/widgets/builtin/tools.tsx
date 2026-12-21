import { useQueryClient } from "@tanstack/react-query";
import { Camera, Check, Copy, ExternalLink, FileText, FolderOpen, ListTodo, Pipette, Plus, Settings, SquareTerminal, Trash2, Activity, Wrench, Calculator, Scissors } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { addDays, isOverdue, type Task, toISODate } from "@/features/productivity/model";
import { callNative, isDesktop } from "@/lib/native";
import { CardHead, Chips, TileBox } from "../kit";
import { copyText, useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import { deleteNovaTask, dockTodos, dueWords, newNovaTask, openNovaPage, sampleTasks, saveNovaTask, useFreshOnOpen, useNovaData, useTodoMove } from "./nova";

// ---------------------------------------------------------------------------
// To-dos
// ---------------------------------------------------------------------------

// NOVA's own tasks (Aufgaben & Notizen): what is added, ticked or deleted here is so in NOVA too.

/** The tasks shown: NOVA's, or a sample day in a picture that has none. */
function useTodoTasks(preview: boolean, now: Date) {
  const nova = useNovaData(true, !preview);
  const tasks = preview && !nova.data?.tasks.length ? sampleTasks(now) : (nova.data?.tasks ?? []);
  return { nova, tasks, projects: nova.data?.projects ?? [] };
}

function TodoTile({ widget, preview, size }: DockWidgetProps) {
  useTodoMove(widget.id, preview);
  const now = new Date(useNow(60_000));
  const { tasks } = useTodoTasks(preview, now);
  const { open } = dockTodos(tasks, now);
  const first = open[0];
  const due = first ? dueWords(first, now) : null;
  return (
    <TileBox className="nova-w-todo">
      <span className="nova-w-todo-badge">
        <ListTodo size="1.25em" />
        {open.length > 0 && <i>{open.length}</i>}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{first?.title ?? "Alles erledigt"}</b>
          <span className="nova-w-small" data-late={(first && isOverdue(first, now)) || undefined}>
            {due ? `${due}${open.length > 1 ? ` · +${open.length - 1}` : ""}` : open.length > 1 ? `und ${open.length - 1} weitere` : open.length === 1 ? "offen" : "nichts offen"}
          </span>
        </span>
      )}
    </TileBox>
  );
}

type TodoDue = "none" | "today" | "tomorrow";
const TODO_DUE: readonly { value: TodoDue; label: string }[] = [
  { value: "none", label: "Ohne Datum" },
  { value: "today", label: "Heute" },
  { value: "tomorrow", label: "Morgen" },
];

function TodoCard({ widget, preview, keyboard, closeCard }: DockWidgetProps) {
  const client = useQueryClient();
  useTodoMove(widget.id, preview);
  useFreshOnOpen(preview);
  const now = new Date(useNow(60_000));
  const { nova, tasks, projects } = useTodoTasks(preview, now);
  const { open, done } = dockTodos(tasks, now);
  const [text, setText] = useState("");
  const [due, setDue] = useState<TodoDue>("none");
  const [fresh, setFresh] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => () => keyboard(false), [keyboard]);
  // What was just added shows where it landed (NOVA's order: by due date), for a moment.
  useEffect(() => {
    if (!fresh) return;
    list.current?.querySelector("[data-fresh]")?.scrollIntoView?.({ block: "nearest" });
    const timer = setTimeout(() => setFresh(null), 1800);
    return () => clearTimeout(timer);
  }, [fresh, tasks.length]);
  const act = (work: Promise<unknown>) => {
    setProblem(null);
    work.catch(() => setProblem("Das hat NOVA gerade nicht gespeichert. Versuch es gleich noch einmal."));
  };
  const add = () => {
    const title = text.trim().slice(0, 200);
    if (!title || preview) return;
    const today = toISODate(now);
    const task = newNovaTask(title, due === "today" ? today : due === "tomorrow" ? addDays(today, 1) : null);
    setFresh(task.id);
    act(saveNovaTask(client, task));
    setText("");
    setDue("none");
  };
  const toggle = (task: Task) => !preview && act(saveNovaTask(client, { ...task, completedAt: task.completedAt === null ? Date.now() : null }));
  const remove = (task: Task) => !preview && act(deleteNovaTask(client, task.id));
  const shown = [...open, ...done];
  const projectOf = (task: Task) => (task.projectId ? projects.find((p) => p.id === task.projectId) : undefined);
  return (
    <div className="nova-w-card">
      <CardHead icon={ListTodo} title="To-dos">
        <button type="button" className="nova-w-link nova-w-novalink" title="Alle Aufgaben in NOVA" onClick={() => void openNovaPage("productivity", preview).then(closeCard)}>
          In NOVA <ExternalLink size={11} />
        </button>
      </CardHead>
      <form
        className="nova-w-add"
        onSubmit={(event) => {
          event.preventDefault();
          add();
        }}
      >
        <input value={text} maxLength={200} placeholder="Was ist zu tun?" onPointerDown={() => keyboard(true)} onFocus={() => keyboard(true)} onChange={(event) => setText(event.target.value)} />
        <button type="submit" aria-label="Hinzufügen" disabled={!text.trim()}>
          <Plus size={15} />
        </button>
      </form>
      {text.trim() !== "" && (
        <div className="nova-w-todo-when">
          <Chips label="Fällig" value={due} options={TODO_DUE} onChange={setDue} />
        </div>
      )}
      {!preview && isDesktop() && nova.isPending ? (
        <p className="nova-w-empty">Lädt deine Aufgaben …</p>
      ) : !preview && nova.isError ? (
        <p className="nova-w-empty">NOVAs Aufgaben sind gerade nicht erreichbar. Versuch es gleich noch einmal.</p>
      ) : shown.length === 0 ? (
        <p className="nova-w-empty">Nichts zu tun. Schreib oben, was ansteht – Enter fügt es hinzu, auch in NOVAs Aufgaben.</p>
      ) : (
        <ul className="nova-w-todo-list" ref={list}>
          {shown.map((task) => {
            const finished = task.completedAt !== null;
            const project = projectOf(task);
            const when = finished ? null : dueWords(task, now);
            return (
              <li key={task.id} data-done={finished || undefined} data-fresh={fresh === task.id || undefined}>
                <button type="button" className="nova-w-check" aria-pressed={finished} aria-label={finished ? `${task.title} wieder öffnen` : `${task.title} erledigt`} onClick={() => toggle(task)}>
                  <Check size={13} strokeWidth={3.2} />
                </button>
                <span className="nova-w-todo-text">
                  {task.title}
                  {(when || project) && (
                    <small className="nova-w-todo-due" data-late={(!finished && isOverdue(task, now)) || undefined}>
                      {project && <i style={{ background: project.color || "var(--dock-accent)" }} aria-hidden />}
                      {[project?.name, when].filter(Boolean).join(" · ")}
                    </small>
                  )}
                </span>
                <button type="button" className="nova-w-x nova-w-x-row" aria-label={`${task.title} löschen`} onClick={() => remove(task)}>
                  <Trash2 size={11} />
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {problem && <p className="nova-w-foot nova-w-todo-problem">{problem}</p>}
    </div>
  );
}

export const todoWidget = defineWidget<Record<string, unknown>>({
  kind: "todo",
  name: "To-dos",
  description: "Deine Aufgaben aus NOVA: abhaken, löschen, Neues mit Datum – die nächste immer im Blick.",
  category: "work",
  icon: ListTodo,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "aufgaben liste erledigen todo checkliste nova fällig termin",
  cardWidth: 300,
  Tile: TodoTile,
  Card: TodoCard,
});

// ---------------------------------------------------------------------------
// Farbwähler: a colour straight from the screen
// ---------------------------------------------------------------------------

interface ColorData {
  colors: string[];
}

/** "#3a7bd5" → "rgb(58, 123, 213)" and "hsl(214, 64%, 53%)". */
export function colorTexts(hex: string): { hex: string; rgb: string; hsl: string } {
  const value = hex.replace("#", "");
  const r = parseInt(value.slice(0, 2), 16);
  const g = parseInt(value.slice(2, 4), 16);
  const b = parseInt(value.slice(4, 6), 16);
  const max = Math.max(r, g, b) / 255;
  const min = Math.min(r, g, b) / 255;
  const l = (max + min) / 2;
  const d = max - min;
  const s = d === 0 ? 0 : d / (1 - Math.abs(2 * l - 1));
  let h = 0;
  if (d !== 0) {
    const [rn, gn, bn] = [r / 255, g / 255, b / 255];
    if (max === rn) h = ((gn - bn) / d) % 6;
    else if (max === gn) h = (bn - rn) / d + 2;
    else h = (rn - gn) / d + 4;
    h = Math.round(h * 60);
    if (h < 0) h += 360;
  }
  return { hex: `#${value.toLowerCase()}`, rgb: `rgb(${r}, ${g}, ${b})`, hsl: `hsl(${h}, ${Math.round(s * 100)}%, ${Math.round(l * 100)}%)` };
}

type EyeDropperCtor = new () => { open: () => Promise<{ sRGBHex: string }> };

function ColorTile({ widget, preview }: DockWidgetProps) {
  const [data] = useWidgetData<ColorData>(widget.id, { colors: [] }, !preview);
  const last = data.colors[0];
  return (
    <TileBox className="nova-w-color">
      <span className="nova-w-color-swatch" style={{ background: last ?? "conic-gradient(#f87171, #fbbf24, #34d399, #22d3ee, #8b5cf6, #f472b6, #f87171)" }}>
        <Pipette size="1.05em" />
      </span>
    </TileBox>
  );
}

function ColorCard({ widget, preview, keyboard, hold }: DockWidgetProps) {
  const [data, setData] = useWidgetData<ColorData>(widget.id, { colors: [] }, !preview);
  const [chosen, setChosen] = useState<string | null>(null);
  const [copied, setCopied] = useState<string | null>(null);
  const current = chosen ?? data.colors[0] ?? null;
  const dropper = (window as unknown as { EyeDropper?: EyeDropperCtor }).EyeDropper;
  const keep = (hex: string) => {
    setChosen(hex);
    setData((now) => ({ colors: [hex, ...now.colors.filter((c) => c !== hex)].slice(0, 12) }));
  };
  const pick = async () => {
    if (preview || !dropper) return;
    // The pointer goes out over the screen: the card stays meanwhile.
    hold?.(true);
    try {
      const { sRGBHex } = await new dropper().open();
      keep(sRGBHex.toLowerCase());
    } catch {
      // Escape: nothing picked.
    } finally {
      hold?.(false);
    }
  };
  const copy = async (text: string) => {
    if (await copyText(text, keyboard)) {
      setCopied(text);
      setTimeout(() => setCopied(null), 1200);
    }
  };
  const texts = current ? colorTexts(current) : null;
  return (
    <div className="nova-w-card">
      <CardHead icon={Pipette} title="Farbwähler" />
      <button type="button" className="nova-w-pick" onClick={() => void pick()} disabled={!dropper}>
        <Pipette size={16} />
        {dropper ? "Farbe vom Bildschirm nehmen" : "Pipette hier nicht verfügbar"}
      </button>
      {texts && current && (
        <div className="nova-w-color-now">
          <span className="nova-w-color-big" style={{ background: current }} />
          <div className="nova-w-color-codes">
            {[texts.hex, texts.rgb, texts.hsl].map((code) => (
              <button key={code} type="button" onClick={() => void copy(code)} title="Kopieren">
                <span>{code}</span>
                {copied === code ? <Check size={12} /> : <Copy size={12} />}
              </button>
            ))}
          </div>
        </div>
      )}
      {data.colors.length > 0 && (
        <div className="nova-w-color-history" role="radiogroup" aria-label="Zuletzt genommen">
          {data.colors.map((color) => (
            <button key={color} type="button" role="radio" aria-checked={color === current} aria-label={color} style={{ background: color }} onClick={() => setChosen(color)} />
          ))}
        </div>
      )}
    </div>
  );
}

export const colorWidget = defineWidget<Record<string, unknown>>({
  kind: "colorpick",
  name: "Farbwähler",
  description: "Eine Farbe von überall auf dem Bildschirm – als HEX, RGB und HSL zum Kopieren.",
  category: "work",
  icon: Pipette,
  sizes: ["s"],
  defaultSize: "s",
  defaults: {},
  keywords: "pipette farbe hex rgb design colorpicker",
  cardWidth: 280,
  Tile: ColorTile,
  Card: ColorCard,
});

// ---------------------------------------------------------------------------
// Werkzeuge: Windows' own tools, one click away
// ---------------------------------------------------------------------------

const TOOLS = [
  { id: "screenshot", label: "Bildschirmfoto", icon: Camera },
  { id: "snipping", label: "Ausschneiden", icon: Scissors },
  { id: "taskmgr", label: "Task-Manager", icon: Activity },
  { id: "explorer", label: "Explorer", icon: FolderOpen },
  { id: "settings", label: "Einstellungen", icon: Settings },
  { id: "notepad", label: "Editor", icon: FileText },
  { id: "calculator", label: "Rechner", icon: Calculator },
  { id: "terminal", label: "Terminal", icon: SquareTerminal },
] as const;

function ToolsTile(_: DockWidgetProps) {
  return (
    <TileBox className="nova-w-tools">
      <span className="nova-w-tools-glyph">
        <Wrench size="1.25em" />
      </span>
    </TileBox>
  );
}

function ToolsCard({ preview, closeCard }: DockWidgetProps) {
  const [failed, setFailed] = useState<string | null>(null);
  const open = (tool: string) => {
    if (preview) return;
    callNative("dock_tool", { tool }).then(closeCard, () => setFailed(tool));
  };
  return (
    <div className="nova-w-card">
      <CardHead icon={Wrench} title="Werkzeuge" />
      <div className="nova-w-tool-grid">
        {TOOLS.map((tool) => (
          <button key={tool.id} type="button" onClick={() => open(tool.id)} data-failed={failed === tool.id || undefined}>
            <tool.icon size={18} />
            <span>{tool.label}</span>
          </button>
        ))}
      </div>
      {failed && <p className="nova-w-foot">Das ließ sich auf diesem PC nicht öffnen.</p>}
    </div>
  );
}

export const toolsWidget = defineWidget<Record<string, unknown>>({
  kind: "tools",
  name: "Werkzeuge",
  description: "Bildschirmfoto, Task-Manager, Explorer, Editor und mehr – ein Klick entfernt.",
  category: "work",
  icon: Wrench,
  sizes: ["s"],
  defaultSize: "s",
  defaults: {},
  keywords: "screenshot taskmanager explorer editor terminal schnellzugriff",
  cardWidth: 290,
  Tile: ToolsTile,
  Card: ToolsCard,
});
