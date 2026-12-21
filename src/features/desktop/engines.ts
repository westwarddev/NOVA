import type { DesktopStatus, DesktopWidget } from "./types";

// Some of the dock's widgets do something by themselves: they ring, count, congratulate. Their
// tile does it. On the desktop the tile runs unseen, in one window only (`runs`: the dock's
// where the same widget is in the dock, else one display's), so nothing rings or counts twice.

/** Goes on while nobody can see the desktop: it would ring too late, or count nothing. */
const GOES_ON: ReadonlySet<string> = new Set(["timer", "focus", "alarm", "workday", "screentime", "gametime"]);
/** Only worth it while someone looks. */
const WHILE_SEEN: ReadonlySet<string> = new Set(["birthdays", "plant", "spark"]);

/** The widgets of a display whose tile must run in its window now. */
export function enginesOf(widgets: readonly DesktopWidget[], status: Pick<DesktopStatus, "runs">, display: string, awake: boolean): DesktopWidget[] {
  return widgets.filter((widget) => status.runs[widget.kind] === display && (GOES_ON.has(widget.kind) || (awake && WHILE_SEEN.has(widget.kind))));
}

/** Whether something must go on in it while it can't be seen (its window may not stop then). */
export const goesOn = (widgets: readonly DesktopWidget[], status: Pick<DesktopStatus, "runs">, display: string) => enginesOf(widgets, status, display, false).length > 0;

/** Widgets that show something of the PC's corner (network, volume, battery). */
const SYSTEM: ReadonlySet<string> = new Set(["connection", "battery", "audioout", "qr"]);
/** Those that follow which app is in front, and those that only show the apps' icons. */
const APP_IN_FRONT: ReadonlySet<string> = new Set(["screentime", "spark"]);
const APP_ICONS: ReadonlySet<string> = new Set(["player", "cpu", "memory", "gpu"]);

/** What these widgets want to know about the PC, and how often (ms). Null: nothing. */
export function pcNeeds(kinds: readonly string[]): { apps: boolean; every: number } | null {
  if (kinds.some((kind) => APP_IN_FRONT.has(kind))) return { apps: true, every: 5000 };
  const system = kinds.some((kind) => SYSTEM.has(kind));
  const icons = kinds.some((kind) => APP_ICONS.has(kind));
  return system || icons ? { apps: icons, every: system ? 8000 : 30_000 } : null;
}
