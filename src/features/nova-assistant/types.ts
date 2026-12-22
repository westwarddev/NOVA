/** The panel corner its page grows out of (the page is never shown in NOVA 2.0); mirrors `Corner`. */
export type DotCorner = "bottomRight" | "bottomLeft" | "topRight" | "topLeft";
export type DotStyle = "glass" | "orb" | "solid" | "ring" | "liquid" | "pearl" | "halo" | "mono" | "aura";

/** How NOVA's mark looks in the Settings previews (NovaDot). Before NOVA 2.0 it was also the
 * floating dot's look; that dot is gone. */
export interface DotLook {
  style: DotStyle;
  /** Logical px, 16–56. */
  diameter: number;
  /** Opacity at rest in percent (25–100); hovering or activity shows it fully. */
  idleOpacity: number;
  /** "accent", "white" or "#rrggbb". */
  color: string;
  glow: boolean;
  breathe: boolean;
  icon: boolean;
  activity: boolean;
  /** Gap to the screen edges in a corner (logical px, 0–48). */
  edgeGap: number;
}

export const DEFAULT_DOT_LOOK: DotLook = { style: "glass", diameter: 24, idleOpacity: 70, color: "accent", glow: false, breathe: false, icon: true, activity: true, edgeGap: 12 };

/** Mirrors `AssistantStatus` in src-tauri/src/assistant.rs. */
export interface AssistantStatus {
  /** Global shortcut such as "Ctrl+Alt+Space"; empty means none. */
  shortcut: string;
  /** Keep NOVA running for the assistant when the main window is closed. */
  background: boolean;
  /** The panel stays where it is, and stays open when NOVA's main window comes up. */
  panelPinned: boolean;
  /** Why the saved shortcut couldn't be registered (e.g. taken by another app). */
  shortcutError: string | null;
  defaultShortcut: string;
  panelOpen: boolean;
}

export type AssistantPrefsUpdate = Pick<AssistantStatus, "shortcut" | "background">;

/** "Hey NOVA" or a double clap opened the panel; mirrors `WakeCall` in assistant.rs. */
export interface WakeCall {
  /** "click": called by hand (the island, Ctrl+Alt+N, the tray menu). */
  source: "phrase" | "clap" | "click" | "schedule" | "typed";
  /** Start listening for a spoken request. */
  listen: boolean;
  /** Something can listen on this PC right now; false: NOVA says at once what is missing. */
  hears?: boolean;
  /** Play the wake sound. */
  chime: boolean;
  /** A game fills the screen: answer by voice, without the panel. */
  headless?: boolean;
  /** What was said right after the call: goes straight to NOVA AI, without a greeting. */
  request?: string | null;
  /** The shortcut: while NOVA listens, thinks or speaks, it ends that. */
  toggle?: boolean;
}

export interface PanelView {
  open: boolean;
  origin: DotCorner;
  wake: WakeCall | null;
  /** The conversation of the panel before this one, which was ended for being idle. */
  snapshot: string | null;
}

/** Everything NOVA AI can be doing; drives the island, the header and the screen reader. */
export type AssistantState =
  | "idle"
  | "activating"
  | "listening"
  | "processing"
  | "thinking"
  | "searching"
  | "analyzingScreen"
  | "executing"
  | "speaking"
  | "completed"
  | "error";

export type Risk = "safe" | "confirm" | "high";

/** Mirrors `Forecast` in src-tauri/src/live.rs, as far as NOVA's card shows it. */
export interface Forecast {
  current: { temperature: number; weatherCode: number; isDay: boolean };
  daily: { date: string; weatherCode: number; max: number; min: number }[];
  temperatureUnit: string;
}

export interface FileHit {
  path: string;
  name: string;
  ext: string;
  folder: string;
  kind: string;
  size: number;
  modified: number;
  snippet: string | null;
}

export interface SavedDocument {
  path: string;
  name: string;
  folder: string;
  size: number;
  format: "pdf" | "md" | "txt" | "html";
}

/** Mirrors `Video` in src-tauri/src/agent/youtube.rs. */
export interface VideoInfo {
  id: string;
  title: string;
  channel: string;
  length: string | null;
  age: string | null;
  live: boolean;
}

export type ToolCard =
  | { kind: "files"; hits: FileHit[]; source: "index" | "live" }
  | { kind: "document"; document: SavedDocument }
  | { kind: "screenshot"; label: string; dataUrl: string }
  | { kind: "app"; name: string }
  | { kind: "path"; path: string }
  | { kind: "link"; url: string; title: string }
  | { kind: "productivity"; label: string; detail: string }
  | { kind: "freed"; bytes: number; items: { label: string; bytes: number }[]; freeNow: number }
  | { kind: "music"; title: string }
  | { kind: "game"; name: string; launcher: string; ready: boolean }
  | { kind: "timer"; id: number; label: string; endsAt: number; seconds: number }
  | { kind: "weather"; place: string; forecast: Forecast }
  | { kind: "speed"; megabits: number; pingMs: number }
  | { kind: "system"; cpu: number | null; memoryUsed: number; memoryTotal: number; gpu: number | null; top: { name: string; cpu: number; memory: number }[] }
  | { kind: "power"; action: "shutdown" | "restart"; at: number }
  | { kind: "finderHint" }
  | { kind: "videos"; videos: VideoInfo[]; playing: boolean }
  | { kind: "facts"; icon: "clip" | "volume" | "routine" | "watch" | "memory" | "tidy" | "pronunciation"; title: string; lines: string[] };

