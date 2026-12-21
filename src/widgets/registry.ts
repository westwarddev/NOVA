import { CalendarDays, Clock, CloudSun, HardDrive, Hourglass, MemoryStick, Network, Rocket, Zap } from "lucide-react";
import { ChipIcon, DesktopIcon, HelloIcon, MediaIcon, NewsIcon, RoutineIcon, SystemIcon, TasksIcon } from "@/components/icons";
import { GpuWidget } from "./builtin/GpuWidget";
import { NewsWidget, ProgressWidget, WeatherWidget } from "./builtin/LiveInfoWidgets";
import { MusicWidget } from "./builtin/MusicWidget";
import { NetworkWidget } from "./builtin/NetworkWidget";
import { QuickLaunchWidget } from "./builtin/QuickLaunchWidget";
import { RoutinesWidget } from "./builtin/RoutinesWidget";
import { SystemOverviewWidget } from "./builtin/SystemOverviewWidget";
import { TasksWidget } from "./builtin/TasksWidget";
import { CalendarWidget } from "./builtin/CalendarWidget";
import { AnalogClockWidget } from "./builtin/AnalogClockWidget";
import { CLOCK_FONT_FIELD, CLOCK_STYLE_FIELD } from "./builtin/clocks/time";
import { CLOCK_TIME_ZONES, ClockWidget, LOCAL_TIME_ZONE } from "./builtin/ClockWidget";
import { CpuWidget } from "./builtin/CpuWidget";
import { DeviceWidget } from "./builtin/DeviceWidget";
import { MemoryWidget } from "./builtin/MemoryWidget";
import { StorageWidget } from "./builtin/StorageWidget";
import { WelcomeWidget } from "./builtin/WelcomeWidget";
import { usePluginWidgets } from "./pluginRegistry";
import type { WidgetDefinition } from "./types";

/**
 * Trusted built-in widgets. Plugin widgets arrive through the permissioned,
 * isolated plugin API (`pluginRegistry.ts`) — never as unrestricted scripts.
 */
