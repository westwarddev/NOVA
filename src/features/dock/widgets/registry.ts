import { claudeWidget, discordWidget, steamWidget, whatsappWidget } from "./builtin/apps";
import { clocksWidget } from "./builtin/clocks";
import { metronomeWidget, paletteWidget, pianoWidget, sketchWidget, symbolsWidget, vocabWidget, wordDayWidget } from "./builtin/creative";
import { clipboardWidget, newsWidget, screenTimeWidget } from "./builtin/daily";
import { batteryWidget, connectionWidget, pcWidget } from "./builtin/device";
import { sparkWidget } from "./builtin/fun";
import { capitalsWidget, mathquizWidget, oracleWidget, pairsWidget, snakeWidget, tictactoeWidget, wheelWidget } from "./builtin/games";
import { aquariumWidget, birthdaysWidget, convertWidget, passwordWidget, plantWidget, progressWidget, snowglobeWidget, workdayWidget } from "./builtin/life";
import { mailWidget } from "./builtin/mail";
import { playerWidget, skyWidget, weatherWidget } from "./builtin/media";
import { audioOutWidget, brightnessWidget, privacyWidget, quickWidget } from "./builtin/extra";
import { alarmWidget, foldersWidget, gameTimeWidget, qrWidget, shotsWidget } from "./builtin/extra-more";
import { diceWidget, reactionWidget, tickerWidget } from "./builtin/play";
import { noiseWidget, quoteWidget } from "./builtin/sound";
import { askNovaWidget, routinesWidget } from "./builtin/nova";
import { orreryWidget } from "./builtin/space";
import { cpuWidget, drivesWidget, gpuWidget, memoryWidget, networkWidget } from "./builtin/system";
import { calendarWidget, countdownWidget, focusWidget, stopwatchWidget, timerWidget, worldClockWidget } from "./builtin/time";
import { colorWidget, todoWidget, toolsWidget } from "./builtin/tools";
import { breathWidget, habitsWidget, waterWidget } from "./builtin/well";
import { calcWidget, noteWidget } from "./builtin/work";
import type { DockWidgetCategory, DockWidgetDefinition } from "./types";

function isWidget(value: unknown): value is DockWidgetDefinition {
  return typeof value === "object" && value !== null && "kind" in value && "Tile" in value && "category" in value;
}

/** The widget pack (2026-12-17): every file in builtin/pack brings its widgets along by itself. */
const PACK: readonly DockWidgetDefinition[] = Object.values(import.meta.glob<Record<string, unknown>>("./builtin/pack/*.tsx", { eager: true }))
  .flatMap((module) => Object.values(module))
  .filter(isWidget)
  .sort((a, b) => a.name.localeCompare(b.name, "de"));

/** The pack's widgets after the last one of their area, so the gallery stays sorted by area. */
function withPack(list: readonly DockWidgetDefinition[]): readonly DockWidgetDefinition[] {
  const all = [...list];
  for (const widget of PACK) {
    const last = all.map((w) => w.category).lastIndexOf(widget.category);
    if (last < 0) all.push(widget);
    else all.splice(last + 1, 0, widget);
  }
  return all;
}

const BUILT_IN: readonly DockWidgetDefinition[] = [
  // Apps
  claudeWidget,
  whatsappWidget,
  steamWidget,
  discordWidget,
  // Zeit & Fokus
  focusWidget,
  timerWidget,
  stopwatchWidget,
  worldClockWidget,
  clocksWidget,
  calendarWidget,
  countdownWidget,
  alarmWidget,
  // System
  cpuWidget,
  memoryWidget,
  gpuWidget,
  networkWidget,
  drivesWidget,
  pcWidget,
  connectionWidget,
  batteryWidget,
  quickWidget,
  privacyWidget,
  brightnessWidget,
  // Medien
  playerWidget,
  audioOutWidget,
  noiseWidget,
  // Infos
  weatherWidget,
  skyWidget,
  quoteWidget,
  newsWidget,
  progressWidget,
  birthdaysWidget,
  // Produktiv
  noteWidget,
  todoWidget,
  routinesWidget,
  askNovaWidget,
  mailWidget,
  clipboardWidget,
  shotsWidget,
  foldersWidget,
  qrWidget,
  calcWidget,
  colorWidget,
  toolsWidget,
  workdayWidget,
  convertWidget,
  passwordWidget,
  // Kreativ
  sketchWidget,
  paletteWidget,
  pianoWidget,
  metronomeWidget,
  symbolsWidget,
  // Lernen
  vocabWidget,
  wordDayWidget,
  orreryWidget,
  // Wohlbefinden
  breathWidget,
  waterWidget,
  habitsWidget,
  screenTimeWidget,
  // Spiele
  gameTimeWidget,
  snakeWidget,
  pairsWidget,
  tictactoeWidget,
  mathquizWidget,
  capitalsWidget,
  oracleWidget,
  wheelWidget,
  // Spaß
  sparkWidget,
  diceWidget,
  reactionWidget,
  tickerWidget,
  aquariumWidget,
  plantWidget,
  snowglobeWidget,
];

/** Every widget the dock knows, in the gallery's order (by area). */
export const DOCK_WIDGETS: readonly DockWidgetDefinition[] = withPack(BUILT_IN);

const BY_KIND = new Map(DOCK_WIDGETS.map((widget) => [widget.kind, widget]));

/** The newest widgets: marked "Neu" in the drawer and the gallery. */
export const NEW_KINDS: ReadonlySet<string> = new Set([...PACK.map((widget) => widget.kind), "privacy", "audioout", "brightness", "quick", "shots", "folders", "qr", "gametime", "alarm", "spark", "claude", "whatsapp", "steam", "discord", "routines", "asknova", "mail"]);

/** The widget of a kind (null for one this NOVA doesn't know, e.g. from a newer version). */
export function dockWidget(kind: string): DockWidgetDefinition | null {
  return BY_KIND.get(kind) ?? null;
}

/** The widgets a search and a category leave (both optional). */
export function findDockWidgets(query: string, category: DockWidgetCategory | null): DockWidgetDefinition[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return DOCK_WIDGETS.filter((widget) => {
    if (category && widget.category !== category) return false;
    const text = `${widget.name} ${widget.description} ${widget.keywords ?? ""}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}
