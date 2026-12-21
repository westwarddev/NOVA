import { createContext, useContext } from "react";
import { SAMPLE_DOCK_APPS, SAMPLE_DOCK_SYSTEM } from "../sampleApps";
import type { DockApp, DockSystem } from "../types";

/** What the dock knows that widgets may show: its system corner and its apps (which is in front). */
export interface DockData {
  system: DockSystem | null;
  apps: readonly DockApp[];
}

/** Outside a dock (the gallery) widgets show a sample PC. */
export const DockDataContext = createContext<DockData>({ system: SAMPLE_DOCK_SYSTEM, apps: SAMPLE_DOCK_APPS });

export function useDockSystem(): DockSystem | null {
  return useContext(DockDataContext).system;
}

export function useDockApps(): readonly DockApp[] {
  return useContext(DockDataContext).apps;
}
