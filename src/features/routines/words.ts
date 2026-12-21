import { AppWindow, Clapperboard, Gamepad2, Globe, Headphones, Hourglass, type LucideIcon, Music2, Play, Power, Timer, Volume2, X } from "lucide-react";
import type { Condition, EventDraft, Step } from "./api";

/** Where the editor gets suggestions for a text field from. */
export type Suggest = "apps" | "games" | "outputs" | "mixer" | "running";

export interface Field {
  key: string;
  label: string;
  kind: "text" | "number" | "choice";
  /** For a choice: value and what it is called. */
  options?: readonly (readonly [string, string])[];
  suggest?: Suggest;
  placeholder?: string;
  unit?: string;
  min?: number;
  max?: number;
  /** The number on the page times this is what is stored: minutes for seconds. */
  times?: number;
  /** Shown only then, e.g. the percent for "set the volume". */
  when?: (input: Record<string, unknown>) => boolean;
  optional?: boolean;
}

export interface StepKind {
  title: string;
  icon: LucideIcon;
  /** What a new step starts with. */
  fresh: Record<string, unknown>;
  fields: readonly Field[];
}

const is = (key: string, ...values: string[]) => (input: Record<string, unknown>) => values.includes(String(input[key] ?? ""));

/** The steps a routine can have, in the order the editor offers them; `ROUTINE_TOOLS` in agent/auto.rs. */
export const STEP_KINDS: Record<string, StepKind> = {
  open_app: { title: "Programm öffnen", icon: AppWindow, fresh: { name: "" }, fields: [{ key: "name", label: "Programm", kind: "text", suggest: "apps", placeholder: "Discord" }] },
  start_game: { title: "Spiel starten", icon: Gamepad2, fresh: { game: "" }, fields: [{ key: "game", label: "Spiel", kind: "text", suggest: "games", placeholder: "Minecraft" }] },
  end_process: { title: "Programm beenden", icon: X, fresh: { process: "" }, fields: [{ key: "process", label: "Programm", kind: "text", suggest: "running", placeholder: "chrome" }] },
  app_volume: {
    title: "Lautstärke eines Programms",
    icon: Volume2,
    fresh: { action: "set", program: "", level: 30 },
    fields: [
      { key: "program", label: "Programm", kind: "text", suggest: "mixer", placeholder: "Discord" },
      { key: "action", label: "Was", kind: "choice", options: [["set", "stellen auf"], ["mute", "stumm"], ["unmute", "wieder laut"]] },
      { key: "level", label: "Lautstärke", kind: "number", unit: "%", min: 0, max: 100, when: is("action", "set") },
    ],
  },
  spotify_play: {
    title: "Spotify",
    icon: Music2,
    fresh: { query: "", kind: "playlist" },
    fields: [
      { key: "kind", label: "Was", kind: "choice", options: [["playlist", "Playlist"], ["song", "Lied"], ["album", "Album"], ["artist", "Künstler"]] },
      { key: "query", label: "Name", kind: "text", placeholder: "Entspannte Abende" },
    ],
  },
  media_control: {
    title: "Wiedergabe und Lautstärke",
    icon: Play,
    fresh: { action: "set_volume", level: 30 },
    fields: [
      { key: "action", label: "Was", kind: "choice", options: [["set_volume", "Lautstärke des PCs"], ["play", "weiterspielen"], ["pause", "anhalten"], ["next", "nächster Titel"], ["previous", "voriger Titel"], ["mute", "Ton aus"], ["unmute", "Ton an"]] },
      { key: "level", label: "Lautstärke", kind: "number", unit: "%", min: 0, max: 100, when: is("action", "set_volume") },
    ],
  },
  open_website: { title: "Webseite öffnen", icon: Globe, fresh: { url: "" }, fields: [{ key: "url", label: "Adresse", kind: "text", placeholder: "https://…" }] },
  youtube: { title: "YouTube-Video abspielen", icon: Clapperboard, fresh: { action: "play", query: "" }, fields: [{ key: "query", label: "Suche", kind: "text", placeholder: "lofi hip hop" }] },
  audio_output: { title: "Tonausgabe", icon: Headphones, fresh: { action: "set", device: "" }, fields: [{ key: "device", label: "Gerät", kind: "text", suggest: "outputs", placeholder: "Kopfhörer" }] },
  window_action: {
    title: "Fenster",
    icon: AppWindow,
    fresh: { window: "", action: "focus" },
    fields: [
      { key: "window", label: "Fenster", kind: "text", suggest: "apps", placeholder: "Discord" },
      { key: "action", label: "Was", kind: "choice", options: [["focus", "nach vorn holen"], ["minimize", "minimieren"], ["maximize", "maximieren"], ["restore", "wiederherstellen"], ["move_to_display", "auf Bildschirm legen"], ["close", "schließen"]] },
      { key: "display", label: "Bildschirm", kind: "number", min: 1, max: 9, when: is("action", "move_to_display") },
    ],
  },
  timer: {
    title: "Timer",
    icon: Timer,
    fresh: { action: "set", seconds: 600 },
    fields: [
      { key: "seconds", label: "Dauer", kind: "number", unit: "Min.", min: 1, max: 1440, times: 60 },
      { key: "label", label: "Wofür", kind: "text", placeholder: "Pause", optional: true },
    ],
  },
  wait: { title: "Warten", icon: Hourglass, fresh: { seconds: 5 }, fields: [{ key: "seconds", label: "Dauer", kind: "number", unit: "Sek.", min: 1, max: 120 }] },
  power: {
    title: "PC ausschalten, sperren …",
    icon: Power,
    fresh: { action: "lock" },
    fields: [
      { key: "action", label: "Was", kind: "choice", options: [["lock", "sperren"], ["sleep", "schlafen legen"], ["shutdown", "herunterfahren"], ["restart", "neu starten"]] },
      { key: "in_minutes", label: "In", kind: "number", unit: "Min.", min: 0, max: 1440, optional: true, when: is("action", "shutdown", "restart") },
    ],
  },
};