export const WIDGETS: readonly WidgetDefinition[] = [
  {
    id: "welcome",
    name: "Begrüßung",
    description: "Begrüßung, Datum, Uhr und deine wichtigsten Wege durch NOVA.",
    category: "overview",
    icon: HelloIcon,
    defaultSize: { w: 8, h: 3 },
    minSize: { w: 6, h: 2 },
    maxSize: { w: 12, h: 3 },
    dataSource: "system",
    configSchema: [
      CLOCK_STYLE_FIELD,
      CLOCK_FONT_FIELD,
      { type: "boolean", key: "showSeconds", label: "Sekunden zeigen", default: true },
      { type: "boolean", key: "showPulse", label: "PC-Status live", description: "Prozessor, Arbeitsspeicher und Laufzeit als kleine Marken.", default: true },
      { type: "boolean", key: "showActions", label: "Schnellzugriffe zeigen", description: "Routinen, Aufräumen und System, auf Kacheln mit drei Reihen Höhe.", default: true },
    ],
    component: WelcomeWidget,
  },
  {
    id: "clock",
    name: "Weltuhr",
    description: "Die Zeit in einer großen Stadt, neben deiner eigenen.",
    category: "time",
    icon: Clock,
    defaultSize: { w: 4, h: 2 },
    minSize: { w: 3, h: 2 },
    maxSize: { w: 6, h: 2 },
    dataSource: "local",
    configSchema: [
      CLOCK_STYLE_FIELD,
      CLOCK_FONT_FIELD,
      { type: "select", key: "timeZone", label: "Zeitzone", default: LOCAL_TIME_ZONE, options: CLOCK_TIME_ZONES },
      { type: "boolean", key: "showSeconds", label: "Sekunden zeigen", default: false },
    ],
    component: ClockWidget,
  },
  {
    id: "analog-clock",
    name: "Analoguhr",
    description: "Ein schlichtes Zifferblatt, für deine Zeit oder eine große Stadt.",
    category: "time",
    icon: Clock,
    defaultSize: { w: 3, h: 3 },
    minSize: { w: 3, h: 2 },
    maxSize: { w: 6, h: 6 },
    dataSource: "local",
    configSchema: [
      { type: "select", key: "timeZone", label: "Zeitzone", default: LOCAL_TIME_ZONE, options: CLOCK_TIME_ZONES },
      { type: "boolean", key: "showSeconds", label: "Sekunden zeigen", default: false },
      { type: "boolean", key: "showNumbers", label: "Zahlen zeigen", default: false },
    ],
    component: AnalogClockWidget,
  },
  {
    id: "calendar",
    name: "Kalender",
    description: "Monatsansicht mit Kalenderwoche und was heute ansteht.",
    category: "time",
    icon: CalendarDays,
    defaultSize: { w: 4, h: 5 },
    minSize: { w: 3, h: 4 },
    maxSize: { w: 8, h: 6 },
    dataSource: "local",
    configSchema: [
      {
        type: "select",
        key: "weekStart",
        label: "Erster Tag der Woche",
        default: "locale",
        options: [
          { value: "locale", label: "Automatisch" },
          { value: "monday", label: "Montag" },
          { value: "sunday", label: "Sonntag" },
        ],
      },
      { type: "boolean", key: "showWeekInfo", label: "Kalenderwoche und Tag des Jahres", default: true },
      { type: "boolean", key: "showToday", label: "Heute-Liste", description: "Fällige Aufgaben aus Aufgaben & Notizen, wenn die Kachel Platz hat.", default: true },
    ],
    component: CalendarWidget,
  },
  {
    id: "system-overview",
    name: "Systemübersicht",
    description: "Prozessor, Arbeitsspeicher und Windows-Laufwerk auf einen Blick.",
    category: "system",
    icon: SystemIcon,
    defaultSize: { w: 8, h: 2 },
    minSize: { w: 6, h: 2 },
    maxSize: { w: 12, h: 3 },
    dataSource: "system",
    configSchema: [{ type: "boolean", key: "showLines", label: "Verlauf als Linie", default: true }],
    component: SystemOverviewWidget,
  },
  {
    id: "routines",
    name: "Routinen",
    description: "Deine Routinen: wann sie laufen, und starten mit einem Klick.",
    category: "productivity",
    icon: RoutineIcon,
    defaultSize: { w: 8, h: 3 },
    minSize: { w: 4, h: 2 },
    maxSize: { w: 12, h: 5 },
    dataSource: "local",
    configSchema: [],
    component: RoutinesWidget,
  },
  {
    id: "cpu",
    name: "Prozessor",
    description: "Auslastung des Prozessors, live und mit Verlauf.",
    category: "system",
    icon: ChipIcon,
    defaultSize: { w: 4, h: 3 },
    minSize: { w: 3, h: 3 },
    maxSize: { w: 8, h: 4 },
    dataSource: "system",
    configSchema: [{ type: "boolean", key: "showChart", label: "Verlauf als Kurve", default: true }],
    component: CpuWidget,
  },
  {
    id: "memory",
    name: "Arbeitsspeicher",
    description: "Belegung von Arbeitsspeicher und Auslagerungsdatei.",
    category: "system",
    icon: MemoryStick,
    defaultSize: { w: 4, h: 3 },
    minSize: { w: 3, h: 3 },
    maxSize: { w: 6, h: 4 },
    dataSource: "system",
    configSchema: [{ type: "boolean", key: "showPageFile", label: "Auslagerungsdatei zeigen", default: true }],
    component: MemoryWidget,
  },
  {
    id: "gpu",
    name: "Grafik",
    description: "Auslastung und Speicher der Grafikkarte, soweit der Treiber sie meldet.",
    category: "system",
    icon: Zap,
    defaultSize: { w: 4, h: 3 },
    minSize: { w: 3, h: 3 },
    maxSize: { w: 8, h: 4 },
    dataSource: "system",
    configSchema: [{ type: "boolean", key: "showChart", label: "Verlauf als Kurve", default: true }],
    component: GpuWidget,
  },
  {
    id: "network",
    name: "Netzwerk",
    description: "Download und Upload, live.",
    category: "system",
    icon: Network,
    defaultSize: { w: 4, h: 3 },
    minSize: { w: 3, h: 2 },
    maxSize: { w: 8, h: 4 },
    dataSource: "system",
    configSchema: [{ type: "boolean", key: "showChart", label: "Verlauf als Kurve", default: true }],
    component: NetworkWidget,
  },
  {
    id: "device",
    name: "Dieses Gerät",
    description: "Gerätename, Windows-Version, Hardware und Laufzeit.",
    category: "system",
    icon: DesktopIcon,
    defaultSize: { w: 4, h: 3 },
    minSize: { w: 3, h: 3 },
    maxSize: { w: 6, h: 4 },
    dataSource: "system",
    configSchema: [
      {
        type: "boolean",
        key: "showDeviceName",
        label: "Gerätenamen zeigen",
        description: "Schalte das aus, bevor du deinen Bildschirm teilst.",
        default: true,
      },
    ],
    component: DeviceWidget,
  },
  {
    id: "storage",
    name: "Speicher",
    description: "Größe und freier Platz jedes Laufwerks.",
    category: "system",
    icon: HardDrive,
    defaultSize: { w: 8, h: 2 },
    minSize: { w: 4, h: 2 },
    maxSize: { w: 12, h: 4 },
    dataSource: "system",
    configSchema: [{ type: "boolean", key: "showRemovable", label: "Auch Wechseldatenträger zeigen", default: true }],
    component: StorageWidget,
  },
  {
    id: "tasks",
    name: "Aufgaben heute",
    description: "Überfällige und heute fällige Aufgaben, mit Schnelleingabe.",
    category: "productivity",
    icon: TasksIcon,
    defaultSize: { w: 4, h: 3 },
    minSize: { w: 3, h: 2 },
    maxSize: { w: 6, h: 5 },
    dataSource: "local",
    configSchema: [{ type: "boolean", key: "showQuickAdd", label: "Schnelleingabe zeigen", default: true }],
    component: TasksWidget,
  },
  {
    id: "quick-launch",
    name: "Schnellstart",
    description: "Deine Lieblings-Apps oder die zuletzt benutzten, mit einem Klick.",
    category: "productivity",
    icon: Rocket,
    defaultSize: { w: 4, h: 2 },
    minSize: { w: 3, h: 2 },
    maxSize: { w: 12, h: 3 },
    dataSource: "local",
    configSchema: [
      {
        type: "select",
        key: "source",
        label: "Zeigen",
        default: "favorites",
        options: [
          { value: "favorites", label: "Favoriten" },
          { value: "recent", label: "Zuletzt benutzt" },
        ],
      },
    ],
    component: QuickLaunchWidget,
  },
  {
    id: "music",
    name: "Läuft gerade",
    description: "Cover und Steuerung für das, was gerade läuft.",
    category: "media",
    icon: MediaIcon,
    defaultSize: { w: 4, h: 2 },
    minSize: { w: 4, h: 2 },
    maxSize: { w: 8, h: 3 },
    dataSource: "system",
    configSchema: [],
    component: MusicWidget,
  },
  {
    id: "weather",
    name: "Wetter",
    description: "Das Wetter jetzt und die nächsten drei Tage, von Open-Meteo.",
    category: "information",
    icon: CloudSun,
    defaultSize: { w: 4, h: 3 },
    minSize: { w: 3, h: 3 },
    maxSize: { w: 6, h: 4 },
    dataSource: "network",
    configSchema: [],
    component: WeatherWidget,
  },
  {
    id: "news",
    name: "Schlagzeilen",
    description: "Das Neueste aus deinen Feeds.",
    category: "information",
    icon: NewsIcon,
    defaultSize: { w: 4, h: 3 },
    minSize: { w: 3, h: 2 },
    maxSize: { w: 8, h: 6 },
    dataSource: "network",
    configSchema: [],
    component: NewsWidget,
  },
  {
    id: "progress",
    name: "Fortschritt",
    description: "Wie viel von Tag, Woche, Monat und Jahr schon vorbei ist.",
    category: "time",
    icon: Hourglass,
    defaultSize: { w: 4, h: 2 },
    minSize: { w: 3, h: 2 },
    maxSize: { w: 6, h: 3 },
    dataSource: "local",
    configSchema: [],
    component: ProgressWidget,
  },
];

/** Built-in widgets, then those of enabled plugins. */
export function allWidgets(): readonly WidgetDefinition[] {
  return [...WIDGETS, ...usePluginWidgets.getState().widgets];
}

export function getWidget(id: string): WidgetDefinition | undefined {
  return allWidgets().find((widget) => widget.id === id);
}
