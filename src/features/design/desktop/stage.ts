import { create } from "zustand";
import type { Heights } from "@/features/desktop/arrange";
import type { DockLook } from "@/features/dock/types";
import type { Area, DesktopDisplay, DesktopLayout } from "@/features/desktop/types";
import { MAIN_DISPLAY } from "@/features/desktop/types";
import type { Wall } from "@/features/desktop/wallpaper";

// What the Desktop tab and the studio's stage know of each other: which display is shown, which
// widget is picked, and an arrangement that is only pointed at.

interface DeskStage {
  display: string;
  picked: string | null;
  peek: DesktopLayout | null;
  /** How much room the widgets have on the stage: what is changed beside it counts in it. */
  room: Area | null;
  /** The cards' heights as the stage draws them. */
  heights: Heights;
  /** The stage's wallpaper as glass, for the small pictures beside it. */
  wall: Wall | null;
}

export const useDeskStage = create<DeskStage>(() => ({ display: MAIN_DISPLAY, picked: null, peek: null, room: null, heights: {}, wall: null }));
export const setDeskStage = (change: Partial<DeskStage>) => useDeskStage.setState(change);

/** The chosen display, or the main one while that one is gone. */
export const shownDisplay = (displays: readonly DesktopDisplay[], key: string): DesktopDisplay | null => displays.find((d) => d.key === key) ?? displays.find((d) => d.primary) ?? displays[0] ?? null;

/** The stage in its own pixels. */
export const STAGE = { w: 1280, h: 720 } as const;

/** What the stage's dock takes of its edge (stage px): as `DockLook::thickness` in dock.rs. */
function dockTakes(look: DockLook): { left: number; right: number; bottom: number } {
  const thick = look.iconSize + 2 * look.padding + (look.labels && look.position === "bottom" ? 14 : 0) + (look.form === "floating" ? look.gap : 0) + 4;
  return { left: 0, right: 0, bottom: 0, [look.position]: Math.max(48, thick) };
}

/** A display as the stage shows it: as wide as it is, in the stage's shape, with as much kept
 * free along its edges; the stage's dock is there even while Windows' taskbar still is. */
export function onStage(display: DesktopDisplay, dock?: DockLook): { width: number; height: number; free: { x: number; y: number }; room: Area } {
  const { width, free } = display;
  const height = Math.round((width * STAGE.h) / STAGE.w);
  const taken = dock && display.primary ? dockTakes(dock) : { left: 0, right: 0, bottom: 0 };
  const large = width / STAGE.w;
  const x = Math.max(free.x, Math.round(taken.left * large));
  const right = Math.max(width - free.x - free.w, Math.round(taken.right * large));
  const bottom = Math.max(display.height - free.y - free.h, Math.round(taken.bottom * large));
  return { width, height, free: { x, y: free.y }, room: { w: width - x - right, h: height - free.y - bottom } };
}
