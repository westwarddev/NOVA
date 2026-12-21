import type { AssistantState, Risk, ToolCard } from "@/features/nova-assistant/types";

/**
 * NOVA 2.0: NOVA lives in the island. The conversation still runs in its own page (the
 * hidden "assistant" window, the engine: turns, voice, approvals), and that page tells the
 * island everything there is to show. The island answers with commands.
 *
 *   engine → island   island://assistant   IslandAssistant, on every change (text at most ~16 times a second)
 *   engine → island   assistant://activity  { state, level } for the voice level (fast, drawn through a CSS variable)
 *   island → engine   island://command      IslandCommand (emitTo "assistant")
 *   engine → island   island://picture      the whole screenshot, asked for with the command "picture"
 *   engine → Rust     island_nova { shows, asks }  so the island comes up for NOVA: also switched off, and over a game for a question
 *   island → Rust     island_listen         start talking (also wakes an engine that was put to rest)
 *   island → Rust     island_send { text }  a typed request (likewise)
 */
export const ISLAND_ASSISTANT_EVENTS = {
  state: "island://assistant",
  command: "island://command",
  picture: "island://picture",
} as const;

/** The engine window's label: commands go there. */
export const ENGINE_LABEL = "assistant";

export interface IslandConfirm {
  /** The step's id, for the answer. */
  id: string;
  /** What NOVA wants to do, e.g. "Papierkorb leeren". */
  title: string;
  detail: string | null;
  risk: Risk;
  /** The picture NOVA would send, as a small data URL. */
  picture?: string;
}

export type IslandResult =
  | { kind: "timer"; id: number; label: string; endsAt: number }
  | { kind: "power"; action: "shutdown" | "restart"; at: number }
  | { kind: "files"; items: { name: string; path: string }[] }
  | { kind: "weather"; place: string; temperature: number; weatherCode: number; isDay: boolean }
  | { kind: "freed"; bytes: number }
  /** A page NOVA read or opened. */
  | { kind: "link"; url: string; title: string }
  /** A document NOVA wrote. */
  | { kind: "document"; name: string; folder: string; path: string }
  /** YouTube: what plays now first (`playing`), or what was found. */
  | { kind: "videos"; items: { title: string; channel: string; url: string }[]; playing: boolean }
  /** What NOVA saw. `picture`: small enough to send around, null until it has been made small (the engine keeps the whole one). */
  | { kind: "screenshot"; label: string; picture: string | null }
  /** NOVA found nothing, or may not look where the file is: folders can be added. */
  | { kind: "finderHint" };

/** An address in the reply: these characters of it, and where they really lead. */
export interface IslandLinkSpot {
  start: number;
  end: number;
  url: string;
}

/** A button that gets NOVA going again: what it says, and what it does. The first is the main one. */
export interface IslandFix {
  label: string;
  command: IslandCommand;
}

export interface IslandSpeech {
  /** When NOVA started reading the reply aloud (Date.now() ms). */
  startedAt: number;
  /** When it will be done, once the whole reply is known; null while it is still coming in. */
  endsAt: number | null;
}

export interface IslandAssistant {
  /** What NOVA is doing right now. */
  state: AssistantState;
  /** In a conversation: the island stays with NOVA until this goes false. */
  active: boolean;
  /** What the user said (live while listening) or typed. */
  heard: string;
  /** NOVA's reply so far, as plain text; its lines stay lines. */
  reply: string;
  /** The addresses in `reply`. */
  links?: IslandLinkSpot[];
  /** The reply as NOVA wrote it, for copying: once it is all there, and only if `reply` isn't it already. */
  source?: string | null;
  /** What NOVA wrote after its last step; missing when it took none. NOVA Live shows only this. */
  closing?: string;
  /** More of the reply is still coming in. */
  streaming: boolean;
  /** Read aloud right now. */
  speech: IslandSpeech | null;
  /** The step NOVA works on, e.g. "Sucht Dateien". */
  task: string | null;
  /** A step that waits for the user's yes. */
  confirm: IslandConfirm | null;
  /** Something to act on after the reply. */
  result: IslandResult | null;
  /** What went wrong, in plain words. */
  problem: string | null;
  /** What helps with `problem`; none: only another try. */
  fixes?: IslandFix[];
  /** NOVA's offline hearing is being downloaded and the user waits for it (0–100). */
  loading?: { percent: number } | null;
  /** What NOVA said around a spoken turn ("Ja?", "Einen Moment"). */
  line: string | null;
}

