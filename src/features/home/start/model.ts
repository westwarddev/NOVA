import type { GameSource, LibraryGame } from "./api";

/** The Start screen's looks, for everyone to choose from; "overview" is the widget dashboard. Hints fit a small card. */
export const START_DESIGNS = [
  { id: "lounge", label: "Lounge", hint: "Dein Spiel als Bild" },
  { id: "konsole", label: "Konsole", hint: "Wie an der Konsole" },
  { id: "minimal", label: "Minimal", hint: "Ruhig und aufgeräumt" },
  { id: "kiln", label: "Kiln", hint: "Dunkel mit Punktuhr" },
  { id: "karussell", label: "Karussell", hint: "Deine Cover im Fächer" },
  { id: "overview", label: "Übersicht", hint: "Deine Widgets" },
] as const;

export type StartDesignId = (typeof START_DESIGNS)[number]["id"];

export const DEFAULT_DESIGN: StartDesignId = "lounge";

export function isStartDesign(value: unknown): value is StartDesignId {
  return START_DESIGNS.some((design) => design.id === value);
}

const NOTHING: ReadonlySet<string> = new Set();

export const SOURCE_LABELS: Record<GameSource, string> = {
  steam: "Steam",
  epic: "Epic Games",
  ea: "EA app",
  ubisoft: "Ubisoft Connect",
  gog: "GOG",
  rockstar: "Rockstar Games",
  xbox: "Xbox",
  roblox: "Roblox",
  minecraft: "Minecraft",
};

/**
 * What the Start screen shows, in order: what runs right now, then played last first, then
 * never played by name. Every favourite is in, even an old one, in place of the oldest others.
 *
 * Games played at the same time (never, mostly) keep the order NOVA sent (by name already):
 * NOVA picks which games get a cover by that order, so sorting them otherwise here could put a
 * game without its cover on the shelf.
 */
export function shelf(games: readonly LibraryGame[], limit: number, running: ReadonlySet<string> = NOTHING): LibraryGame[] {
  const now = (game: LibraryGame) => Number(running.has(game.id));
  const ordered = [...games].sort((a, b) => now(b) - now(a) || (b.lastPlayed ?? -1) - (a.lastPlayed ?? -1));
  if (ordered.length <= limit) return ordered;
  const sure = (game: LibraryGame) => game.favourite || running.has(game.id);
  const favourites = ordered.filter(sure).slice(0, limit);
  const room = limit - favourites.length;
  const others = ordered.filter((game) => !sure(game)).slice(0, room);
  const kept = new Set([...favourites, ...others].map((game) => game.id));
  return ordered.filter((game) => kept.has(game.id));
}

const DAY = 86_400_000;

function startOfDay(ms: number): number {
  const date = new Date(ms);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/** "Heute", "Gestern", "Vor 3 Tagen", "Vor 2 Wochen", "Im Oktober", "Im März 2025"; null: never. */
export function lastPlayedLabel(lastPlayed: number | null, now: Date): string | null {
  if (lastPlayed === null || lastPlayed <= 0) return null;
  const days = Math.round((startOfDay(now.getTime()) - startOfDay(lastPlayed)) / DAY);
  if (days <= 0) return "Heute";
  if (days === 1) return "Gestern";
  if (days < 7) return `Vor ${days} Tagen`;
  if (days < 28) {
    const weeks = Math.round(days / 7);
    return weeks === 1 ? "Vor einer Woche" : `Vor ${weeks} Wochen`;
  }
  const then = new Date(lastPlayed);
  const month = new Intl.DateTimeFormat("de-DE", { month: "long" }).format(then);
  return then.getFullYear() === now.getFullYear() || days < 300 ? `Im ${month}` : `Im ${month} ${then.getFullYear()}`;
}

/** Short form for tight labels: "heute", "1T", "3T", "2W", "5M". */
export function lastPlayedShort(lastPlayed: number | null, now: Date): string | null {
  if (lastPlayed === null || lastPlayed <= 0) return null;
  const days = Math.round((startOfDay(now.getTime()) - startOfDay(lastPlayed)) / DAY);
  if (days <= 0) return "heute";
  if (days < 14) return `${days}T`;
  if (days < 60) return `${Math.round(days / 7)}W`;
  return `${Math.round(days / 30)}M`;
}

/** "12 Min.", "8 Std.", "1.204 Std."; null when unknown or nothing. */
export function playtimeLabel(minutes: number | null): string | null {
  if (minutes === null || minutes <= 0) return null;
  if (minutes < 60) return `${minutes} Min.`;
  return `${new Intl.NumberFormat("de-DE").format(Math.round(minutes / 60))} Std.`;
}

/** "12 Spiele bereit": only those that can start now, not the ones waiting for an update. */
export function readyLabel(ready: number, total: number): string {
  if (total === 0) return "Deine Spiele";
  if (ready === 0) return total === 1 ? "Dein Spiel wartet auf ein Update" : "Deine Spiele warten auf Updates";
  return ready === 1 ? "1 Spiel bereit" : `${ready} Spiele bereit`;
}

/** One line under a game: that it runs, or when it was played; how long, where from. */
export function gameFacts(game: LibraryGame, now: Date, running = false): string {
  const source = SOURCE_LABELS[game.source];
  return [running ? "Läuft gerade" : (lastPlayedLabel(game.lastPlayed, now) ?? "Noch nicht gespielt"), playtimeLabel(game.playtime), source === game.name ? null : source].filter(Boolean).join(" · ");
}

function hash(text: string): number {
  let value = 2166136261;
  for (let i = 0; i < text.length; i++) {
    value ^= text.charCodeAt(i);
    value = Math.imul(value, 16777619);
  }
  return value >>> 0;
}

/** Two colors of the same family for a game without art: always the same for one name. */
export function artColors(name: string): { from: string; to: string; hue: number } {
  const hue = hash(name) % 360;
  return { from: `hsl(${hue} 62% 46%)`, to: `hsl(${(hue + 38) % 360} 70% 16%)`, hue };
}

/** "Jurassic World Evolution 3" → "JW"; for the generated covers' monogram. */
export function monogram(name: string): string {
  const words = name.replace(/[^\p{L}\p{N} ]/gu, " ").split(/\s+/).filter(Boolean);
  if (words.length === 0) return "?";
  if (words.length === 1) return words[0]!.slice(0, 2).toUpperCase();
  return (words[0]![0]! + words[1]![0]!).toUpperCase();
}

/** The next index when moving through a row with the arrow keys (stays at the ends). */
export function step(index: number, delta: number, length: number): number {
  if (length === 0) return 0;
  return Math.min(length - 1, Math.max(0, index + delta));
}
