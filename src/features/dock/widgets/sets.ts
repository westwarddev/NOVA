import type { DockWidget, DockWidgetSize } from "../types";
import { dockWidget } from "./registry";
import { makeWidget } from "./runtime";

/** Ready-made mixes of widgets: one click fills the dock with what fits a day like that. */
export const WIDGET_SETS: readonly { id: string; name: string; mood: string; widgets: readonly (readonly [string, DockWidgetSize])[] }[] = [
  { id: "gamer", name: "Gamer", mood: "Leistung im Blick, Reflexe geschärft", widgets: [["steam", "m"], ["discord", "s"], ["gametime", "s"], ["gpu", "s"], ["cpu", "s"], ["player", "l"]] },
  { id: "study", name: "Studium", mood: "Lernen in Runden, nichts vergessen", widgets: [["focus", "m"], ["todo", "m"], ["vocab", "s"], ["calendar", "s"], ["calc", "s"], ["noise", "s"]] },
  { id: "office", name: "Büro", mood: "Termine, Zeitzonen, Feierabend", widgets: [["calendar", "s"], ["todo", "m"], ["routines", "s"], ["asknova", "s"], ["clipboard", "s"], ["workday", "m"], ["weather", "m"]] },
  { id: "dev", name: "Entwickler", mood: "Claude, Kaffee und Fokus", widgets: [["claude", "m"], ["focus", "m"], ["cpu", "s"], ["memory", "s"], ["clipboard", "s"], ["asknova", "s"]] },
  { id: "social", name: "In Kontakt", mood: "Freunde und Chats mit einem Klick", widgets: [["whatsapp", "m"], ["discord", "s"], ["birthdays", "s"], ["player", "m"], ["weather", "s"]] },
  { id: "cozy", name: "Gemütlich", mood: "Ein bisschen Leben im Dock", widgets: [["spark", "s"], ["aquarium", "m"], ["snowglobe", "s"], ["noise", "s"], ["quote", "l"]] },
  { id: "creative", name: "Kreativ", mood: "Skizzen, Farben, Musik", widgets: [["sketch", "m"], ["palette", "m"], ["colorpick", "s"], ["piano", "s"], ["metronome", "s"]] },
  { id: "games", name: "Spielzimmer", mood: "Kleine Spiele für zwischendurch", widgets: [["snake", "s"], ["pairs", "s"], ["tictactoe", "s"], ["mathquiz", "s"], ["wheel", "s"], ["oracle", "s"]] },
  { id: "learn", name: "Lernen", mood: "Jeden Tag ein bisschen klüger", widgets: [["vocab", "m"], ["wordday", "m"], ["capitals", "s"], ["orrery", "s"], ["focus", "m"]] },
  { id: "calm", name: "Minimal", mood: "Nur das Nötigste", widgets: [["calendar", "s"], ["weather", "s"], ["battery", "s"]] },
];

/** A set as widgets for the bar: the ones this NOVA knows, each once, in their sizes. */
export function widgetsOfSet(id: string): DockWidget[] {
  const set = WIDGET_SETS.find((s) => s.id === id);
  if (!set) return [];
  const seen = new Set<string>();
  return set.widgets.flatMap(([kind, size]) => {
    const definition = dockWidget(kind);
    if (!definition || seen.has(kind)) return [];
    seen.add(kind);
    return [makeWidget(kind, definition.sizes.includes(size) ? size : definition.defaultSize)];
  });
}