export type IslandCommand =
  /** Stop speaking, and stop the turn if one is running. */
  | { kind: "stop" }
  | { kind: "confirm"; id: string; approved: boolean }
  /** Not yet: the picture in the question opens in the Discord tab, to black things out. */
  | { kind: "editPicture"; id: string }
  | { kind: "cancelTimer"; id: number }
  | { kind: "cancelPower" }
  | { kind: "open"; path: string }
  /** An address from the reply or a result, in the browser. */
  | { kind: "openLink"; url: string }
  /** The pointer or the keyboard is on what NOVA said: the conversation waits with its end. */
  | { kind: "hold"; on: boolean }
  /** The whole screenshot, please (it comes back as `island://picture`). */
  | { kind: "picture" }
  /** Forget this conversation and start a fresh one. */
  | { kind: "newChat" }
  /** Download NOVA's offline hearing, then listen. */
  | { kind: "loadHearing" }
  | { kind: "cancelHearing" }
  /** Open the page of Windows' settings that helps (Rust only opens the ones it knows). */
  | { kind: "settings"; page: "privacy-speech" | "privacy-microphone" | "speech" | "sound" }
  /** Open NOVA's own window where this is set up. */
  | { kind: "openNova"; section: "ai" | "assistant" | "assistant-brain" | "finder" }
  /** The user is done: NOVA leaves the island alone. */
  | { kind: "dismiss" };

export const IDLE_ASSISTANT: IslandAssistant = {
  state: "idle",
  active: false,
  heard: "",
  reply: "",
  streaming: false,
  speech: null,
  task: null,
  confirm: null,
  result: null,
  problem: null,
  fixes: [],
  loading: null,
  line: null,
};

/** The part of a tool card the island can show and act on; null for the rest. */
export function islandResultOf(card: ToolCard | null): IslandResult | null {
  if (!card) return null;
  switch (card.kind) {
    case "timer":
      return { kind: "timer", id: card.id, label: card.label, endsAt: card.endsAt };
    case "power":
      return { kind: "power", action: card.action, at: card.at };
    case "files":
      return card.hits.length > 0 ? { kind: "files", items: card.hits.slice(0, 3).map((hit) => ({ name: hit.name, path: hit.path })) } : null;
    case "weather":
      return { kind: "weather", place: card.place, temperature: card.forecast.current.temperature, weatherCode: card.forecast.current.weatherCode, isDay: card.forecast.current.isDay };
    case "freed":
      return { kind: "freed", bytes: card.bytes };
    case "link": {
      const url = safeLink(card.url);
      return url ? { kind: "link", url, title: card.title.trim() } : null;
    }
    case "document":
      return { kind: "document", name: card.document.name, folder: card.document.folder, path: card.document.path };
    case "videos": {
      const items = card.videos.slice(0, 3).map((video) => ({ title: video.title, channel: video.channel, url: `https://www.youtube.com/watch?v=${encodeURIComponent(video.id)}` }));
      return items.length > 0 ? { kind: "videos", items, playing: card.playing } : null;
    }
    case "screenshot":
      return { kind: "screenshot", label: card.label, picture: null };
    case "finderHint":
      return { kind: "finderHint" };
    default:
      return null;
  }
}

/**
 * The address as the browser will open it, or null if it isn't a plain web address. Written out
 * (a name in other letters becomes "xn--…"), so what the user reads is where the click leads.
 */
export function safeLink(address: string): string | null {
  try {
    const url = new URL(address.trim());
    // "https://bank.de@other.example" only looks like the bank's.
    if ((url.protocol !== "https:" && url.protocol !== "http:") || url.username || url.password || !url.hostname) return null;
    return url.href;
  } catch {
    return null;
  }
}

/** An address the short way, the site first: "de.wikipedia.org/wiki/Berlin". */
export function shownAddress(url: string): string {
  return url.replace(/^https?:\/\/(www\.)?/, "").replace(/\/$/, "");
}