/** Offered at once; the others are behind "Mehr". */
export const COMMON_STEPS = ["open_app", "start_game", "end_process", "app_volume", "spotify_play", "media_control"];

/** An input with every field the step shows, and none it hides: switching "set" to "mute" drops the percent. */
export function tidyInput(tool: string, input: Record<string, unknown>): Record<string, unknown> {
  const hidden = (STEP_KINDS[tool]?.fields ?? []).filter((field) => field.when && !field.when(input)).map((field) => field.key);
  return Object.fromEntries(Object.entries(input).filter(([key, value]) => !hidden.includes(key) && value !== "" && value !== null && value !== undefined));
}

/** The first field a step can't do without that is still empty; null when it is complete. */
export function missingField(step: Step): Field | null {
  const input = step.input ?? {};
  // YouTube may name a channel or a video instead of a search (a routine NOVA itself saved).
  if (step.tool === "youtube" && (input.channel || input.video)) return null;
  return STEP_KINDS[step.tool]?.fields.find((field) => !field.optional && (!field.when || field.when(input)) && (input[field.key] === undefined || input[field.key] === null || String(input[field.key]).trim() === "")) ?? null;
}

const minutes = (seconds: number) => (seconds % 60 === 0 && seconds >= 60 ? `${seconds / 60} Min.` : `${seconds} Sek.`);

/** One step in a few words: "Discord öffnen", "Discord auf 30 %". Like `step_words` in agent/auto.rs. */
export function stepText(step: Step): string {
  const input = step.input ?? {};
  const text = (key: string) => (typeof input[key] === "string" || typeof input[key] === "number" ? String(input[key]) : "");
  const action = text("action");
  switch (step.tool) {
    case "open_app":
      return `${text("name")} öffnen`;
    case "open_website":
      return `${text("url").replace(/^https?:\/\/(www\.)?/, "").replace(/\/$/, "")} öffnen`;
    case "start_game":
      return `${text("game")} starten`;
    case "end_process":
      return `${text("process")} beenden`;
    case "spotify_play":
      return `„${text("query")}“ auf Spotify`;
    case "youtube":
      return action === "play" ? `„${text("query") || text("channel") || "Video"}“ auf YouTube` : "YouTube";
    case "app_volume":
      return action === "mute" ? `${text("program")} stumm` : action === "unmute" ? `${text("program")} wieder laut` : `${text("program")} auf ${text("level")} %`;
    case "audio_output":
      return `Ton über ${text("device")}`;
    case "timer":
      return `Timer ${minutes(Number(input.seconds) || 0)}${text("label") ? ` (${text("label")})` : ""}`;
    case "wait":
      return `${text("seconds") || "1"} Sek. warten`;
    case "media_control": {
      const words: Record<string, string> = { play: "Weiterspielen", pause: "Wiedergabe anhalten", next: "Nächster Titel", previous: "Voriger Titel", set_volume: `Lautstärke ${text("level")} %`, volume_up: "Lauter", volume_down: "Leiser", mute: "Ton aus", unmute: "Ton an", seek: "Springen" };
      return words[action] ?? "Wiedergabe";
    }
    case "window_action": {
      const words: Record<string, string> = { focus: "nach vorn holen", minimize: "minimieren", maximize: "maximieren", restore: "wiederherstellen", close: "schließen", move_to_display: `auf Bildschirm ${text("display") || "1"}` };
      return `${text("window")} ${words[action] ?? ""}`.trim();
    }
    case "power": {
      const later = Number(input.in_minutes) > 0 ? ` in ${text("in_minutes")} Min.` : "";
      const words: Record<string, string> = { shutdown: `PC herunterfahren${later}`, restart: `PC neu starten${later}`, sleep: "PC schlafen legen", lock: "PC sperren", cancel: "Herunterfahren abbrechen" };
      return words[action] ?? "PC";
    }
    default:
      return step.tool;
  }
}

