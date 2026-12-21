import { useQuery } from "@tanstack/react-query";
import { callNative, isDesktop } from "@/lib/native";

// A screenshot for Discord: what the card and the editor share. Rust: src-tauri/src/discord_shot.rs.

/** A part of the picture, 0 to 1 from its top left corner. */
export interface Area {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** What is done to the picture before it goes out. Rust burns it into the pixels. */
export interface ShotEdit {
  crop: Area | null;
  black: Area[];
}

/** Mirrors `Shot`: a picture waiting in NOVA's memory, for ten minutes. */
export interface Shot {
  id: string;
  label: string;
  width: number;
  height: number;
  preview: string;
  small: string;
}

/** Mirrors `Wanted`. */
export type ShotWanted = { kind: "screen"; index: number } | { kind: "all" } | { kind: "window" } | { kind: "newest" };

/** Mirrors `Place`: a channel and the way there. */
export interface ShotPlace {
  id: string;
  name: string;
  detail: string;
  relay: boolean;
}

/** Mirrors `Options`. */
export interface ShotOptions {
  targets: { screens: { index: number; primary: boolean; width: number; height: number; current: boolean }[]; window: string | null };
  newest: { name: string; at: number; thumb: string | null } | null;
  places: ShotPlace[];
  pause: number | null;
}

/** Mirrors `RelayCheck`. */
export interface RelayCheck {
  takesPictures: boolean | null;
  detours: string[];
}

/** Mirrors `Sent`. */
export type ShotSent = { state: "sent"; place: string; detour: boolean } | { state: "relayOld" | "cooldown" | "failed"; message: string };

export const SHOT_OPTIONS_KEY = ["discord-shot", "options"];
export const SHOT_CHECK_KEY = ["discord-shot", "check"];
/** The dock handed a picture over (discord_shot.rs). */
export const SHOT_GIVEN_EVENT = "discord-shot://given";

export const NO_EDIT: ShotEdit = { crop: null, black: [] };
export const MOST_BARS = 60;
export const MAX_SHOT_TEXT = 300;

/** Looked at again often while there is no channel yet: one that was just set up appears by itself. */
export function useShotOptions() {
  return useQuery({
    queryKey: SHOT_OPTIONS_KEY,
    queryFn: () => callNative<ShotOptions>("discord_shot_options"),
    enabled: isDesktop(),
    refetchInterval: (query) => (query.state.data?.places.length === 0 ? 5_000 : 30_000),
    retry: false,
  });
}

/** Whether the relay takes pictures yet; asked again when the page comes back, so an update shows by itself. */
export function useRelayCheck(enabled: boolean) {
  return useQuery({ queryKey: SHOT_CHECK_KEY, queryFn: () => callNative<RelayCheck>("discord_shot_check"), enabled: enabled && isDesktop(), staleTime: 60_000, retry: false });
}

export const takeShot = (wanted: ShotWanted) => callNative<Shot>("discord_shot_take", { wanted });
export const currentShot = () => callNative<Shot | null>("discord_shot_current");
export const dropShot = (id: string) => callNative<void>("discord_shot_drop", { id });
export const sendShot = (id: string, edit: ShotEdit, place: string, text: string) => callNative<ShotSent>("discord_shot_send", { id, edit, place, text });

// ---------------------------------------------------------------------------
// Areas
// ---------------------------------------------------------------------------

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));

/** The area between two points, kept inside the picture. */
export function areaBetween(a: { x: number; y: number }, b: { x: number; y: number }): Area {
  const [left, right] = [clamp(Math.min(a.x, b.x), 0, 1), clamp(Math.max(a.x, b.x), 0, 1)];
  const [top, bottom] = [clamp(Math.min(a.y, b.y), 0, 1), clamp(Math.max(a.y, b.y), 0, 1)];
  return { x: left, y: top, width: right - left, height: bottom - top };
}

/** Moved as a whole; it stops at the picture's edges. */
export function moveArea(area: Area, dx: number, dy: number): Area {
  return { ...area, x: clamp(area.x + dx, 0, 1 - area.width), y: clamp(area.y + dy, 0, 1 - area.height) };
}

/** Grown or shrunk at its bottom right corner (the keyboard's way). */
export function growArea(area: Area, dx: number, dy: number, least = 0.01): Area {
  return { ...area, width: clamp(area.width + dx, least, 1 - area.x), height: clamp(area.height + dy, least, 1 - area.y) };
}

export type Corner = "nw" | "ne" | "sw" | "se";

/** One corner dragged to a point; the opposite one stays where it is. */
export function pullCorner(area: Area, corner: Corner, to: { x: number; y: number }): Area {
  const fixed = { x: corner.includes("w") ? area.x + area.width : area.x, y: corner.includes("n") ? area.y + area.height : area.y };
  return areaBetween(fixed, to);
}

/**
 * Drawn on purpose, not a click that slipped. Long and thin counts: a bar over one line of small
 * text must never be dropped. `box`: the picture's size on the screen.
 */
export function meant(area: Area, box: { width: number; height: number }): boolean {
  const [width, height] = [area.width * box.width, area.height * box.height];
  return Math.max(width, height) >= 6 && Math.min(width, height) >= 1.5;
}

/** The picture's size as it goes out, in pixels. */
export function sentSize(shot: Pick<Shot, "width" | "height">, crop: Area | null): { width: number; height: number } {
  return { width: Math.round(shot.width * (crop?.width ?? 1)), height: Math.round(shot.height * (crop?.height ?? 1)) };
}

/** Seconds of the relay's pause that are left: what it said, or what this PC remembers. */
export function pauseLeft(said: { seconds: number; at: number } | null, rememberedMinutes: number | null, now: number): number {
  // `now` ticks slowly: an answer can be newer than it.
  if (said) return Math.max(0, said.seconds - Math.max(0, now - said.at) / 1000);
  return (rememberedMinutes ?? 0) * 60;
}

/** "Bildschirm 2", or "Dein Bildschirm" when there is only one. */
export function screenName(index: number, count: number): string {
  return count === 1 ? "Dein Bildschirm" : `Bildschirm ${index + 1}`;
}

/** "gerade eben", "vor 3 Min", "vor 2 Std", "gestern", "am 12.12." */
export function takenAgo(at: number, now: number): string {
  const minutes = Math.floor((now - at) / 60_000);
  if (minutes < 1) return "gerade eben";
  if (minutes < 60) return `vor ${minutes} Min`;
  if (minutes < 24 * 60) return `vor ${Math.floor(minutes / 60)} Std`;
  if (minutes < 48 * 60) return "gestern";
  return `am ${new Date(at).toLocaleDateString("de-DE", { day: "numeric", month: "numeric" })}`;
}
