import type { LucideIcon } from "lucide-react";
import { AppsIcon, ChatsIcon, DesignIcon, FilesIcon, IslandIcon, MailIcon, MediaIcon, NewsIcon, NovaGlyph, PluginIcon, RoutineIcon, SettingsIcon, StartIcon, SystemIcon, TasksIcon, TidyIcon, WidgetsIcon } from "@/components/icons";

export type RouteId =
  | "home"
  | "design"
  | "cleanup"
  | "routines"
  | "system"
  | "apps"
  | "ai"
  | "mail"
  | "productivity"
  | "discord"
  | "live"
  | "media"
  | "files"
  | "plugins"
  | "island"
  | "studio"
  | "settings";

/**
 * Where a section lives (NOVA 2.0): "main" are the few the sidebar always shows, "more" the
 * others, folded under "Mehr", "design" the pages reached from Gestalten, "footer" the settings.
 */
export type NavGroup = "main" | "more" | "design" | "footer";

export interface NavItem {
  id: RouteId;
  label: string;
  icon: LucideIcon;
  description: string;
  group: NavGroup;
}

/** Single source of truth for the sidebar, command palette and route table. */
export const NAV_ITEMS: readonly NavItem[] = [
  { id: "home", label: "Start", icon: StartIcon, group: "main", description: "Alles Wichtige auf einen Blick" },
  { id: "design", label: "Gestalten", icon: DesignIcon, group: "main", description: "Looks, Farben, Island und Widgets an einem Ort" },
  { id: "cleanup", label: "Aufräumen", icon: TidyIcon, group: "main", description: "Was Platz frisst und was mit Windows startet" },
  { id: "routines", label: "Routinen", icon: RoutineIcon, group: "main", description: "Was NOVA von selbst erledigt und sich merkt" },
  { id: "system", label: "System", icon: SystemIcon, group: "more", description: "Hardware und Leistung, live" },
  { id: "apps", label: "Apps", icon: AppsIcon, group: "more", description: "Programme suchen, anheften und starten" },
  { id: "ai", label: "NOVA AI", icon: NovaGlyph, group: "more", description: "Dein KI-Assistent" },
  { id: "mail", label: "Mail", icon: MailIcon, group: "more", description: "Lesen, kurz zusammenfassen und antworten" },
  { id: "productivity", label: "Aufgaben & Notizen", icon: TasksIcon, group: "more", description: "Aufgaben, Projekte, Notizen und Kalender" },
  { id: "discord", label: "Discord", icon: ChatsIcon, group: "more", description: "NOVA schreibt und spricht für dich in Discord" },
  { id: "live", label: "Live-Infos", icon: NewsIcon, group: "more", description: "Wetter, Nachrichten und Infokarten" },
  { id: "media", label: "Medien", icon: MediaIcon, group: "more", description: "Steuere, was auf diesem PC läuft" },
  { id: "files", label: "Dateien", icon: FilesIcon, group: "more", description: "Lieblingsordner und Schnellzugriff" },
  { id: "plugins", label: "Plugins", icon: PluginIcon, group: "more", description: "Erweiterungen installieren und verwalten" },
  { id: "island", label: "NOVA Island", icon: IslandIcon, group: "design", description: "Gestalte die Island oben am Bildschirm" },
  { id: "studio", label: "Widget Studio", icon: WidgetsIcon, group: "design", description: "Widgets ansehen, einstellen und hinzufügen" },
  { id: "settings", label: "Einstellungen", icon: SettingsIcon, group: "footer", description: "Darstellung, Datenschutz und mehr" },
];

/** The heading of the folded group. */
export const MORE_LABEL = "Mehr";

/** The sections under "Mehr": the user may reorder and hide them. */
export const ORDERABLE_ROUTES: readonly RouteId[] = NAV_ITEMS.filter((item) => item.group === "more").map((item) => item.id);

/** Hidden until the user shows them again (Settings → Navigation). */
export const HIDDEN_BY_DEFAULT: readonly RouteId[] = ["media", "files"];

/**
 * Settings saved before 1.13: Discord takes Files' place in the user's own order, and Media
 * and Files are hidden (not removed).
 */
export function migrateNavigation(order: readonly RouteId[], hidden: readonly RouteId[]): { order: RouteId[]; hidden: RouteId[] } {
  const replaced = order
    .flatMap((id): RouteId[] => (id === "files" ? ["discord"] : id === "media" || id === "discord" ? [] : [id]))
    .filter((id) => ORDERABLE_ROUTES.includes(id));
  const missing = ORDERABLE_ROUTES.filter((id) => !replaced.includes(id));
  return { order: [...replaced, ...missing], hidden: [...new Set([...hidden, ...HIDDEN_BY_DEFAULT])] };
}

/** Sections the user may hide from the sidebar: the ones under "Mehr". */
export const CUSTOMIZABLE_ROUTES: readonly RouteId[] = ORDERABLE_ROUTES;

export interface SidebarGroups {
  /** Always shown, in this order. */
  main: NavItem[];
  /** Under "Mehr", in the user's order, without what they hid. */
  more: NavItem[];
  footer: NavItem[];
}

/** Applies the user's order and visibility preferences to the sidebar. */
export function resolveSidebar(order: readonly RouteId[], hidden: readonly RouteId[]): SidebarGroups {
  const rank = (id: RouteId) => {
    const index = order.indexOf(id);
    return index === -1 ? Number.MAX_SAFE_INTEGER : index;
  };
  return {
    main: NAV_ITEMS.filter((item) => item.group === "main"),
    more: NAV_ITEMS.filter((item) => item.group === "more" && !hidden.includes(item.id)).sort((a, b) => rank(a.id) - rank(b.id)),
    footer: NAV_ITEMS.filter((item) => item.group === "footer"),
  };
}

export function getNavItem(id: RouteId): NavItem {
  const item = NAV_ITEMS.find((i) => i.id === id);
  if (!item) throw new Error(`Unknown route: ${id}`);
  return item;
}

/** The sidebar entry a page belongs to: the pages reached from Gestalten light up Gestalten. */
export function sidebarEntry(id: RouteId): RouteId {
  return getNavItem(id).group === "design" ? "design" : id;
}

/** Whether a page lives under "Mehr", so the group opens when it is shown. */
export function isUnderMore(id: RouteId): boolean {
  return getNavItem(id).group === "more";
}
