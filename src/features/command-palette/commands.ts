import { Camera, Compass, Copy, HardDrive, RefreshCw, CircleCheck, type LucideIcon, SlidersHorizontal, Wallpaper } from "lucide-react";
import { AppsIcon, CrystalIcon, DesktopIcon, DockIcon, FilesIcon, IslandIcon, LayersIcon, RoutineIcon, SidebarIcon, StartIcon, StyleIcon, TalkIcon, TaskbarIcon, TasksIcon, TidyIcon, WidgetsIcon } from "@/components/icons";
import { queryClient } from "@/app/queryClient";
import { type AppEntry, appKeys, useAppPreferences } from "@/features/apps/api";
import { notify, notifyError } from "@/features/notifications/store";
import { relativeDueLabel } from "@/features/productivity/model";
import { useProductivity } from "@/features/productivity/store";
import { PROFILE_ICONS, useProfiles } from "@/features/profiles/store";
import { useTour } from "@/features/tour/store";
import { useUpdates } from "@/features/updates/store";
import { callNative, isDesktop as isDesktopRuntime } from "@/lib/native";
import { uiLocale } from "@/lib/time";
import { allWidgets } from "@/widgets/registry";
import { NAV_ITEMS, type RouteId } from "@/app/navigation";
import { shortcutKeys } from "@/app/shortcuts";
import { ACCENT_PRESETS, resolveAccentColor } from "@/design/accent";
import { LOOKS } from "@/design/looks";
import { useDashboard } from "@/features/dashboard/store";
import { isDesktop } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";

/** The palette's headings. */
export type CommandGroup = "Seiten" | "Gestalten" | "Aufräumen" | "Aktionen" | "Startseite" | "Profile" | "NOVA" | "Apps" | "Aufgaben" | "Widgets";

export interface Command {
  id: string;
  title: string;
  subtitle?: string;
  group: CommandGroup;
  icon: LucideIcon;
  /** Never shown: other words for it. The English names from NOVA 1.x stay here, so whoever types them still finds it. */
  keywords?: readonly string[];
  shortcut?: readonly string[];
  /** Only listed once the user types (large dynamic sources such as apps). */
  searchOnly?: boolean;
  run: () => void;
}

/** More words for the pages: their names in NOVA 1.x and what people call them. */
const PAGE_WORDS: Partial<Record<RouteId, readonly string[]>> = {
  home: ["home", "dashboard", "startseite", "übersicht"],
  design: ["design", "design studio", "appearance", "aussehen", "themes"],
  cleanup: ["clean up", "cleanup", "tidy", "storage", "speicherplatz", "putzen"],
  routines: ["routines", "automation", "automatisierung"],
  system: ["hardware", "monitor", "cpu", "ram", "gpu", "processes", "prozesse", "auslastung", "task-manager"],
  apps: ["programs", "programme", "launcher"],
  ai: ["assistant", "ki", "chat", "assistent"],
  mail: ["mail", "email", "e-mail", "inbox", "postfach"],
  productivity: ["productivity", "tasks", "todo", "notes", "calendar", "projects", "produktivität", "projekte", "kalender"],
  live: ["live", "weather", "news", "wetter", "nachrichten"],
  media: ["media", "music", "player", "musik", "lautstärke"],
  files: ["files", "folders", "ordner", "explorer"],
  plugins: ["extensions", "add-ons"],
  island: ["dynamic island"],
  studio: ["widgets", "gallery", "galerie"],
  settings: ["settings", "preferences", "options", "optionen"],
};

