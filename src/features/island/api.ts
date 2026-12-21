import { callNative } from "@/lib/native";
import type { IslandBoot, IslandPrefs, IslandStatus, OpenApp, SceneId } from "./types";

// The island window's own commands (capabilities/island.json).
export const islandReady = () => callNative<IslandBoot>("island_ready");
export const islandResize = (width: number, height: number) => callNative<void>("island_resize", { width, height });
export const islandMeter = (on: boolean) => callNative<void>("island_meter", { on });
export const islandCallAction = (callId: string, action: "accept" | "decline") => callNative<void>("island_call_action", { callId, action });
export const islandListen = () => callNative<void>("island_listen");
/** The page of a switched-off island says whether it has something of NOVA's on it. */
export const islandShown = (shown: boolean) => callNative<void>("island_shown", { shown });
/** A typed request for NOVA; Rust wakes NOVA's engine for it if it was put to rest. */
export const islandSend = (text: string) => callNative<void>("island_send", { text });

/** The query that holds `island_status` in NOVA's main window. */
export const ISLAND_STATUS_KEY = ["island", "status"] as const;

// The NOVA Island tab (main window).
export const islandStatus = () => callNative<IslandStatus>("island_status");
export const configureIsland = (prefs: IslandPrefs) => callNative<IslandStatus>("island_configure", { prefs });
/** Plays a scene on the real island for a few seconds; `null` ends it (Island Studio). */
export const previewIsland = (scene: SceneId | null) => callNative<void>("island_preview", { scene });
/** The programs with a window open right now, for the apps the island never slides in for. */
export const islandOpenApps = () => callNative<OpenApp[]>("island_open_apps");
