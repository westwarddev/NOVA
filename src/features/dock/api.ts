import { callNative } from "@/lib/native";
import type { DockPrefs, DockWidget } from "./types";

/** The query that holds the dock's preferences in NOVA's main window. */
export const DOCK_PREFS_KEY = ["dock", "prefs"] as const;

export const dockStatus = () => callNative<DockPrefs>("dock_status");
export const configureDock = (prefs: DockPrefs) => callNative<DockPrefs>("dock_configure", { prefs });

/** An app on the dock; mirrors `DockAppView` in dock/apps.rs. */
export interface PinnedApp {
  id: string;
  name: string;
  /** A PNG data URL, or null. */
  icon: string | null;
  running: boolean;
  active: boolean;
  /** Pinned (else open only, after the pinned ones). */
  pinned: boolean;
}

export const DOCK_APPS_KEY = ["dock", "apps"] as const;

/** The widgets in the dock (the whole list); Rust keeps them and tells every window. */
export const setDockWidgets = (widgets: DockWidget[]) => callNative<DockPrefs>("dock_widgets_set", { widgets });
/** The dock's edit mode for its widgets; a dock that is off shows for a while for it. */
export const editDockWidgets = () => callNative<string>("dock_edit", { on: true });

/** Shows the dock on the desktop for a few seconds, above the taskbar (which stays). */
export const previewDock = (seconds: number) => callNative<string>("dock_preview", { seconds });
/** The dock's apps: pinned ones, then open ones, with their icons. */
export const dockApps = () => callNative<PinnedApp[]>("dock_apps");

/** Whether the user arranged the dock's apps (else they follow the taskbar's pins). */
export const DOCK_ARRANGED_KEY = ["dock", "arranged"] as const;
export const dockArranged = () => callNative<boolean>("dock_arranged");
/** The dock's apps follow the taskbar's pins again. */
export const resetDockApps = () => callNative<void>("dock_pins_reset");