/** What NOVA 2.0 can do, each straight at its place: `part` is what the page opens on (`openAt`). */
const PLACES: readonly (Pick<Command, "title" | "subtitle" | "icon" | "keywords"> & { id: string; group: CommandGroup; route: RouteId; part: string })[] = [
  { id: "design.dock", title: "Dock gestalten", subtitle: "Form, Farbe, Symbole, Widgets und Verhalten", group: "Gestalten", icon: DockIcon, route: "design", part: "dock", keywords: ["customize dock", "design", "taskbar", "leiste", "apps", "symbole", "anpassen"] },
  { id: "design.island", title: "Island gestalten", subtitle: "Die Island oben am Bildschirm", group: "Gestalten", icon: IslandIcon, route: "design", part: "island", keywords: ["customize island", "design", "dynamic island", "nova island", "anpassen"] },
  { id: "design.desktop", title: "Desktop gestalten", subtitle: "Widgets und Icons auf deinem Desktop", group: "Gestalten", icon: DesktopIcon, route: "design", part: "desktop", keywords: ["customize desktop", "design", "wallpaper", "widgets", "icons", "hintergrund", "anpassen"] },
  { id: "design.taskbar", title: "Windows-Taskleiste anpassen", subtitle: "Ausrichtung, Look und was darauf liegt", group: "Gestalten", icon: TaskbarIcon, route: "design", part: "taskbar", keywords: ["customize windows taskbar", "design", "leiste", "gestalten", "start button", "durchsichtig"] },
  { id: "design.icons", title: "Glas-Icons", subtitle: "Deine Desktop-Symbole als Kacheln aus Glas", group: "Gestalten", icon: CrystalIcon, route: "design", part: "icons", keywords: ["glass icons", "icon pack", "symbole", "desktop", "design", "glas", "verknüpfungspfeile"] },
  { id: "design.folders", title: "Ordner färben", subtitle: "Farbe und Symbol für die Ordner auf dem Desktop", group: "Gestalten", icon: FilesIcon, route: "design", part: "folders", keywords: ["color folders", "folder icons", "ordnerfarben", "bunte ordner", "desktop", "design"] },
  { id: "design.start", title: "Startseite: Design wählen", subtitle: "Wie NOVA aussieht, wenn du es öffnest", group: "Gestalten", icon: StartIcon, route: "home", part: "design", keywords: ["start page design", "home design", "dashboard", "lounge", "konsole", "kiln", "karussell", "aussehen"] },
  { id: "cleanup.duplicates", title: "Doppelte Dateien finden", subtitle: "Gleiche Dateien aufspüren, eine bleibt immer", group: "Aufräumen", icon: Copy, route: "cleanup", part: "duplicates", keywords: ["find duplicate files", "duplikate", "kopien", "clean up", "platz"] },
  { id: "cleanup.desktop", title: "Desktop aufräumen", subtitle: "Dateien vom Desktop in deine Ordner einsortieren", group: "Aufräumen", icon: TidyIcon, route: "cleanup", part: "desktop", keywords: ["tidy desktop", "clean up", "sort files", "sortieren", "ordnung"] },
  { id: "cleanup.space", title: "Speicher ansehen", subtitle: "Welche Ordner den Platz brauchen", group: "Aufräumen", icon: HardDrive, route: "cleanup", part: "space", keywords: ["disk usage", "storage", "space", "festplatte", "speicherplatz", "platz", "laufwerk"] },
  { id: "routines.new", title: "Neue Routine", subtitle: "Was NOVA auf ein Wort oder von allein erledigt", group: "Aktionen", icon: RoutineIcon, route: "routines", part: "new", keywords: ["new routine", "automation", "anlegen", "erstellen", "automatisch"] },
  { id: "discord.screenshot", title: "Screenshot an Discord", subtitle: "Aufnehmen, schwärzen und in einen Kanal schicken", group: "Aktionen", icon: Camera, route: "discord", part: "screenshot", keywords: ["send screenshot to discord", "bildschirmfoto", "aufnahme", "senden", "teilen"] },
];

/**
 * Central command registry. Built when the palette opens so titles reflect
 * current state (the rail narrow or wide). Commands only call typed store
 * actions — nothing here executes arbitrary input.
 */