/** Mirrors `AgentEvent` in src-tauri/src/agent/mod.rs. */
export type AgentEvent =
  | { type: "status"; state: "thinking" | "searching" | "analyzingScreen" | "executing" | "completed" | "error"; detail: string | null }
  | { type: "text"; text: string }
  | { type: "toolStarted"; id: string; name: string; title: string; risk: Risk }
  /** `picture`: what would be sent, as a small data URL (a screenshot for Discord). */
  | { type: "confirmRequired"; id: string; title: string; detail: string | null; risk: Risk; picture?: string }
  | { type: "toolFinished"; id: string; ok: boolean; summary: string; card: ToolCard | null }
  | { type: "usage"; provider: string; model: string; inputTokens: number; outputTokens: number; cacheReadTokens?: number; cacheWriteTokens?: number; costUsd: number | null }
  | { type: "done" }
  | { type: "failed"; error: string };

export interface AttachmentView {
  label: string;
  kind: "image" | "text";
  preview: string | null;
}

export type ProviderId = "anthropic" | "openai" | "gemini";

export interface AgentPrefs {
  provider: ProviderId | null;
  models: Partial<Record<ProviderId, string>>;
  effort: "low" | "medium" | "high";
  monthlyLimitUsd: number | null;
  speakReplies: boolean;
  voice: string;
  speechRate: number;
  speechVolume: number;
  language: string;
  /** The microphone opens again after a reply to a spoken request. */
  keepListening: boolean;
  /** Tools run without asking first, at the user's own risk. Wins over `balanced`. */
  autoMode: boolean;
  /** "Ausgewogen": everyday things run without asking, important ones are still asked (1.12.2). */
  balanced?: boolean;
  /** NOVA keeps notes about the user between conversations. */
  memory: boolean;
  /** Talking over a spoken reply makes NOVA fall silent and listen (missing before 2.0). */
  bargeIn?: BargeIn;
  /** Outputs the user wears though Windows calls them speakers, by name. */
  wornOutputs?: string[];
  /** How ElevenLabs makes NOVA's voice (2.0). */
  voiceQuality?: VoiceQuality;
}

/** ElevenLabs: Eleven v4 Turbo or Eleven v4; mirrors `VoiceQuality` in online_voice.rs. */
export type VoiceQuality = "expressive" | "best";

/** When the user may talk over NOVA; mirrors `BargeIn` in barge.rs. */
export type BargeIn = "headphones" | "always" | "off";

export interface UsageTotals {
  requests: number;
  inputTokens: number;
  outputTokens: number;
  costMicros: number;
  unpricedRequests: number;
}

/** Mirrors `AgentStatus` in src-tauri/src/agent/mod.rs. */
export interface AgentStatus {
  prefs: AgentPrefs;
  activeProvider: string | null;
  activeModel: string | null;
  keys: Record<ProviderId, boolean>;
  usageThisMonth: UsageTotals;
  running: boolean;
}

export interface ActionEntry {
  id: number;
  at: number;
  tool: string;
  title: string;
  risk: Risk;
  status: "done" | "failed" | "declined";
  detail: string;
}

export interface FinderStatus {
  folders: { path: string; files: number; exists: boolean }[];
  content: boolean;
  progress: { running: boolean; scanned: number; indexed: number; current: string | null; lastFinished: number | null; error: string | null };
}

export const ASSISTANT_EVENTS = {
  /** → panel: show yourself, growing out of `origin`. */
  expand: "assistant://expand",
  /** → panel: play the exit animation, then report `generation` back. */
  collapse: "assistant://collapse",
  /** → everyone: assistant preferences changed. */
  prefs: "assistant://prefs",
  /** main → assistant windows: accent, glass or motion changed. */
  appearance: "nova://appearance",
  /** → main: show a page (and settings section). */
  navigate: "nova://navigate",
  /** panel → island: what NOVA AI is doing right now. */
  activity: "assistant://activity",
  /** → everyone: NOVA AI provider, voice or limit settings changed. */
  agent: "assistant://agent",
  /** → everyone: NOVA Finder indexing progress. */
  finder: "finder://progress",
  /** → panel: a timer has run out. */
  timer: "assistant://timer",
  /** → panel: NOVA speaks up by itself, something it was keeping an eye on happened. */
  notice: "assistant://notice",
  /** "Stopp" in NOVA Live: NOVA falls silent and lets go of whatever it was about to begin. */
  quiet: "assistant://quiet",
  /** → panel: the user talks over NOVA's spoken reply; fall silent and listen. */
  barge: "assistant://barge",
  /** → panel (already open): "Hey NOVA" or a double clap. */
  wake: "assistant://wake",
  /** → panel (closed for a while): end yourself if nothing is under way, to give your memory back. */
  retire: "assistant://retire",
  /** → everyone: wake listening status changed. */
  wakeStatus: "wake://status",
  /** → main: what the wake listener heard (only during a test). */
  wakeHeard: "wake://heard",
} as const;
