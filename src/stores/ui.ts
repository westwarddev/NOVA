import { create } from "zustand";
import type { RouteId } from "@/app/navigation";
import { openingSpot, openingView, rememberRoute } from "@/app/opening";

export interface PluginPageRef {
  pluginId: string;
  pageId: string;
}

interface UiState {
  route: RouteId;
  paletteOpen: boolean;
  /** Settings section to scroll to once the Settings page is shown. */
  settingsSection: string | null;
  /** The plugin's page shown instead of the plugin list on the Plugins route. */
  pluginPage: PluginPageRef | null;
  /** Whether the panel with the sections under "Mehr" is open beside the rail. */
  moreOpen: boolean;
  /** The Design Studio's tab (or a part of one) to show once it opens (the dock's "Dock gestalten"). */
  designTab: string | null;
  /** The part of any other page to show once it opens ("duplicates" on Aufräumen); pages take it with `useSpot`. */
  spot: string | null;
  openDesign: (tab: string) => void;
  /** A page, and the part of it somebody is after: the command palette, the dock's search. */
  openAt: (route: RouteId, part?: string) => void;
  clearDesignTab: () => void;
  setMoreOpen: (open: boolean) => void;
  navigate: (route: RouteId) => void;
  setPaletteOpen: (open: boolean) => void;
  openSettings: (section: string) => void;
  clearSettingsSection: () => void;
  openPluginPage: (page: PluginPageRef) => void;
}

// A main window that came back from the tray opens where the last one was.
const opening = openingView();
const openingPart = openingSpot();

/** Session-only UI state (not persisted). */
export const useUi = create<UiState>()((set, get) => ({
  route: opening.route,
  paletteOpen: false,
  settingsSection: opening.settingsSection,
  pluginPage: null,
  moreOpen: false,
  designTab: opening.route === "design" ? openingPart : null,
  spot: opening.route === "design" ? null : openingPart,
  openDesign: (designTab) => set({ route: "design", designTab, pluginPage: null, moreOpen: false }),
  openAt: (route, part) => {
    if (part && route === "design") get().openDesign(part);
    else if (part && route === "settings") get().openSettings(part);
    else set({ route, spot: part || null, pluginPage: null, moreOpen: false });
  },
  clearDesignTab: () => set({ designTab: null }),
  setMoreOpen: (moreOpen) => set({ moreOpen }),
  // Going somewhere closes the panel under "Mehr"; the rail's "Mehr" says where you are.
  navigate: (route) => set({ route, spot: null, pluginPage: null, moreOpen: false }),
  setPaletteOpen: (paletteOpen) => set({ paletteOpen }),
  openSettings: (section) => set({ route: "settings", settingsSection: section, pluginPage: null }),
  clearSettingsSection: () => set({ settingsSection: null }),
  openPluginPage: (pluginPage) => set({ route: "plugins", pluginPage, moreOpen: false }),
}));

useUi.subscribe((state, previous) => {
  if (state.route !== previous.route) rememberRoute(state.route);
});