export function buildCommands(): Command[] {
  const settings = useSettings.getState();

  const navigation: Command[] = NAV_ITEMS.map((item) => ({
    id: `navigate.${item.id}`,
    title: `Gehe zu ${item.label}`,
    subtitle: item.description,
    group: "Seiten",
    icon: item.icon,
    keywords: [item.label, item.id, "go to", "navigate", "open", "öffnen", "seite", ...(PAGE_WORDS[item.id] ?? [])],
    shortcut: item.id === "settings" ? shortcutKeys("settings") : undefined,
    run: () => useUi.getState().navigate(item.id),
  }));

  const places = (group: CommandGroup): Command[] =>
    PLACES.filter((place) => place.group === group).map(({ route, part, ...command }) => ({ ...command, run: () => useUi.getState().openAt(route, part) }));

  const dashboard = useDashboard.getState();
  const dashboardCommands: Command[] = [
    {
      id: "dashboard.customize",
      title: "Startseite anpassen",
      subtitle: "Widgets hinzufügen, verschieben, in der Größe ändern und einstellen",
      group: "Startseite",
      icon: SlidersHorizontal,
      keywords: ["edit", "widgets", "arrange", "layout", "customize", "dashboard", "bearbeiten", "anordnen"],
      run: () => {
        useUi.getState().navigate("home");
        useDashboard.getState().setEditing(true);
      },
    },
    ...dashboard.layouts
      .filter((l) => l.id !== dashboard.activeId)
      .map(
        (l): Command => ({
          id: `dashboard.layout.${l.id}`,
          title: `Layout wechseln: ${l.name}`,
          group: "Startseite",
          icon: WidgetsIcon,
          keywords: ["dashboard", "profile", "layout", "startseite", "switch", "widgets", "anordnung"],
          run: () => {
            useDashboard.getState().setActive(l.id);
            useUi.getState().navigate("home");
          },
        }),
      ),
  ];

  const layout: Command[] = [
    {
      id: "layout.toggle-sidebar",
      title: settings.sidebarCollapsed ? "Namen in der Leiste zeigen" : "Leiste schmal machen",
      group: "NOVA",
      icon: SidebarIcon,
      keywords: ["navigation", "panel", "menu", "seitenleiste", "leiste", "sidebar", "collapse", "expand", "layout"],
      shortcut: shortcutKeys("sidebar"),
      run: () => useSettings.getState().toggleSidebar(),
    },
  ];

  const appearance: Command[] = [
    {
      id: "appearance.toggle-transparency",
      title: settings.transparency ? "Glas-Effekt ausschalten" : "Glas-Effekt einschalten",
      subtitle: "Flächen wie aus Milchglas",
      group: "Gestalten",
      icon: LayersIcon,
      keywords: ["transparency", "effects", "frosted", "glass", "blur", "performance", "opaque", "appearance", "transparenz", "durchsichtig", "milchglas", "deckend", "leistung"],
      run: () => useSettings.getState().setTransparency(!useSettings.getState().transparency),
    },
    ...(isDesktop()
      ? [
          {
            id: "appearance.accent.wallpaper",
            title: "Akzentfarbe: wie das Hintergrundbild",
            subtitle: "Nimmt die kräftigste Farbe deines Desktop-Hintergrunds",
            group: "Gestalten",
            icon: Wallpaper,
            keywords: ["color", "theme", "accent", "match wallpaper", "adaptive", "automatic", "background", "appearance", "farbe", "automatisch"],
            run: () => {
              const current = useSettings.getState().accent;
              useSettings.getState().setAccent({ kind: "wallpaper", color: resolveAccentColor(current) });
            },
          } satisfies Command,
        ]
      : []),
    ...ACCENT_PRESETS.map(
      (preset): Command => ({
        id: `appearance.accent.${preset.id}`,
        title: `Akzentfarbe: ${preset.name}`,
        group: "Gestalten",
        icon: StyleIcon,
        keywords: ["color", "theme", "accent", "appearance", "farbe", preset.id],
        run: () => useSettings.getState().setAccent({ kind: "preset", id: preset.id }),
      }),
    ),
    // A whole design by its name: color, background, glass and corners at once.
    ...LOOKS.map(
      (look): Command => ({
        id: `appearance.look.${look.id}`,
        title: `Look: ${look.label}`,
        subtitle: look.description,
        group: "Gestalten",
        icon: LayersIcon,
        keywords: ["look", "design", "theme", "appearance", "thema", "aussehen", look.id],
        run: () => useSettings.setState(look.settings),
      }),
    ),
  ];

  const profiles: Command[] = useProfiles.getState().profiles.map((p) => ({
    id: `profile.${p.id}`,
    title: `Profil wechseln: ${p.name}`,
    group: "Profile",
    icon: PROFILE_ICONS[p.kind],
    keywords: ["switch", "workspace", "profile", "mode", "modus", p.kind],
    run: () => useProfiles.getState().apply(p.id),
  }));

  const apps: Command[] = (queryClient.getQueryData<AppEntry[]>(appKeys.list) ?? []).map((app) => ({
    id: `app.${app.id}`,
    title: `${app.name} öffnen`,
    subtitle: app.category,
    group: "Apps",
    icon: AppsIcon,
    keywords: [app.name, "open", "launch", "start", "starten", "programm"],
    searchOnly: true,
    run: () => {
      useAppPreferences.getState().recordLaunch(app.id);
      callNative("app_launch", { id: app.id }).then(
        () => notify(`${app.name} öffnet sich`, { kind: "success" }),
        (error) => notifyError(`${app.name} ließ sich nicht öffnen`, error),
      );
    },
  }));

  const now = new Date();
  const tasks: Command[] = useProductivity
    .getState()
    .tasks.filter((t) => t.completedAt === null)
    .map((task) => ({
      id: `task.${task.id}`,
      title: `Erledigt: ${task.title}`,
      subtitle: task.dueDate ? `Fällig: ${relativeDueLabel(task, now, uiLocale(), settings.use24HourClock)}` : "Offene Aufgabe",
      group: "Aufgaben",
      icon: CircleCheck,
      keywords: ["complete", "done", "task", "todo", "aufgabe", "abhaken", task.title],
      searchOnly: true,
      run: () => {
        useProductivity.getState().toggleTask(task.id);
        notify(`„${task.title}“ erledigt`, { kind: "success" });
      },
    }));

  const widgets: Command[] = allWidgets().map((widget) => ({
    id: `widget.${widget.id}`,
    title: `Widget hinzufügen: ${widget.name}`,
    subtitle: widget.description,
    group: "Widgets",
    icon: WidgetsIcon,
    keywords: ["widget", "dashboard", "startseite", "add", "dazu", widget.name],
    searchOnly: true,
    run: () => {
      if (useDashboard.getState().addWidget(widget.id)) {
        useUi.getState().navigate("home");
        notify(`${widget.name} liegt jetzt auf deiner Startseite`, { kind: "success" });
      }
    },
  }));

  const maintenance: Command[] = isDesktopRuntime()
    ? [
        {
          id: "assistant.toggle",
          title: "Mit NOVA sprechen",
          subtitle: "NOVA hört in der Island zu",
          group: "NOVA",
          icon: TalkIcon,
          keywords: ["talk", "ask", "assistant", "ai", "ki", "island", "nova", "chat", "help", "hilfe", "sprechen", "gespräch", "fragen"],
          run: () => void callNative("assistant_toggle").catch((error: unknown) => notifyError("NOVA hat gerade nicht geantwortet", error)),
        },
        {
          id: "app.tour",
          title: "Einrichtung wiederholen",
          subtitle: "Look, Dock, Island, Sprechen und KI, Schritt für Schritt",
          group: "NOVA",
          icon: Compass,
          keywords: ["setup", "einrichten", "tour", "tutorial", "einführung", "intro", "help", "hilfe", "onboarding"],
          run: () => useTour.getState().start(),
        },
        {
          id: "app.check-updates",
          title: "Nach Updates suchen",
          subtitle: "Schaut jetzt, ob es eine neuere NOVA-Version gibt",
          group: "NOVA",
          icon: RefreshCw,
          keywords: ["check for updates", "update", "version", "upgrade", "release", "aktualisieren", "aktualisierung", "neueste"],
          run: () => {
            // Where the answer shows up.
            useUi.getState().openSettings("updates");
            void useUpdates.getState().check({ automatic: false });
          },
        },
      ]
    : [];

  const create: Command[] = [
    {
      id: "task.new",
      title: "Neue Aufgabe",
      subtitle: "Öffnet Aufgaben & Notizen",
      group: "Aktionen",
      icon: TasksIcon,
      keywords: ["new task", "add", "todo", "reminder", "hinzufügen", "anlegen", "erinnerung"],
      run: () => useUi.getState().navigate("productivity"),
    },
  ];

  return [...navigation, ...places("Gestalten"), ...appearance, ...places("Aufräumen"), ...create, ...places("Aktionen"), ...dashboardCommands, ...profiles, ...layout, ...maintenance, ...apps, ...tasks, ...widgets];
}