/** What a watcher is waiting for: "Fortnite ist fertig geladen". */
export function conditionText(condition: Condition): string {
  switch (condition.type) {
    case "gameReady":
      return `${condition.game} ist fertig geladen`;
    case "gameUpdate":
      return `${condition.game} braucht ein Update`;
    case "cpuAbove":
      return `Prozessor lange über ${Math.round(condition.percent)} %`;
    case "memoryAbove":
      return `Arbeitsspeicher lange über ${Math.round(condition.percent)} %`;
    case "temperatureAbove":
      return `PC wird heißer als ${Math.round(condition.celsius)} °C`;
    case "diskBelow":
      return `Weniger als ${Math.round(condition.gigabytes)} GB frei`;
    case "programStarts":
      return `${condition.program} startet`;
    case "programEnds":
      return `${condition.program} endet`;
    case "downloadsDone":
      return "Downloads im Browser sind fertig";
    case "newVideo":
      return `Neues Video von ${condition.channel}`;
    case "aiCheck":
      return `NOVA schaut für dein Handy nach: ${condition.question} (noch ${condition.callsLeft}-mal)`;
  }
}

export interface EventKind {
  what: NonNullable<EventDraft["what"]>;
  label: string;
  field?: { key: "target" | "value"; label: string; suggest?: Suggest; placeholder?: string; unit?: string; min?: number; max?: number; fresh?: number };
}

/** The events the editor offers; `condition_for` in agent/auto.rs checks them. */
export const EVENT_KINDS: readonly EventKind[] = [
  { what: "program_starts", label: "Ein Programm startet", field: { key: "target", label: "Programm", suggest: "running", placeholder: "discord" } },
  { what: "program_ends", label: "Ein Programm endet", field: { key: "target", label: "Programm", suggest: "running", placeholder: "minecraft" } },
  { what: "downloads_done", label: "Downloads sind fertig" },
  { what: "game_ready", label: "Ein Spiel ist geladen", field: { key: "target", label: "Spiel", suggest: "games", placeholder: "Minecraft" } },
  { what: "game_update", label: "Ein Spiel braucht ein Update", field: { key: "target", label: "Spiel", suggest: "games", placeholder: "Minecraft" } },
  { what: "new_video", label: "Ein Kanal hat ein neues Video", field: { key: "target", label: "YouTube-Kanal", placeholder: "Name des Kanals" } },
  { what: "disk_below", label: "Der Speicher wird knapp", field: { key: "value", label: "Weniger als", unit: "GB frei", min: 1, max: 5000, fresh: 20 } },
  { what: "cpu_above", label: "Der Prozessor ist ausgelastet", field: { key: "value", label: "Mehr als", unit: "%", min: 10, max: 100, fresh: 90 } },
  { what: "memory_above", label: "Der Arbeitsspeicher ist voll", field: { key: "value", label: "Mehr als", unit: "%", min: 10, max: 100, fresh: 90 } },
  { what: "temperature_above", label: "Der PC wird heiß", field: { key: "value", label: "Mehr als", unit: "°C", min: 30, max: 110, fresh: 85 } },
];

/** An event that isn't saved yet, in the same words as a saved one. */
export function eventText(event: EventDraft): string {
  const kind = EVENT_KINDS.find((known) => known.what === event.what);
  if (!kind) return "Ereignis";
  switch (kind.what) {
    case "program_starts":
      return `${event.target} startet`;
    case "program_ends":
      return `${event.target} endet`;
    case "game_ready":
      return `${event.target} ist fertig geladen`;
    case "game_update":
      return `${event.target} braucht ein Update`;
    case "new_video":
      return `Neues Video von ${event.target}`;
    case "downloads_done":
      return "Downloads im Browser sind fertig";
    default:
      return `${kind.label}: ${kind.field?.label.toLowerCase()} ${event.value} ${kind.field?.unit}`;
  }
}

/** What a routine does that the user should know before it runs; null when it is harmless. */
export function careText(steps: readonly Step[]): string | null {
  const actions = steps.filter((step) => step.tool === "power").map((step) => step.input?.action);
  if (actions.includes("shutdown") || actions.includes("restart")) return "Der PC wird dabei heruntergefahren oder neu gestartet. Speichere vorher, was offen ist.";
  if (actions.includes("sleep")) return "Der PC geht dabei schlafen.";
  return null;
}
