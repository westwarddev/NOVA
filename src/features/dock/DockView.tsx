import { Check, CloudSun, Download, FileText, Pause, Play, Settings2, SkipForward } from "lucide-react";
import { type CSSProperties, type MouseEvent, type PointerEvent, type ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { NovaMark } from "@/components/brand/NovaMark";
import { TrashIcon } from "@/components/icons";
import { DockFind, type DockFindings, type DockFindMore } from "./DockFind";
import { type DockPreviewNative, useDockPreview } from "./DockPreview";
import { describeDockWeather } from "./dockWeather";
import { DockStatus, type DockSystemPart } from "./DockStatus";
import type { TrayButton, TrayItem } from "./DockTray";
import { keepPopupsInside } from "./keepInside";
import { Leaving } from "./Leaving";
import type { DockApp, DockLook, DockModules, DockSystem, DockWidget, DockWidgetSize } from "./types";
import { DockDataContext } from "./widgets/context";
import { dockWidget } from "./widgets/registry";
import { afterUnpin, clearWidgetAlert, type DropSpot, dropSpots, dropWidgetData, flushWidgetData, makeWidget, nearestSpot, placeWidget, useWidgetAlert, widgetsAt } from "./widgets/runtime";
import type { DockWidgetDefinition, DockWidgetProps } from "./widgets/types";
import { groupStacks, normalizeStacks, stackNeighbour, stackOf, stackWithNeighbour, unstack } from "./widgets/stacks";
import { WidgetDrawer, WidgetPicture } from "./widgets/WidgetDrawer";
import { WidgetGuard } from "./widgets/WidgetGuard";
import { tuneOf, WidgetTune } from "./widgets/WidgetTune";
import "./dock.css";
import "./widgets/widgets.css";

/** What a click on a module asks for. */
export type DockModuleAction = { module: "music"; action: "toggle" | "next" } | { module: "weather" } | { module: "download"; id: string } | { module: "downloads" } | { module: "trash"; action: "open" | "empty" };

interface DockViewProps {
  look: DockLook;
  apps: readonly DockApp[];
  /** The clock's time (a fixed one for pictures). */
  now?: Date;
  onLaunch?: (app: DockApp) => void;
  onStart?: () => void;
  onSearch?: () => void;
  /** A picture of the dock (Design Studio): nothing in it takes the keyboard. */
  preview?: boolean;
  /** Shows the magnification as if the pointer rested in the middle (while it is being set). */
  demo?: boolean;
  /** Real glass on the desktop: the wallpaper behind the bar, blurred. Windows can't blur behind
   * a window, but behind the dock's own strip there is only ever the wallpaper (lab/m0). */
  wall?: DockWall | null;
  /** On the desktop without the wallpaper behind it (windows may be there): a pane dense enough to read on anything. */
  solid?: boolean;
  /** What NOVA does: the Start button lights up while it listens or speaks. */
  nova?: { state: "idle" | "listening" | "thinking" | "speaking"; level: number };
  /** Grows each time the pointer has left the dock (it may not get the leave event itself). */
  pointerGone?: number;
  /** Network, volume and battery (shown when the look has `status`). */
  system?: DockSystem | null;
  onVolume?: (change: { level?: number; muted?: boolean }) => void;
  onSystemOpen?: (part: DockSystemPart) => void;
  /** The notification area's icons in the system corner (the dock in place of the taskbar). */
  tray?: readonly TrayItem[];
  onTrayClick?: (id: string, button: TrayButton) => void;
  /** "Desktop anzeigen" at the bar's end (only in the taskbar's place). */
  onShowDesktop?: () => void;
  /** The search's start view (pins, recent, all apps, power), from the real dock only. */
  findMore?: DockFindMore;
  /** What the modules show (each only when the look has it on). */
  modules?: DockModules | null;
  onModule?: (action: DockModuleAction) => void;
  /** Pinned apps were dragged into a new order (their ids, in it). */
  onReorder?: (ids: string[]) => void;
  /** "Im Dock behalten" (true) or "Vom Dock lösen" (false). */
  onPin?: (app: DockApp, pinned: boolean) => void;
  onNewWindow?: (app: DockApp) => void;
  onCloseApp?: (app: DockApp) => void;
  /** "Dock gestalten" (a right-click on the bar itself). */
  onCustomize?: () => void;
  /** A menu, a popover or a drag is under way: the window must keep the pointer. */
  onBusy?: (busy: boolean) => void;
  /** The widgets in the bar. */
  widgets?: readonly DockWidget[];
  /** They were added, moved, resized, set up or removed: the whole new list. */
  onWidgets?: (widgets: DockWidget[]) => void;
  /** Edit mode: the widgets wiggle and a drawer offers more. */
  editing?: boolean;
  onEditing?: (editing: boolean) => void;
  /** A widget's card or the search wants the keyboard (typing) or is done with it; `back`
   * false: what was just opened keeps it (the window before doesn't get it back). */
  onKeyboard?: (on: boolean, back?: boolean) => void;
  /** The dock's own search (instead of Windows'): what fits the words. */
  onFind?: (query: string) => Promise<DockFindings>;
  /** Opens a result of the search by its id. */
  onFindOpen?: (kind: string, id: string) => void;
  /** The windows of an open app, with live pictures, over its icon under the pointer (the real dock only). */
  previews?: DockPreviewNative;
  className?: string;
  style?: CSSProperties;
}

/** The wallpaper behind the bar: its picture, where the bar's corner is on the screen, and the screen's size (CSS px). */
export interface DockWall {
  url: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** How far the wallpaper reaches past the bar on every side, for the blur (px, as in dock.css). */
const WALL_REACH = 28;

/** How far the pointer must move before a press becomes a drag (px). */
const DRAG_START = 5;

/** How far an icon is dragged away from the edge to come off the dock (in icon sizes). */
const LIFT_OFF = 1.25;

/** How high the names under the icons are (px). */
const LABEL = 13;

/** The least time between two turns of a stack by the mouse wheel (ms). */
const STACK_TURN = 260;

/** The CSS variables a look sets on the dock. */
export function dockVariables(look: DockLook): CSSProperties {
  return {
    "--dock-icon": `${look.iconSize}px`,
    "--dock-radius": `${look.radius}px`,
    "--dock-gap": `${look.spacing}px`,
    "--dock-cell": `${Math.round(look.iconSize * 1.05)}px`,
    "--dock-pad": `${look.padding}px`,
    "--dock-label": look.labels ? `${LABEL}px` : "0px",
    "--dock-opacity": (look.opacity / 100).toFixed(2),
    "--dock-tint": look.tint === "accent" ? "var(--dock-accent)" : look.tint || "transparent",
    "--dock-tint-amount": `${look.tintStrength}%`,
  } as CSSProperties;
}

/** How much each icon grows and moves away from the edge with the pointer at `x` (centers in px, along the edge). */
export function magnification(centers: readonly number[], x: number | null, look: Pick<DockLook, "iconSize" | "magnify"> & Partial<Pick<DockLook, "reach">>): { scale: number; lift: number }[] {
  const reach = (look.reach ?? 26) / 10;
  return centers.map((center) => {
    if (x === null || look.magnify <= 0) return { scale: 1, lift: 0 };
    const near = Math.max(0, 1 - Math.abs(x - center) / (look.iconSize * reach));
    const grow = (look.magnify / 100) * near * near;
    return { scale: 1 + grow, lift: look.iconSize * grow * 0.45 };
  });
}

/** Where a dragged icon lands among `count` pinned ones: from `from`, moved `dx` px, icons `pitch` px apart. */
export function dropIndex(from: number, dx: number, pitch: number, count: number): number {
  return Math.min(count - 1, Math.max(0, Math.round(from + dx / Math.max(1, pitch))));
}

/** The items in their new order once the one at `from` moved to `to`. */
export function moved<T>(items: readonly T[], from: number, to: number): T[] {
  const next = [...items];
  const [item] = next.splice(from, 1);
  next.splice(to, 0, item!);
  return next;
}

/** The clock as the look wants it: seconds or not, 12 or 24 hours, a full, short or no date. */
export function clockParts(now: Date, look: Pick<DockLook, "seconds" | "hour12" | "date">): { time: string; day: string | null } {
  const time = now.toLocaleTimeString(look.hour12 ? "en-US" : "de-DE", { hour: "2-digit", minute: "2-digit", ...(look.seconds ? { second: "2-digit" } : {}), hour12: look.hour12 });
  if (look.date === "none") return { time, day: null };
  if (look.date === "short") return { time, day: now.toLocaleDateString("de-DE", { day: "2-digit", month: "2-digit" }) };
  const part = (options: Intl.DateTimeFormatOptions) => now.toLocaleDateString("de-DE", options).replace(/\./g, "");
  return { time, day: `${part({ weekday: "short" })} ${now.getDate()}. ${part({ month: "short" })}` };
}

/** The time in a column: hours and minutes, then what else it says (seconds, AM/PM) below. */
export function clockLines(time: string): [string, string | null] {
  const split = /^(\d{1,2}[:.]\d{2})(.*)$/.exec(time);
  if (!split) return [time, null];
  const rest = split[2]!.replace(/^[:.]/, "").trim();
  return [split[1]!, rest || null];
}

/** Windows' Start symbol: four panes in its blue. */
function WindowsMark({ size }: { size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden className="nova-dock-windows">
      <defs>
        <linearGradient id="nova-dock-windows-blue" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#4cc2ff" />
          <stop offset="1" stopColor="#0f6cbd" />
        </linearGradient>
      </defs>
      <rect x="1.5" y="1.5" width="10" height="10" rx="1.2" fill="url(#nova-dock-windows-blue)" />
      <rect x="12.5" y="1.5" width="10" height="10" rx="1.2" fill="url(#nova-dock-windows-blue)" />
      <rect x="1.5" y="12.5" width="10" height="10" rx="1.2" fill="url(#nova-dock-windows-blue)" />
      <rect x="12.5" y="12.5" width="10" height="10" rx="1.2" fill="url(#nova-dock-windows-blue)" />
    </svg>
  );
}

/** An app without an icon: its first letter on a tile in a color of its own. */
function Monogram({ name }: { name: string }) {
  let hash = 0;
  for (const char of name) hash = (hash * 31 + char.charCodeAt(0)) % 360;
  return (
    <span
      style={{
        display: "grid",
        placeItems: "center",
        borderRadius: "24%",
        background: `linear-gradient(160deg, hsl(${hash} 70% 62%), hsl(${(hash + 40) % 360} 65% 42%))`,
        color: "white",
        fontWeight: 700,
        fontSize: "calc(var(--dock-icon) * 0.46)",
      }}
    >
      {name.trim().charAt(0).toUpperCase() || "?"}
    </span>
  );
}

interface Drag {
  id: string;
  from: number;
  x: number;
  y: number;
  dx: number;
  dy: number;
  moving: boolean;
}

type Menu = { kind: "app"; app: DockApp; at: number } | { kind: "dock"; at: number } | { kind: "trash"; at: number } | { kind: "widget"; widget: DockWidget; at: number };

/** A widget on its way: one from the bar (`id`) or a new one from the drawer (`id` null). */
interface WidgetDrag {
  id: string | null;
  kind: string;
  x: number;
  y: number;
  dx: number;
  dy: number;
  moving: boolean;
  /** Where it would go if dropped now. */
  spot: DropSpot | null;
  /** Dragged away from the edge: dropped, it comes off the bar. */
  removing: boolean;
  /** A new one follows the pointer (dock px). */
  ghost: { left: number; top: number } | null;
}

const NO_WIDGETS: readonly DockWidget[] = [];
/** A card beside a column: as wide as it wants, but never over the bar (the window is narrow). */
const SIDE_CARD = (wanted: number) => `min(${wanted}px, calc(100vw - var(--dock-icon) - 2 * var(--dock-pad) - 48px))`;
const SIZE_NAMES: Record<DockWidgetSize, string> = { s: "Klein", m: "Mittel", l: "Groß" };

/**
 * NOVA 2.0's dock as a picture of its look and its apps: the real dock window and the
 * Design Studio's stage draw the very same thing. It lies along an edge (the bottom, the left
 * or the right); icons grow towards the pointer, away from the edge; an app that is open has a
 * light at the edge's side; a click on one hops. On the desktop, pinned apps are dragged into
 * order (or away from the edge and off the dock), and a right-click opens a small menu.
 */
export function DockView({
  look,
  apps,
  now,
  onLaunch,
  onStart,
  onSearch,
  preview = false,
  demo = false,
  wall = null,
  solid = false,
  nova,
  pointerGone = 0,
  system = null,
  onVolume,
  onSystemOpen,
  tray,
  onTrayClick,
  onShowDesktop,
  findMore,
  modules = null,
  onModule,
  onReorder,
  onPin,
  onNewWindow,
  onCloseApp,
  onCustomize,
  onBusy,
  widgets = NO_WIDGETS,
  onWidgets,
  editing = false,
  onEditing,
  onKeyboard,
  onFind,
  onFindOpen,
  previews,
  className,
  style,
}: DockViewProps) {
  const focus = preview ? -1 : undefined;
  // As a picture (inside a card or the stage's own button) the dock holds no buttons of its own.
  const Press = preview ? "span" : "button";
  const press = preview ? {} : { type: "button" as const, tabIndex: focus };
  const vertical = look.position === "left" || look.position === "right";
  const root = useRef<HTMLDivElement>(null);
  const row = useRef<HTMLDivElement>(null);
  const [pointer, setPointer] = useState<number | null>(null);
  const [centers, setCenters] = useState<number[]>([]);
  const [tip, setTip] = useState<{ text: string; at: number } | null>(null);
  const [hopping, setHopping] = useState<string | null>(null);
  const [clock, setClock] = useState(() => now ?? new Date());
  const [menu, setMenu] = useState<Menu | null>(null);
  const [stack, setStack] = useState<number | null>(null);
  // A widget's card: which, and where along the bar it opens.
  const [card, setCard] = useState<{ id: string; at: number } | null>(null);
  // The search card: where along the bar it opens.
  const [finding, setFinding] = useState<number | null>(null);
  // A widget's own settings (size, colour, tile, stack), where along the bar they open.
  const [tuning, setTuning] = useState<{ id: string; at: number } | null>(null);
  // Which widget of each stack is shown (by the stack's id), and when the wheel last turned one.
  const [stackShown, setStackShown] = useState<Record<string, number>>({});
  const stackTurnedAt = useRef(Number.NEGATIVE_INFINITY);
  const widgetsRef = useRef(widgets);
  /** Every change of the widgets goes out with its stacks in order (see normalizeStacks). */
  const saveWidgets = (list: DockWidget[]) => {
    // What was just typed goes first: Rust hands a removed widget's content on.
    if (!preview) flushWidgetData();
    onWidgets?.(normalizeStacks(list));
  };
  widgetsRef.current = widgets;
  const widgetDragRef = useRef<WidgetDrag | null>(null);
  const [widgetDrag, setWidgetDragState] = useState<WidgetDrag | null>(null);
  const setWidgetDrag = useCallback((next: WidgetDrag | null) => {
    widgetDragRef.current = next;
    setWidgetDragState(next);
  }, []);
  // The click that ends a widget's drag must not also open its card.
  const draggedWidget = useRef(false);
  // A card has the keyboard (typing), or holds on (picking from the screen): it stays open when
  // the pointer leaves the dock.
  const typing = useRef(false);
  const holding = useRef(false);
  const hold = useCallback((on: boolean) => {
    holding.current = on;
  }, []);
  // Who asked for the keyboard last (the search, a widget, the drawer): only that one gives it
  // back. A closed card fades out for a moment (Leaving) and lets go of the keyboard only when it
  // is gone; by then the search may have taken it, and keeps it.
  const keysFrom = useRef<string | null>(null);
  const keyboard = useCallback(
    (on: boolean, back = true) => {
      if (!on) keysFrom.current = null;
      // Only a change goes to Rust (every press in a card asks again).
      if (typing.current === on) return;
      typing.current = on;
      if (!preview) onKeyboard?.(on, back);
    },
    [preview, onKeyboard],
  );
  const keyboardRef = useRef(keyboard);
  keyboardRef.current = keyboard;
  const keyboards = useRef(new Map<string, (on: boolean, back?: boolean) => void>());
  /** The keyboard for one part of the dock; the same function each time (effects that give the
   * keyboard back when they end must not run again on every render). */
  const keyboardFor = (source: string) => {
    let ask = keyboards.current.get(source);
    if (!ask) {
      ask = (on, back) => {
        if (!on && keysFrom.current !== null && keysFrom.current !== source) return;
        keyboardRef.current(on, back);
        if (on) keysFrom.current = source;
      };
      keyboards.current.set(source, ask);
    }
    return ask;
  };
  // The drag lives in a ref (handlers read it at once, never from an older render) and is
  // drawn from state.
  const dragRef = useRef<Drag | null>(null);
  const [drag, setDragState] = useState<Drag | null>(null);
  const setDrag = useCallback((next: Drag | null) => {
    dragRef.current = next;
    setDragState(next);
  }, []);
  // Right after a drop the icons take their new places without sliding there from the old ones.
  const [settling, setSettling] = useState(false);
  const [statusBusy, setStatusBusy] = useState(false);
  // The click that ends a drag must not also start the app.
  const dragged = useRef(false);

  // The clock ticks once a minute (once a second with seconds): nothing else moves at rest.
  useEffect(() => {
    if (now) {
      setClock(now);
      return;
    }
    let timer: ReturnType<typeof setTimeout>;
    const tick = () => {
      const at = new Date();
      setClock(at);
      timer = setTimeout(tick, look.seconds ? 1000 - at.getMilliseconds() + 5 : 60_000 - (at.getSeconds() * 1000 + at.getMilliseconds()) + 20);
    };
    tick();
    return () => clearTimeout(timer);
  }, [now, look.seconds]);

  // The pointer left (the window stopped getting its events): everything settles.
  useEffect(() => {
    setPointer(null);
    setTip(null);
    setMenu(null);
    setStack(null);
    setDrag(null);
    setWidgetDrag(null);
    setTuning(null);
    if (!typing.current && !holding.current) {
      setCard(null);
      setFinding(null);
    }
  }, [pointerGone, setDrag, setWidgetDrag]);

  // A card that was typed in gives the keyboard back once it closes; a removed widget's card closes.
  useEffect(() => {
    if (!card && finding === null && typing.current) keyboard(false);
    if (card && !widgets.some((w) => w.id === card.id)) setCard(null);
  }, [card, finding, widgets, keyboard]);
  const knownWidgets = useRef(widgets.map((w) => ({ id: w.id, kind: w.kind })));
  useEffect(() => {
    const now = widgets.map((w) => w.id);
    const gone = knownWidgets.current.filter((w) => !now.includes(w.id));
    if (!preview && gone.length) {
      dropWidgetData(gone.map((w) => w.id));
      for (const w of gone) if (!widgets.some((other) => other.kind === w.kind)) dockWidget(w.kind)?.onRemove?.();
    }
    knownWidgets.current = widgets.map((w) => ({ id: w.id, kind: w.kind }));
  }, [widgets, preview]);
  // Into edit mode: nothing else stays open.
  useEffect(() => {
    if (!editing) return;
    setCard(null);
    setFinding(null);
    setMenu(null);
    setStack(null);
    setTuning(null);
  }, [editing]);

  useEffect(() => {
    if (!settling) return;
    let second = 0;
    const first = requestAnimationFrame(() => (second = requestAnimationFrame(() => setSettling(false))));
    return () => {
      cancelAnimationFrame(first);
      cancelAnimationFrame(second);
    };
  }, [settling]);

  const occupied = menu !== null || stack !== null || card !== null || finding !== null || tuning !== null || editing || Boolean(drag?.moving) || Boolean(widgetDrag) || statusBusy;
  // An open app's windows show after a moment on its icon, unless something else is open.
  const peek = useDockPreview({ native: preview ? undefined : previews, blocked: occupied, gone: pointerGone, vertical });
  const busy = occupied || peek.open;
  useEffect(() => {
    onBusy?.(busy);
  }, [busy, onBusy]);

  // A menu or the downloads close with Escape or a press anywhere else.
  useEffect(() => {
    if (!menu && stack === null && !card && finding === null && !tuning && !editing) return;
    const somethingOpen = Boolean(menu || stack !== null || card || finding !== null || tuning);
    const close = (event: Event) => {
      if (event instanceof KeyboardEvent) {
        if (event.key !== "Escape") return;
        setMenu(null);
        setStack(null);
        setCard(null);
        setFinding(null);
        setTuning(null);
        // Escape with nothing open ends the edit mode.
        if (!somethingOpen) onEditing?.(false);
        return;
      }
      const target = event.target as Element | null;
      if (!target?.closest?.(".nova-dock-menu, .nova-dock-stack, [data-stack-toggle], .nova-dock-card, [data-widget], [data-find-toggle]")) {
        setMenu(null);
        setStack(null);
        setCard(null);
        setFinding(null);
        setTuning(null);
      }
      // A press beside the dock (and its drawer) ends the edit mode.
      if (editing && !target?.closest?.(".nova-dock")) onEditing?.(false);
    };
    // Typing in a card, then away to another window: the card closes (the keyboard goes back).
    const away = () => {
      if (!typing.current) return;
      setCard(null);
      setFinding(null);
    };
    window.addEventListener("keydown", close);
    window.addEventListener("pointerdown", close, true);
    window.addEventListener("blur", away);
    return () => {
      window.removeEventListener("keydown", close);
      window.removeEventListener("pointerdown", close, true);
      window.removeEventListener("blur", away);
    };
  }, [menu, stack, card, finding, tuning, editing, onEditing]);

  const measure = useCallback(() => {
    const cells = row.current ? [...row.current.querySelectorAll<HTMLElement>("[data-dock-app]")] : [];
    // Where each icon sits at rest, so growing icons don't move the targets they grow from.
    setCenters(cells.map((cell) => (vertical ? cell.offsetTop + cell.offsetHeight / 2 : cell.offsetLeft + cell.offsetWidth / 2)));
  }, [vertical]);
  const layout = apps.map((app) => `${app.id}:${app.pinned === false ? 0 : 1}`).join("|");
  const widgetLayout = widgets.map((w) => `${w.id}:${w.zone}:${w.index}:${w.size}`).join("|");
  const stacksShown = JSON.stringify(stackShown);
  // The widget whose settings are open went away (removed, the studio): the panel goes too.
  useEffect(() => {
    if (tuning && !widgets.some((w) => w.id === tuning.id)) setTuning(null);
  }, [tuning, widgets]);
  useEffect(measure, [layout, widgetLayout, stacksShown, look.iconSize, look.spacing, look.labels, measure]);

  /** The dock's own pixels (the studio's stage scales it). */
  const scaleOf = (element: HTMLElement | null) => {
    const size = element ? (vertical ? element.offsetHeight : element.offsetWidth) : 0;
    const box = element?.getBoundingClientRect();
    const shown = box ? (vertical ? box.height : box.width) : 0;
    return size > 0 && shown > 0 ? shown / size : 1;
  };
  /** Where an element's middle is along the edge, in the dock's own pixels from its start. */
  const along = (element: Element) => {
    const box = element.getBoundingClientRect();
    const base = root.current?.getBoundingClientRect();
    if (!base) return 0;
    const scale = scaleOf(root.current);
    return vertical ? (box.top + box.height / 2 - base.top) / scale : (box.left + box.width / 2 - base.left) / scale;
  };
  const onMove = (event: PointerEvent<HTMLDivElement>) => {
    // Not while an icon is dragged, nor under a menu: nothing grows behind it.
    if (!row.current || dragRef.current?.moving || menu || (event.target as Element).closest?.(".nova-dock-menu")) return;
    const box = row.current.getBoundingClientRect();
    const scale = scaleOf(row.current);
    setPointer(vertical ? (event.clientY - box.top) / scale : (event.clientX - box.left) / scale);
  };

  const pinned = apps.filter((app) => app.pinned !== false);
  const draggable = !preview && Boolean(onReorder);
  // From one icon to the next (as laid out; as the look says before that).
  const measured = centers.length > 1 ? centers[1]! - centers[0]! : 0;
  const pitch = measured > 0 ? measured : look.iconSize * 1.05 + look.spacing + (look.labels && vertical ? LABEL : 0);
  /** How far a drag went along the edge, and away from it. */
  const alongOf = (current: Drag) => (vertical ? current.dy : current.dx);
  const awayOf = (current: Drag) => (look.position === "left" ? current.dx : look.position === "right" ? -current.dx : -current.dy);
  // Where each pinned app sits at rest: widgets may lie between apps, so not evenly (until measured: evenly).
  const even = centers.length < 2 || centers.every((center) => center === centers[0]);
  const pinnedAt = (index: number) => (even ? index * pitch : (centers[index] ?? index * pitch));
  const targetOf = (current: Drag | null) => {
    if (!current?.moving) return null;
    if (even) return dropIndex(current.from, alongOf(current), pitch, pinned.length);
    const at = pinnedAt(current.from) + alongOf(current);
    let best = 0;
    for (let i = 1; i < pinned.length; i++) if (Math.abs(pinnedAt(i) - at) < Math.abs(pinnedAt(best) - at)) best = i;
    return best;
  };
  const liftsOff = (current: Drag | null) => Boolean(current?.moving && onPin && awayOf(current) > look.iconSize * LIFT_OFF);
  const target = targetOf(drag);
  const liftingOff = liftsOff(drag);

  const startDrag = (event: PointerEvent<HTMLElement>, app: DockApp) => {
    // A press always starts fresh: a drop whose click never came can't swallow this one.
    dragged.current = false;
    if (!draggable || event.button !== 0 || app.pinned === false) return;
    const from = pinned.findIndex((p) => p.id === app.id);
    if (from < 0) return;
    try {
      // The drag keeps the pointer even past the icon (or the dock).
      event.currentTarget.setPointerCapture?.(event.pointerId);
    } catch {
      // A pointer the browser no longer knows: the drag works without it, within the icon.
    }
    setDrag({ id: app.id, from, x: event.clientX, y: event.clientY, dx: 0, dy: 0, moving: false });
  };
  const moveDrag = (event: PointerEvent<HTMLElement>) => {
    const drag = dragRef.current;
    if (!drag) return;
    // The button came up where the dock didn't hear it: the drag is over.
    if ((event.buttons & 1) === 0) {
      setDrag(null);
      return;
    }
    const scale = scaleOf(row.current);
    const dx = (event.clientX - drag.x) / scale;
    const dy = (event.clientY - drag.y) / scale;
    const moving = drag.moving || Math.hypot(dx, dy) > DRAG_START;
    if (moving && !drag.moving) {
      setTip(null);
      setPointer(null);
    }
    setDrag({ ...drag, dx, dy, moving });
  };
  const endDrag = (app: DockApp) => {
    const drag = dragRef.current;
    if (!drag) return;
    if (drag.moving) {
      dragged.current = true;
      const to = targetOf(drag);
      setSettling(true);
      if (liftsOff(drag)) unpin(app);
      else if (to !== null && to !== drag.from) onReorder?.(moved(pinned, drag.from, to).map((p) => p.id));
    }
    setDrag(null);
  };

  /** How far an icon steps aside for the one being dragged past it (or off the dock). */
  const shiftOf = (app: DockApp): number => {
    if (!drag?.moving || target === null || app.id === drag.id || app.pinned === false) return 0;
    const index = pinned.findIndex((p) => p.id === app.id);
    // To the place of the app before or after it (not a fixed step: a widget may lie between).
    const step = (to: number) => pinnedAt(to) - pinnedAt(index);
    if (liftingOff) return index > drag.from ? -liftStep : 0;
    if (drag.from < target && index > drag.from && index <= target) return step(index - 1);
    if (drag.from > target && index >= target && index < drag.from) return step(index + 1);
    return 0;
  };
  /** Taken off the dock, an app leaves its own room: what comes after it moves back by that. */
  const liftStep = (() => {
    if (!drag?.moving || !liftingOff) return pitch;
    const cell = row.current?.querySelector<HTMLElement>(`[data-dock-app][data-id="${CSS.escape(drag.id)}"]`);
    return cell ? (vertical ? cell.offsetHeight : cell.offsetWidth) + look.spacing : pitch;
  })();
  /** A widget among the apps after the one being taken off moves back with the apps. */
  const widgetShift = (w: DockWidget): CSSProperties | undefined => {
    if (!drag?.moving || !liftingOff || w.zone !== "apps" || w.index <= drag.from) return undefined;
    return (vertical ? { "--drag-y": `${-liftStep}px` } : { "--drag-x": `${-liftStep}px` }) as unknown as CSSProperties;
  };
  /** A pinned app comes off the dock; widgets among the apps stay next to the same apps. */
  const unpin = (app: DockApp) => {
    const from = pinned.findIndex((p) => p.id === app.id);
    onPin?.(app, false);
    if (from >= 0 && onWidgets && widgetsRef.current.some((w) => w.zone === "apps" && w.index > from)) saveWidgets(afterUnpin(widgetsRef.current, from));
  };
  /** Where the dragged icon is drawn: along the edge freely, away from it only (never into it). */
  const dragStyle = (current: Pick<Drag, "dx" | "dy">): CSSProperties => {
    if (look.position === "left") return { "--drag-x": `${Math.max(0, current.dx)}px`, "--drag-y": `${current.dy}px` } as CSSProperties;
    if (look.position === "right") return { "--drag-x": `${Math.min(0, current.dx)}px`, "--drag-y": `${current.dy}px` } as CSSProperties;
    return { "--drag-x": `${current.dx}px`, "--drag-y": `${Math.min(0, current.dy)}px` } as CSSProperties;
  };

  const showTip = (text: string, element: Element) => {
    if (!dragRef.current?.moving) setTip({ text, at: along(element) });
  };
  const openMenu = (event: MouseEvent<HTMLElement>, next: (at: number) => Menu) => {
    event.preventDefault();
    event.stopPropagation();
    setTip(null);
    setPointer(null);
    setStack(null);
    setCard(null);
    setFinding(null);
    setTuning(null);
    setMenu(next(along(event.currentTarget)));
  };

  // The demonstration: the pointer as if it rested on the middle app.
  const shownPointer = drag?.moving ? null : (pointer ?? (demo && centers.length ? centers[Math.floor(centers.length / 2)]! : null));
  const grown = magnification(centers, shownPointer, look);
  const { time, day } = clockParts(clock, look);
  const [clockMain, clockMore] = vertical ? clockLines(time) : [time, null];
  // Whatever popup is open stays inside the window (measured after each change), and at the
  // bottom a card or the drawer is never taller than the room above the bar.
  useLayoutEffect(() => {
    const dock = root.current;
    if (!dock) return;
    if (look.position === "bottom") dock.style.setProperty("--room", `${Math.max(140, Math.round(dock.getBoundingClientRect().top / scaleOf(dock) - 24))}px`);
    // At a side the window is as tall as the screen: the room above a bottom bar no longer applies.
    else dock.style.removeProperty("--room");
    keepPopupsInside(dock);
  });
  // A card or the drawer that changes its size inside (a month further, a city more): again. Not
  // one that is fading out (Leaving): the search going as a card comes would be watched instead.
  useLayoutEffect(() => {
    const popups = [...(root.current?.querySelectorAll(".nova-dock-card, .nova-dock-drawer") ?? [])].filter((popup) => !popup.closest("[data-leaving]"));
    if (!popups.length || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => keepPopupsInside(root.current));
    for (const popup of popups) observer.observe(popup);
    return () => observer.disconnect();
  }, [card, editing, finding]);

  // ---------------- widgets
  const dockData = useMemo(() => ({ system, apps }), [system, apps]);
  const lead = widgets.filter((w) => w.zone === "lead");
  const tail = widgets.filter((w) => w.zone === "tail");
  const sizeOf = (w: DockWidget, def: DockWidgetDefinition): DockWidgetSize => (vertical ? "s" : def.sizes.includes(w.size) ? w.size : def.defaultSize);
  const propsOf = (w: DockWidget, def: DockWidgetDefinition): DockWidgetProps => ({
    widget: w,
    config: { ...def.defaults, ...w.config },
    setConfig: (patch) => saveWidgets(widgetsRef.current.map((x) => (x.id === w.id ? { ...x, config: { ...x.config, ...patch } } : x))),
    size: sizeOf(w, def),
    vertical,
    preview,
    keyboard: keyboardFor(w.id),
    // Only its own card: a late close (after an app started) must not close another one opened meanwhile.
    closeCard: () => setCard((open) => (open?.id === w.id ? null : open)),
    hold,
  });
  /** The kinds already in the bar: each widget comes once. */
  const taken = new Set(widgets.map((w) => w.kind));
  const addWidget = (kind: string) => {
    const def = dockWidget(kind);
    if (def && onWidgets && !widgetsRef.current.some((w) => w.kind === kind)) saveWidgets([...widgetsRef.current, makeWidget(def.kind, def.defaultSize)]);
  };
  const lift = look.iconSize * LIFT_OFF;
  /** Where a widget dropped at the pointer would go, and how far from the bar the pointer is. */
  const barSpot = (clientX: number, clientY: number, id: string | null): { spot: DropSpot | null; away: number } => {
    const dock = root.current;
    if (!dock) return { spot: null, away: 0 };
    const box = dock.getBoundingClientRect();
    const scale = scaleOf(dock);
    const at = vertical ? (clientY - box.top) / scale : (clientX - box.left) / scale;
    const away = look.position === "left" ? (clientX - box.right) / scale : look.position === "right" ? (box.left - clientX) / scale : (box.top - clientY) / scale;
    return { spot: away < lift ? nearestSpot(dropSpots(dock, vertical, id), at) : null, away };
  };
  const grabWidget = (event: PointerEvent<HTMLElement>, id: string | null, kind: string) => {
    draggedWidget.current = false;
    if (event.button !== 0 || (event.target as Element).closest?.(".nova-dock-widget-x")) return;
    try {
      event.currentTarget.setPointerCapture?.(event.pointerId);
    } catch {
      // Without capture the drag still works over the element.
    }
    setWidgetDrag({ id, kind, x: event.clientX, y: event.clientY, dx: 0, dy: 0, moving: false, spot: null, removing: false, ghost: null });
  };
  const moveWidget = (event: PointerEvent<HTMLElement>) => {
    const current = widgetDragRef.current;
    if (!current) return;
    if ((event.buttons & 1) === 0) {
      setWidgetDrag(null);
      return;
    }
    const scale = scaleOf(root.current);
    const dx = (event.clientX - current.x) / scale;
    const dy = (event.clientY - current.y) / scale;
    if (!current.moving && Math.hypot(dx, dy) <= DRAG_START) return;
    const { spot, away } = barSpot(event.clientX, event.clientY, current.id);
    const box = root.current?.getBoundingClientRect();
    setTip(null);
    setWidgetDrag({
      ...current,
      dx,
      dy,
      moving: true,
      spot,
      removing: current.id !== null && away > lift,
      ghost: current.id === null && box ? { left: (event.clientX - box.left) / scale, top: (event.clientY - box.top) / scale } : null,
    });
  };
  const dropWidget = () => {
    const current = widgetDragRef.current;
    setWidgetDrag(null);
    if (!current || !onWidgets) return;
    const all = widgetsRef.current;
    // A click in the drawer: last in the bar.
    if (!current.moving) {
      if (current.id === null) addWidget(current.kind);
      return;
    }
    draggedWidget.current = true;
    if (current.id !== null) {
      const widget = all.find((w) => w.id === current.id);
      if (!widget) return;
      if (current.removing) saveWidgets(all.filter((w) => w.id !== widget.id));
      else if (current.spot) saveWidgets(placeWidget(stackOf(widget) ? unstack(all, widget.id) : all, { ...widget, config: Object.fromEntries(Object.entries(widget.config).filter(([key]) => key !== "_stack")) }, current.spot.slot));
      return;
    }
    const def = dockWidget(current.kind);
    if (def && current.spot && !all.some((w) => w.kind === def.kind)) saveWidgets(placeWidget(all, makeWidget(def.kind, def.defaultSize), current.spot.slot));
  };
  /** Every widget of a place, stacks drawn as one (the mouse wheel shows the next). */
  const renderWidgets = (list: readonly DockWidget[]) =>
    groupStacks(list).map((group, order) => {
      if (group.length === 1) return widgetCell(group[0]!, order);
      const id = stackOf(group[0]!)!;
      const shown = Math.min(stackShown[id] ?? 0, group.length - 1);
      return widgetCell(group[shown]!, order, { id, count: group.length, shown, others: group.filter((_, i) => i !== shown) });
    });
  const widgetCell = (w: DockWidget, order: number, stacked?: { id: string; count: number; shown: number; others: DockWidget[] }) => {
    const def = dockWidget(w.kind);
    if (!def) return null;
    const Tile = def.Tile;
    const moving = Boolean(widgetDrag?.moving && widgetDrag.id === w.id);
    const tune = tuneOf(w);
    return (
      <div
        className="nova-dock-widget"
        data-widget={w.id}
        data-zone={w.zone}
        data-kind={w.kind}
        data-size={sizeOf(w, def)}
        data-open={card?.id === w.id || undefined}
        data-dragged={moving || undefined}
        data-removing={(moving && widgetDrag?.removing) || undefined}
        data-style={tune.style === "glass" ? undefined : tune.style}
        data-stacked={stacked ? stacked.count : undefined}
        role={preview ? undefined : "button"}
        tabIndex={preview ? -1 : 0}
        aria-label={stacked ? `${def.name} (Stapel, ${stacked.shown + 1} von ${stacked.count})` : def.name}
        style={{ "--i": order, ...(tune.accent ? { "--dock-accent": tune.accent } : {}), ...(moving && widgetDrag ? dragStyle(widgetDrag) : widgetShift(w)) } as CSSProperties}
        key={stacked ? `stack-${stacked.id}` : w.id}
        onWheelCapture={
          stacked
            ? (event) => {
                // In a stack the wheel belongs to the stack (a timer under it doesn't turn).
                event.stopPropagation();
                const delta = event.deltaY || event.deltaX;
                // A touchpad sends a stream of small steps for one swipe: one widget further per
                // swipe (or wheel notch), not a spin through the whole stack.
                if (!delta || event.timeStamp - stackTurnedAt.current < STACK_TURN) return;
                stackTurnedAt.current = event.timeStamp;
                setTip(null);
                setStackShown((now) => ({ ...now, [stacked.id]: (stacked.shown + (delta > 0 ? 1 : stacked.count - 1)) % stacked.count }));
              }
            : undefined
        }
        onPointerEnter={(event: PointerEvent<HTMLElement>) => {
          if (!look.labels && !editing && card?.id !== w.id) showTip(stacked ? `${def.name} · Mausrad: nächstes` : def.name, event.currentTarget);
        }}
        onPointerLeave={() => setTip(null)}
        onPointerDown={(event: PointerEvent<HTMLElement>) => {
          // A press always starts fresh: a drag that ended elsewhere can't swallow this click.
          draggedWidget.current = false;
          if (editing && onWidgets) grabWidget(event, w.id, w.kind);
        }}
        onPointerMove={(event: PointerEvent<HTMLElement>) => widgetDragRef.current?.id === w.id && moveWidget(event)}
        onPointerUp={() => widgetDragRef.current?.id === w.id && dropWidget()}
        onPointerCancel={() => setWidgetDrag(null)}
        onClick={(event: MouseEvent<HTMLElement>) => {
          if (draggedWidget.current) {
            draggedWidget.current = false;
            return;
          }
          if (preview || editing || !def.Card) return;
          setTip(null);
          setMenu(null);
          setStack(null);
          setFinding(null);
          setTuning(null);
          const at = along(event.currentTarget);
          clearWidgetAlert(w.id);
          setCard((open) => (open?.id === w.id ? null : { id: w.id, at }));
        }}
        onKeyDown={(event) => {
          if ((event.key === "Enter" || event.key === " ") && def.Card && !editing && !preview) {
            event.preventDefault();
            setFinding(null);
            setTuning(null);
            clearWidgetAlert(w.id);
            setCard((open) => (open?.id === w.id ? null : { id: w.id, at: along(event.currentTarget) }));
          }
        }}
        onContextMenu={(event: MouseEvent<HTMLElement>) => {
          if (preview || !onWidgets) return;
          openMenu(event, (at) => ({ kind: "widget", widget: w, at }));
        }}
      >
        <WidgetGuard key={w.id} name={def.name} as="tile">
          <Tile {...propsOf(w, def)} />
        </WidgetGuard>
        <WidgetBadge id={w.id} />
        {stacked?.others.map((member) => (
          <WidgetBadge key={member.id} id={member.id} />
        ))}
        {stacked && stacked.others.length > 0 && (
          // The others of the stack keep running, unseen: a timer still rings, screen time still counts.
          <span className="nova-dock-stack-others" hidden>
            {stacked.others.map((member) => {
              const memberDef = dockWidget(member.kind);
              if (!memberDef) return null;
              const MemberTile = memberDef.Tile;
              return (
                <WidgetGuard key={member.id} name={memberDef.name} as="nothing">
                  <MemberTile {...propsOf(member, memberDef)} />
                </WidgetGuard>
              );
            })}
          </span>
        )}
        {stacked && (
          <span className="nova-dock-stack-dots" aria-hidden>
            {Array.from({ length: stacked.count }, (_, i) => (
              <i key={i} data-on={i === stacked.shown || undefined} />
            ))}
          </span>
        )}
        {look.labels && <span className="nova-dock-label">{def.name}</span>}
        {editing && (
          <button
            type="button"
            className="nova-dock-widget-x"
            aria-label={`${def.name} entfernen`}
            onPointerDown={(event) => event.stopPropagation()}
            onClick={(event) => {
              event.stopPropagation();
              saveWidgets(widgetsRef.current.filter((x) => x.id !== w.id));
            }}
          >
            ×
          </button>
        )}
        {moving && widgetDrag?.removing && <span className="nova-dock-lift">Entfernen</span>}
      </div>
    );
  };
  const appWidgetsBefore = (app: DockApp, index: number) => (app.pinned !== false ? widgetsAt(widgets, index, pinned.length) : index === firstOpen ? widgetsAt(widgets, pinned.length, pinned.length) : []);
  const firstOpen = apps.findIndex((app) => app.pinned === false);
  const corner = look.status && system;
  const music = look.music ? modules?.music : null;
  const weather = look.weather ? modules?.weather : null;
  const downloads = look.downloads ? (modules?.downloads ?? (preview ? null : { items: [] })) : null;
  const trash = look.trash ? (modules?.trash ?? (preview ? null : { items: 0 })) : null;
  const shelf = Boolean(downloads || trash);

  /** An icon on the shelf (downloads, recycle bin): sized and lit like the apps. */
  const shelfCell = (key: string, label: string, kind: "downloads" | "trash", glyph: ReactNode, onClick: (event: MouseEvent<HTMLElement>) => void, onMenu?: (event: MouseEvent<HTMLElement>) => void) => (
    <Press
      key={key}
      {...press}
      className="nova-dock-app"
      data-stack-toggle={kind === "downloads" || undefined}
      aria-label={label}
      onPointerEnter={(event: PointerEvent<HTMLElement>) => showTip(label, event.currentTarget)}
      onPointerLeave={() => setTip(null)}
      onClick={onClick}
      onContextMenu={onMenu}
    >
      <span className="nova-dock-icon">
        <span className="nova-dock-module" data-kind={kind}>
          {glyph}
        </span>
      </span>
      {look.labels && <span className="nova-dock-label">{label}</span>}
    </Press>
  );

  return (
    <DockDataContext.Provider value={dockData}>
      <div
        ref={root}
        className={["nova-dock", className].filter(Boolean).join(" ")}
        data-form={look.form}
        data-material={look.material}
        data-indicator={look.indicator}
        data-position={look.position}
        data-vertical={vertical || undefined}
        data-shadow={look.shadow}
        data-rim={look.rim || undefined}
        data-icon-shadow={look.iconShadow || undefined}
        data-reflection={look.reflection || undefined}
        data-monochrome={look.monochrome || undefined}
        data-wall={(wall && look.material !== "black") || undefined}
        data-solid={(solid && !wall) || undefined}
        data-nova={nova && nova.state !== "idle" ? nova.state : undefined}
        data-dragging={drag?.moving || undefined}
        data-settling={settling || undefined}
        data-editing={editing || undefined}
        style={{ ...dockVariables(look), "--nova-level": (nova?.level ?? 0).toFixed(3), ...style } as CSSProperties}
        aria-hidden={preview || undefined}
        onContextMenu={(event: MouseEvent<HTMLDivElement>) => {
          // The bar itself (not an app, a menu or a module): a way to the dock's workshop.
          if (preview || !onCustomize || (event.target as Element).closest?.("[data-dock-app], .nova-dock-menu, .nova-dock-stack, .nova-dock-pop, .nova-dock-card, .nova-dock-drawer, [data-widget], .nova-dock-tray")) return;
          event.preventDefault();
          const base = root.current?.getBoundingClientRect();
          const scale = scaleOf(root.current);
          const at = base ? (vertical ? (event.clientY - base.top) / scale : (event.clientX - base.left) / scale) : 0;
          setTip(null);
          setMenu({ kind: "dock", at });
        }}
      >
        <span className="nova-dock-pane" aria-hidden />
        {wall && look.material !== "black" && (
          <span className="nova-dock-glass" aria-hidden>
            <span className="nova-dock-wall" style={{ backgroundImage: `url("${wall.url}")`, backgroundSize: `${wall.width}px ${wall.height}px`, backgroundPosition: `${WALL_REACH - wall.x}px ${WALL_REACH - wall.y}px` }} />
          </span>
        )}
        {look.tint && <span className="nova-dock-tint" aria-hidden />}
        {look.form === "edge" && (
          <>
            <span className="nova-dock-ear" data-side="start" aria-hidden />
            <span className="nova-dock-ear" data-side="end" aria-hidden />
          </>
        )}
        <Press {...press} className="nova-dock-cell nova-dock-start" data-icon={look.startIcon} aria-label="Start" onClick={onStart}>
          {look.startIcon === "windows" ? <WindowsMark size={Math.round(look.iconSize * 0.5)} /> : <NovaMark size={Math.round(look.iconSize * 0.56)} />}
        </Press>
        {look.search && (
          <Press
            {...press}
            className={vertical ? "nova-dock-cell" : "nova-dock-search"}
            aria-label={vertical ? "Suchen" : undefined}
            data-find-toggle
            data-open={finding !== null || undefined}
            onClick={(event: MouseEvent<HTMLElement>) => {
              // NOVA's own search; Windows' would bring its taskbar search box up over the dock.
              if (!onFind || preview) {
                onSearch?.();
                return;
              }
              setTip(null);
              setMenu(null);
              setCard(null);
              setStack(null);
              setTuning(null);
              const at = along(event.currentTarget);
              setFinding((open) => (open === null ? at : null));
            }}
          >
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" aria-hidden>
              <circle cx="7" cy="7" r="4.6" />
              <path d="m10.6 10.6 3.2 3.2" />
            </svg>
            {!vertical && <span>Suchen</span>}
          </Press>
        )}
        {renderWidgets(lead)}
        <span className="nova-dock-mark" data-anchor="lead" aria-hidden />
        <div
          ref={row}
          className="nova-dock-apps"
          data-tracking={pointer !== null || undefined}
          role="toolbar"
          aria-label="Apps"
          aria-orientation={vertical ? "vertical" : "horizontal"}
          onPointerMove={onMove}
          onPointerEnter={measure}
          onPointerLeave={() => {
            setPointer(null);
            setTip(null);
          }}
        >
          {pinned.length === 0 && <span className="nova-dock-anchor" data-anchor="apps" aria-hidden />}
          {apps.flatMap((app, index) => {
            const { scale, lift } = grown[index] ?? { scale: 1, lift: 0 };
            const isDragged = Boolean(drag?.moving && drag.id === app.id);
            const shift = shiftOf(app);
            return [
              ...renderWidgets(appWidgetsBefore(app, index)),
              <Press
                key={app.id}
                {...press}
                data-dock-app
                data-id={app.id}
                data-pinned={app.pinned !== false || undefined}
                className="nova-dock-app"
                data-running={app.running || undefined}
                data-active={app.active || undefined}
                data-attention={(app.attention && !app.active) || undefined}
                data-hopping={hopping === app.id || undefined}
                data-dragged={isDragged || undefined}
                data-lifting={(isDragged && liftingOff) || undefined}
                data-first-open={index === firstOpen && firstOpen > 0 ? "" : undefined}
                aria-label={app.attention && !app.active ? `${app.name}, möchte Aufmerksamkeit` : app.running ? `${app.name}, geöffnet` : app.name}
                style={isDragged && drag ? dragStyle(drag) : shift ? ({ "--shift": `${shift}px` } as CSSProperties) : undefined}
                onPointerEnter={(event: PointerEvent<HTMLElement>) => {
                  if (!look.labels) showTip(app.name, event.currentTarget);
                  peek.enter(app, along(event.currentTarget));
                }}
                onPointerLeave={peek.leave}
                onPointerDown={(event: PointerEvent<HTMLElement>) => {
                  peek.close();
                  startDrag(event, app);
                }}
                onPointerMove={(event: PointerEvent<HTMLElement>) => {
                  if (dragRef.current?.id === app.id) moveDrag(event);
                }}
                onPointerUp={() => {
                  if (dragRef.current?.id === app.id) endDrag(app);
                }}
                onPointerCancel={() => setDrag(null)}
                onLostPointerCapture={() => {
                  // Normally after the drop (nothing left to do); otherwise the drag ends here.
                  if (dragRef.current?.id === app.id) setDrag(null);
                }}
                onClick={() => {
                  if (dragged.current) {
                    dragged.current = false;
                    return;
                  }
                  if (look.hop) setHopping(app.id);
                  onLaunch?.(app);
                }}
                onContextMenu={(event: MouseEvent<HTMLElement>) => {
                  if (preview || !(onPin || onCloseApp || onNewWindow)) return;
                  openMenu(event, (at) => ({ kind: "app", app, at }));
                }}
                onAnimationEnd={() => setHopping(null)}
              >
                <span className="nova-dock-icon" style={{ "--grow": scale.toFixed(3), "--lift": `${lift.toFixed(1)}px` } as CSSProperties}>
                  {typeof app.icon === "string" && app.icon ? <img src={app.icon} alt="" draggable={false} /> : app.icon ? app.icon : <Monogram name={app.name} />}
                </span>
                {look.labels && <span className="nova-dock-label">{app.name}</span>}
                {isDragged && liftingOff && <span className="nova-dock-lift">Lösen</span>}
              </Press>,
            ];
          })}
          {firstOpen < 0 && renderWidgets(widgetsAt(widgets, pinned.length, pinned.length))}
        </div>
        {shelf && (
          <div className="nova-dock-shelf">
            {downloads &&
              shelfCell("downloads", "Downloads", "downloads", <Download strokeWidth={2.2} aria-hidden />, (event) => {
                if (preview) return;
                setTip(null);
                setMenu(null);
                setCard(null);
                setFinding(null);
                const at = along(event.currentTarget);
                setStack((open) => (open === null ? at : null));
              })}
            {trash &&
              shelfCell(
                "trash",
                trash.items > 0 ? `Papierkorb, ${trash.items} ${trash.items === 1 ? "Element" : "Elemente"}` : "Papierkorb",
                "trash",
                <TrashIcon strokeWidth={1.9} aria-hidden className={trash.items > 0 ? "icon-on" : undefined} />,
                () => onModule?.({ module: "trash", action: "open" }),
                preview ? undefined : (event) => openMenu(event, (at) => ({ kind: "trash", at })),
              )}
          </div>
        )}
        {(tail.length > 0 || editing) && (
          <>
            <span className="nova-dock-mark" data-anchor="tail" aria-hidden />
            {renderWidgets(tail)}
          </>
        )}
        {music && (
          <div className="nova-dock-music" data-playing={music.playing || undefined} onPointerEnter={(event) => vertical && showTip(`${music.title} · ${music.artist}`, event.currentTarget)} onPointerLeave={() => setTip(null)}>
            <Press
              {...press}
              className="nova-dock-cell"
              style={{ width: "auto", height: "auto", background: "none" }}
              aria-label={music.playing ? `${music.title} pausieren` : `${music.title} abspielen`}
              onClick={() => onModule?.({ module: "music", action: "toggle" })}
            >
              {music.artwork ? <img className="nova-dock-cover" src={music.artwork} alt="" draggable={false} /> : <span className="nova-dock-cover" />}
            </Press>
            {!vertical && (
              <>
                <span className="nova-dock-music-text">
                  <b>{music.title}</b>
                  <span>{music.artist}</span>
                </span>
                <Press {...press} className="nova-dock-sys" aria-label={music.playing ? "Pause" : "Abspielen"} onClick={() => onModule?.({ module: "music", action: "toggle" })}>
                  {music.playing ? <Pause size={15} fill="currentColor" aria-hidden /> : <Play size={15} fill="currentColor" aria-hidden />}
                </Press>
                {music.canNext && (
                  <Press {...press} className="nova-dock-sys" aria-label="Nächster Titel" onClick={() => onModule?.({ module: "music", action: "next" })}>
                    <SkipForward size={15} fill="currentColor" aria-hidden />
                  </Press>
                )}
              </>
            )}
          </div>
        )}
        {weather && (
          <Press
            {...press}
            className="nova-dock-weather"
            aria-label={weather.place === null || weather.temperature === null ? "Wetter: Ort in den Live-Infos wählen" : `Wetter in ${weather.place}: ${Math.round(weather.temperature)}${weather.unit}, ${describeDockWeather(weather.code).label}`}
            onPointerEnter={(event: PointerEvent<HTMLElement>) => showTip(weather.place === null ? "Wetter: Ort in den Live-Infos wählen" : `${weather.place} · ${describeDockWeather(weather.code).label}`, event.currentTarget)}
            onPointerLeave={() => setTip(null)}
            onClick={() => onModule?.({ module: "weather" })}
          >
            {(() => {
              const Icon = describeDockWeather(weather.code, weather.isDay).icon ?? CloudSun;
              return <Icon aria-hidden />;
            })()}
            <span>{weather.temperature === null ? "Ort?" : `${Math.round(weather.temperature)}°`}</span>
          </Press>
        )}
        {corner && <DockStatus system={system} preview={preview} onVolume={onVolume} onOpen={onSystemOpen} onBusy={setStatusBusy} pointerGone={pointerGone} tray={tray} onTrayClick={onTrayClick} vertical={vertical} />}
        {look.clock && (
          <span className="nova-dock-clock" aria-label={`${time} Uhr${day ? `, ${day}` : ""}`}>
            <b>{clockMain}</b>
            {clockMore && <i>{clockMore}</i>}
            {day && <span>{day}</span>}
          </span>
        )}
        {onShowDesktop && !preview && <button type="button" className="nova-dock-desktop" aria-label="Desktop anzeigen" title="Desktop anzeigen" onClick={onShowDesktop} />}
        {tip && !menu && stack === null && !peek.open && (
          <span className="nova-dock-tip" style={{ "--at": `${tip.at}px` } as CSSProperties} role="tooltip">
            {tip.text}
          </span>
        )}
        <Leaving>
          {stack !== null && downloads && (
            <div className="nova-dock-stack" role="dialog" aria-label="Neueste Downloads" style={{ "--at": `${stack}px` } as CSSProperties}>
              <div className="nova-dock-stack-head">
                <span>Downloads</span>
                <button
                  type="button"
                  onClick={() => {
                    setStack(null);
                    onModule?.({ module: "downloads" });
                  }}
                >
                  Ordner öffnen
                </button>
              </div>
              {downloads.items.length ? (
                <div className="nova-dock-stack-grid">
                  {downloads.items.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      title={item.name}
                      onClick={() => {
                        setStack(null);
                        onModule?.({ module: "download", id: item.id });
                      }}
                    >
                      {item.icon ? <img src={item.icon} alt="" draggable={false} /> : <FileText className="nova-dock-file" aria-hidden />}
                      <span>{item.name}</span>
                    </button>
                  ))}
                </div>
              ) : (
                <p className="nova-dock-stack-empty">Noch keine Downloads.</p>
              )}
            </div>
          )}
        </Leaving>
        <Leaving>
          {finding !== null && onFind && onFindOpen && !preview && (
            <div className="nova-dock-card nova-dock-find-card" role="dialog" aria-label="Suchen" style={{ "--at": `${finding}px`, width: vertical ? SIDE_CARD(640) : 640 } as CSSProperties}>
              <DockFind onFind={onFind} onOpen={onFindOpen} keyboard={keyboardFor("find")} onClose={() => setFinding(null)} more={findMore} side={look.position} />
            </div>
          )}
        </Leaving>
        <Leaving>
          {card &&
            !preview &&
            (() => {
              const widget = widgets.find((w) => w.id === card.id);
              const def = widget ? dockWidget(widget.kind) : null;
              if (!widget || !def?.Card) return null;
              const CardView = def.Card;
              return (
                <div
                  className="nova-dock-card"
                  role="dialog"
                  aria-label={def.name}
                  data-kind={def.kind}
                  style={{ "--at": `${card.at}px`, width: vertical ? SIDE_CARD(def.cardWidth ?? 300) : (def.cardWidth ?? 300), ...(tuneOf(widget).accent ? { "--dock-accent": tuneOf(widget).accent } : {}) } as CSSProperties}
                >
                  <WidgetGuard key={widget.id} name={def.name} as="card">
                    <CardView {...propsOf(widget, def)} />
                  </WidgetGuard>
                  {onWidgets && (
                    <button
                      type="button"
                      className="nova-dock-card-tune"
                      aria-label={`${def.name} anpassen`}
                      title="Anpassen: Größe, Farbe, Kachel"
                      onClick={() => {
                        setCard(null);
                        setTuning({ id: widget.id, at: card.at });
                      }}
                    >
                      <Settings2 size={13} />
                    </button>
                  )}
                </div>
              );
            })()}
        </Leaving>
        {editing && !preview && (
          <WidgetDrawer taken={taken} onTyping={keyboardFor("drawer")} onAdd={addWidget} onGrab={(kind, event) => grabWidget(event, null, kind)} onMove={moveWidget} onDrop={dropWidget} onCancel={() => setWidgetDrag(null)} onDone={() => onEditing?.(false)} />
        )}
        {widgetDrag?.moving && widgetDrag.spot && <span className="nova-dock-drop" style={{ "--at": `${widgetDrag.spot.at}px` } as CSSProperties} aria-hidden />}
        {widgetDrag?.moving &&
          widgetDrag.ghost &&
          (() => {
            const def = dockWidget(widgetDrag.kind);
            return def ? (
              <span className="nova-dock-ghost" style={{ left: widgetDrag.ghost.left, top: widgetDrag.ghost.top }} data-landing={widgetDrag.spot ? "" : undefined} aria-hidden>
                <WidgetPicture definition={def} vertical={vertical} />
              </span>
            ) : null;
          })()}
        <Leaving>
          {tuning &&
            onWidgets &&
            !preview &&
            (() => {
              const widget = widgets.find((w) => w.id === tuning.id);
              const def = widget ? dockWidget(widget.kind) : null;
              if (!widget || !def) return null;
              const change = (patch: Partial<DockWidget>) => saveWidgets(widgetsRef.current.map((w) => (w.id === widget.id ? { ...w, ...patch } : w)));
              return (
                <WidgetTune
                  widget={widget}
                  definition={def}
                  vertical={vertical}
                  at={tuning.at}
                  canStack={stackNeighbour(widgets, widget.id) !== null}
                  onChange={({ size, accent, style }) => {
                    const config = { ...widget.config };
                    if (accent !== undefined) {
                      if (accent) config._accent = accent;
                      else delete config._accent;
                    }
                    if (style !== undefined) {
                      if (style === "glass") delete config._style;
                      else config._style = style;
                    }
                    change({ ...(size ? { size } : {}), config });
                  }}
                  onStack={() => saveWidgets(stackWithNeighbour(widgetsRef.current, widget.id))}
                  onUnstack={() => saveWidgets(unstack(widgetsRef.current, widget.id))}
                  onRemove={() => {
                    setTuning(null);
                    saveWidgets(widgetsRef.current.filter((w) => w.id !== widget.id));
                  }}
                />
              );
            })()}
        </Leaving>
        <Leaving>{peek.card}</Leaving>
        <Leaving>
          {menu && (
            <DockMenu
              menu={menu}
              vertical={vertical}
              onClose={() => setMenu(null)}
              onLaunch={onLaunch}
              onPin={onPin && ((app, keep) => (keep ? onPin(app, true) : unpin(app)))}
              onEdit={onEditing && onWidgets ? () => onEditing(true) : undefined}
              onWidgetSize={onWidgets && ((widget, size) => saveWidgets(widgetsRef.current.map((w) => (w.id === widget.id ? { ...w, size } : w))))}
              onWidgetRemove={onWidgets && ((widget) => saveWidgets(widgetsRef.current.filter((w) => w.id !== widget.id)))}
              onWidgetTune={onWidgets && ((widget, at) => setTuning({ id: widget.id, at }))}
              onNewWindow={onNewWindow}
              onCloseApp={onCloseApp}
              onCustomize={onCustomize}
              onModule={onModule}
            />
          )}
        </Leaving>
      </div>
    </DockDataContext.Provider>
  );
}

