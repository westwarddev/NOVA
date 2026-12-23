// What the island shows at one moment, as plain data. The island's window fills it
// from Rust and the panel (IslandApp), Island Studio fills it from its scenes
// (scenes.ts); IslandView draws either without knowing which.

import type { LyricLine, MediaAction, MediaState } from "@/features/media/api";
import type { AttachmentView } from "@/features/nova-assistant/types";
import type { LiveView } from "@/features/nova-live/live";
import { IDLE_ASSISTANT, type IslandAssistant, type IslandCommand } from "./assistant";
import type { Media, SystemLoad } from "./hooks";
import { type Arrangement, arrange } from "./priority";
import type { IslandPrefs, PhoneCall, PhoneNotice } from "./types";

export interface IslandData {
  media: Media;
  load: SystemLoad;
  /** The call to show: a ringing one before a running one. */
  call: PhoneCall | null;
  /** When the running call was first seen active. */
  callSince: number | null;
  /** Why answering or declining didn't work, if it didn't. */
  callError: string | null;
  notice: PhoneNotice | null;
  /** When the notification came on screen; its time runs from here. */
  noticeShownAt: number | null;
  /** What NOVA shows (from its engine, the hidden assistant page). */
  nova: IslandAssistant;
  /** NOVA leads the island right now: a conversation, a step waiting for an OK, typing, or a reply still being read. */
  novaFocus: boolean;
  /** NOVA Live, while it is on. */
  live?: IslandLive | null;
}

/** NOVA Live as the island shows it. */
export interface IslandLive extends LiveView {
  /** When `did` or `problem` came new (ms): it shows for a moment from then. */
  didAt: number | null;
  /** When Live last handed a phrase to NOVA AI (ms): that takes a moment to begin. */
  handedAt?: number | null;
  /** The microphone's level (0–1) for a picture of its own (Studio, tests); the island's window writes `--live` on the pill instead. */
  level?: number;
}

export const EMPTY_DATA: IslandData = {
  media: { state: null, artwork: null },
  load: { snapshot: null, hottest: null },
  call: null,
  callSince: null,
  callError: null,
  notice: null,
  noticeShownAt: null,
  nova: IDLE_ASSISTANT,
  novaFocus: false,
  live: null,
};

/** What the island's controls do. The window calls Rust; the stage plays along with its demo. */
export interface IslandActions {
  mediaControl: (action: MediaAction) => void;
  /** The lyrics of what plays; an empty list when there are none. */
  lyrics: (state: MediaState) => Promise<LyricLine[]>;
  callAction: (callId: string, action: "accept" | "decline") => void;
  /** NOVA listens: a click on NOVA's mark, on an island with nothing to show, or on "Sprechen". */
  talk: () => void;
  /** A typed request for NOVA. */
  send: (text: string) => void;
  /** Tells NOVA's engine what the user chose (stop, an OK, cancel a timer …). */
  command: (command: IslandCommand) => void;
  /** The keyboard is on NOVA's reply: it stays until that ends (the pointer does the same by itself). */
  hold?: (on: boolean) => void;
  /** Puts the whole screenshot NOVA looked at on the clipboard. */
  copyPicture?: () => Promise<void>;
  /** Windows' dialog for a file that goes with the next typed request; what is attached then. */
  attach?: () => Promise<AttachmentView[]>;
  /** Nothing goes along after all. */
  detach?: () => void;
  /** NOVA's menu on a right-click. */
  menu: () => void;
  /** Ends NOVA Live. */
  liveStop?: () => void;
}

export interface IslandLayout {
  arrangement: Arrangement;
  /** A ringing call leads: the island opens by itself and stays open. */
  ringing: boolean;
  /** NOVA's mark sits in the island (the way in when nothing happens). */
  showDot: boolean;
  /** Music is on screen, leading or as the small indicator. */
  musicOnScreen: boolean;
  /**
   * NOVA Live has the island: it is on and leads. It stays the bubble whatever NOVA does: its
   * work, its reply and its questions stand under the bubble (LiveBubble.tsx).
   */
  live: boolean;
}

/** Who leads and who stands beside, for these preferences and this moment. */
export function layoutOf(prefs: IslandPrefs, data: IslandData): IslandLayout {
  const status = data.media.state?.status;
  const liveOn = data.live?.on === true;
  const arrangement = arrange({
    modules: prefs.modules,
    order: prefs.order,
    callsFirst: prefs.callsFirst,
    call: data.call,
    ai: data.nova.state,
    aiReply: data.novaFocus,
    aiLeads: data.novaFocus,
    live: liveOn,
    notification: data.notice,
    music: status === "playing" ? "playing" : status === "paused" ? "paused" : null,
  });
  return {
    arrangement,
    ringing: arrangement.primary === "call" && data.call?.state === "ringing",
    // NOVA 2.0: there is no dot beside the island any more; its mark lives here or nowhere.
    showDot: prefs.dotInIsland,
    musicOnScreen: arrangement.primary === "music" || arrangement.secondary === "music",
    live: liveOn && arrangement.primary === "ai",
  };
}