/** What a widget has to say, on its tile (see alertWidget). */
function WidgetBadge({ id }: { id: string }) {
  const alert = useWidgetAlert(id);
  if (!alert) return null;
  return (
    <span className="nova-dock-widget-badge" data-dot={alert.badge === true || undefined} aria-hidden>
      {alert.badge === true ? "" : alert.badge}
    </span>
  );
}

type MenuActions = Pick<DockViewProps, "onLaunch" | "onPin" | "onNewWindow" | "onCloseApp" | "onCustomize" | "onModule"> & {
  /** Into edit mode (widgets). */
  onEdit?: () => void;
  onWidgetSize?: (widget: DockWidget, size: DockWidgetSize) => void;
  onWidgetRemove?: (widget: DockWidget) => void;
  /** Its own settings (size, colour, tile, stack). */
  onWidgetTune?: (widget: DockWidget, at: number) => void;
};

/** The menus of a right-click: over an app (open it again, keep it or take it off, close it),
 * over the recycle bin (open, empty), over the bar itself (the dock's workshop). */
function DockMenu({ menu, vertical, onClose, onLaunch, onPin, onNewWindow, onCloseApp, onCustomize, onModule, onEdit, onWidgetSize, onWidgetRemove, onWidgetTune }: { menu: Menu; vertical: boolean; onClose: () => void } & MenuActions) {
  const item = (label: string, action: (() => void) | undefined, tone?: "danger", checked?: boolean) =>
    action && (
      <button
        key={label}
        type="button"
        role={checked === undefined ? "menuitem" : "menuitemradio"}
        aria-checked={checked}
        data-tone={tone}
        onClick={() => {
          onClose();
          action();
        }}
      >
        {label}
        {checked && <Check size={13} strokeWidth={3} className="nova-dock-menu-check" aria-hidden />}
      </button>
    );
  const style = { "--at": `${menu.at}px` } as CSSProperties;
  if (menu.kind === "dock") {
    return (
      <div className="nova-dock-menu" role="menu" aria-label="Dock" style={style}>
        <span className="nova-dock-menu-title">Dock</span>
        {item("Widgets hinzufügen …", onEdit)}
        {item("Dock gestalten …", onCustomize)}
      </div>
    );
  }
  if (menu.kind === "widget") {
    const def = dockWidget(menu.widget.kind);
    const current = def && def.sizes.includes(menu.widget.size) ? menu.widget.size : def?.defaultSize;
    return (
      <div className="nova-dock-menu" role="menu" aria-label={def?.name ?? "Widget"} style={style}>
        <span className="nova-dock-menu-title">{def?.name ?? "Widget"}</span>
        {def && def.sizes.length > 1 && !vertical && def.sizes.map((size) => item(SIZE_NAMES[size], onWidgetSize && (() => onWidgetSize(menu.widget, size)), undefined, size === current))}
        {item("Anpassen …", onWidgetTune && (() => onWidgetTune(menu.widget, menu.at)))}
        {item("Widgets bearbeiten …", onEdit)}
        {item("Entfernen", onWidgetRemove && (() => onWidgetRemove(menu.widget)), "danger")}
      </div>
    );
  }
  if (menu.kind === "trash") {
    return (
      <div className="nova-dock-menu" role="menu" aria-label="Papierkorb" style={style}>
        <span className="nova-dock-menu-title">Papierkorb</span>
        {item("Öffnen", onModule && (() => onModule({ module: "trash", action: "open" })))}
        {item("Leeren …", onModule && (() => onModule({ module: "trash", action: "empty" })), "danger")}
      </div>
    );
  }
  const { app } = menu;
  return (
    <div className="nova-dock-menu" role="menu" aria-label={app.name} style={style}>
      <span className="nova-dock-menu-title">{app.name}</span>
      {app.running ? item("Neues Fenster", onNewWindow && (() => onNewWindow(app))) : item("Öffnen", onLaunch && (() => onLaunch(app)))}
      {app.pinned === false ? item("Im Dock behalten", onPin && (() => onPin(app, true))) : item("Vom Dock lösen", onPin && (() => onPin(app, false)))}
      {app.running && item("Schließen", onCloseApp && (() => onCloseApp(app)), "danger")}
    </div>
  );
}
