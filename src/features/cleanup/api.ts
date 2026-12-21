import { useQuery } from "@tanstack/react-query";
import { clockTime } from "@/features/productivity/model";
import { formatBytesDe } from "@/lib/format";
import { callNative } from "@/lib/native";

/** The groups a click can clear; the Rust side refuses anything else. */
export type TidyGroupId = "temp" | "windows_temp" | "crash_dumps" | "recycle_bin";

export interface TidyGroup {
  id: TidyGroupId;
  bytes: number;
  items: number;
  /** False when Windows doesn't let NOVA look inside: "nothing found" then doesn't mean clean. */
  readable: boolean;
}

export interface TidyFile {
  name: string;
  bytes: number;
  daysOld: number;
}

/** Something that starts with Windows. */
export interface StartupApp {
  name: string;
  /** "user": this account's entry, NOVA can switch it. "machine": for every account, shown only. */
  scope: "user" | "machine";
  /** Windows' own switch for it (Settings, Apps, Autostart). */
  enabled: boolean;
  /** NOVA's own entry: switched in NOVA's settings. */
  own: boolean;
}

export interface TidyScan {
  /** Free space on the Windows drive. */
  freeBytes: number;
  groups: TidyGroup[];
  /** Installers in Downloads (the biggest few) and what all of them take. */
  installers: TidyFile[];
  installerBytes: number;
  /** Big files in Downloads nobody touched for 90 days. */
  largeOld: TidyFile[];
  /** What starts with Windows. */
  startup: StartupApp[];
}

export const TIDY_SCAN_KEY = ["tidy", "scan"] as const;

/** Looks, changes nothing. */
export function useTidyScan() {
  return useQuery({ queryKey: TIDY_SCAN_KEY, queryFn: () => callNative<TidyScan>("tidy_scan"), staleTime: 60_000 });
}

/** Clears one group for good; the bytes it freed. Only ever called after the user said yes. */
export const clearGroup = (group: TidyGroupId) => callNative<number>("tidy_clear", { group });

/** Flips Windows' own switch for a startup entry; the entry stays. Returns what it is now. */
export const setAutostart = (name: string, enabled: boolean) => callNative<boolean>("tidy_set_autostart", { name, enabled });

/** What the Rust side answers when the user said no to Windows' administrator question. */
export const CANCELLED = "cancelled";

/** Clears Windows' own temporary folder: Windows asks for administrator rights first. The bytes freed, roughly. */
export const clearWindowsTempAsAdmin = () => callNative<number>("tidy_clear_windows_temp_elevated");

/** A folder NOVA may look into: one of Windows' libraries, or one the user picked. Never a path: the Rust side knows those. */
export interface TidyPlace {
  id: string;
  name: string;
  own: boolean;
}

export interface TidyDrive {
  id: string;
  name: string;
  totalBytes: number;
  freeBytes: number;
}

export const PLACES_KEY = ["tidy", "places"] as const;

export function useTidyPlaces() {
  return useQuery({ queryKey: PLACES_KEY, queryFn: () => callNative<{ folders: TidyPlace[]; drives: TidyDrive[] }>("tidy_places"), staleTime: 60_000 });
}

/** Windows asks which folder; null when the user closed the question. */
export const addPlace = () => callNative<TidyPlace | null>("tidy_place_add");
export const removePlace = (id: string) => callNative<void>("tidy_place_remove", { id });

/** Something that stayed where it was, and why. */
export interface LeftOver {
  name: string;
  why: string;
}

export interface Duplicate {
  id: string;
  name: string;
  folder: string;
  modifiedMs: number | null;
  keep: boolean;
  /** Ticked for the Recycle Bin when the result shows. */
  suggested: boolean;
  /** Why it isn't ticked although it is a copy. */
  hint: string | null;
}

export interface DuplicateGroup {
  id: string;
  kind: string;
  /** Of one file; they are all the same. */
  bytes: number;
  /** Why NOVA would keep the one it keeps. */
  reason: string;
  files: Duplicate[];
}

export interface DuplicatesStatus {
  phase: "idle" | "looking" | "comparing" | "removing" | "done" | "cancelled";
  paused: boolean;
  files: number;
  doneBytes: number;
  totalBytes: number;
  /** Left out because they only lie in the cloud. */
  cloud: number;
  places: string[];
  finishedAt: number | null;
  groupCount: number;
  extraCount: number;
  extraBytes: number;
  groups: DuplicateGroup[];
}

export const DUPLICATES_KEY = ["tidy", "duplicates"] as const;

const searching = (status: DuplicatesStatus | undefined) => status?.phase === "looking" || status?.phase === "comparing";

/** The search runs on the Rust side, also when the page is closed; asked often only while it does. */
export function useDuplicates() {
  return useQuery({ queryKey: DUPLICATES_KEY, queryFn: () => callNative<DuplicatesStatus>("tidy_duplicates_status"), refetchInterval: (query) => (searching(query.state.data) ? 600 : false) });
}

export const startDuplicates = (places: string[], leastMb: number) => callNative<void>("tidy_duplicates_start", { places, leastMb });
export const cancelDuplicates = () => callNative<void>("tidy_duplicates_cancel");
export const removeDuplicates = (ids: string[]) => callNative<{ files: number; bytes: number; left: LeftOver[] }>("tidy_duplicates_remove", { ids });
export const openBin = () => callNative<void>("tidy_open_bin");

export type TidyPart = "duplicates" | "desktop" | "space";
export const showInExplorer = (part: TidyPart, id: string) => callNative<void>("tidy_show", { part, id });

export interface Preview {
  /** A data URL. */
  src: string;
  /** Only the program's icon, not a picture of the contents. */
  icon: boolean;
}

/** A small picture of a file, as Explorer would show it. */
export function usePreview(part: TidyPart, id: string | null) {
  return useQuery({ queryKey: ["tidy", "preview", part, id], queryFn: () => callNative<Preview | null>("tidy_preview", { part, id }), enabled: id !== null, staleTime: Number.POSITIVE_INFINITY, gcTime: 120_000, retry: false });
}

export interface DesktopItem {
  id: string;
  name: string;
  kind: string;
  bytes: number;
  days: number;
}

export interface DesktopPlan {
  count: number;
  targets: { library: string; folder: string; items: DesktopItem[] }[];
  staying: { name: string; kind: string; why: string }[];
  rounds: { id: string; at: number; files: number }[];
}

export const DESKTOP_KEY = ["tidy", "desktop"] as const;
export const DESKTOP_AGES = [0, 7, 30, 90] as const;
export const DEFAULT_AGE = 7;

/** Where the files on the desktop would go. Looking moves nothing. */
export function useDesktopPlan(days: number) {
  return useQuery({ queryKey: [...DESKTOP_KEY, days], queryFn: () => callNative<DesktopPlan>("tidy_desktop_plan", { days }), staleTime: 30_000 });
}

export interface Moved {
  files: number;
  left: LeftOver[];
}

export const applyDesktop = (ids: string[]) => callNative<Moved>("tidy_desktop_apply", { ids });
export const undoDesktop = (round: string) => callNative<Moved>("tidy_desktop_undo", { round });

export interface SpaceStatus {
  phase: "idle" | "looking" | "done" | "cancelled";
  paused: boolean;
  files: number;
  bytes: number;
  root: string | null;
  rootName: string | null;
  /** What the drive says is in use; only for a whole drive. */
  usedBytes: number | null;
}

/** Which part of the page can do something about a folder. */
export type SpaceAction = "temp" | "windows_temp" | "crash_dumps" | "recycle_bin" | "desktop" | "downloads" | "duplicates";

export interface SpaceEntry {
  /** None for everything that is too small to list. */
  id: string | null;
  name: string;
  /** "folder", "rest", or a file's kind. */
  kind: string;
  bytes: number;
  files: number;
  folder: string | null;
  action: SpaceAction | null;
}

export interface SpaceFolder {
  id: string;
  name: string;
  bytes: number;
  files: number;
  trail: { id: string; name: string }[];
  entries: SpaceEntry[];
  /** The biggest files anywhere, only in the top folder. */
  biggest: SpaceEntry[];
  action: SpaceAction | null;
  /** Folders Windows keeps closed. */
  closed: number;
  cloud: number;
}

export const SPACE_KEY = ["tidy", "space"] as const;

export function useSpace() {
  return useQuery({ queryKey: [...SPACE_KEY, "status"], queryFn: () => callNative<SpaceStatus>("tidy_space_status"), refetchInterval: (query) => (query.state.data?.phase === "looking" ? 500 : false) });
}

export function useSpaceFolder(id: string | null, enabled: boolean) {
  return useQuery({ queryKey: [...SPACE_KEY, "folder", id], queryFn: () => callNative<SpaceFolder>("tidy_space_folder", { id }), enabled, retry: false });
}

export const startSpace = (id: string) => callNative<void>("tidy_space_start", { id });
export const cancelSpace = () => callNative<void>("tidy_space_cancel");

export interface RegularPlan {
  enabled: boolean;
  /** 0 is Sunday. */
  weekday: number;
  time: string;
  temp: boolean;
  duplicates: boolean;
  desktop: boolean;
  leftovers: boolean;
}

export interface RegularView extends RegularPlan {
  lastRun: number | null;
  running: boolean;
  report: { at: number; freedBytes: number; duplicateFiles: number; duplicateBytes: number; desktopFiles: number; leftoverBytes: number } | null;
}

export const REGULAR_KEY = ["tidy", "regular"] as const;

export function useRegular() {
  return useQuery({ queryKey: REGULAR_KEY, queryFn: () => callNative<RegularView>("tidy_regular_get"), refetchInterval: (query) => (query.state.data?.running ? 5_000 : false) });
}

export const setRegular = (plan: RegularPlan) => callNative<RegularView>("tidy_regular_set", { plan });
export const dismissReport = () => callNative<void>("tidy_regular_dismiss");

const WEEKDAYS = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];

/** "Jeden Sonntag um 18:00", or "Aus". */
export function regularWords(plan: Pick<RegularPlan, "enabled" | "weekday" | "time">, use24Hour: boolean): string {
  return plan.enabled ? `Jeden ${WEEKDAYS[plan.weekday] ?? WEEKDAYS[0]} um ${clockTime(plan.time, use24Hour, "de-DE")}` : "Aus";
}

/** "heute um 14:20", "gestern um 14:20", "3. Dez. um 14:20". */
export function momentWords(at: number, now: Date, use24Hour: boolean): string {
  const date = new Date(at);
  const time = clockTime(`${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`, use24Hour, "de-DE");
  const startOf = (day: Date) => new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime();
  const days = Math.round((startOf(now) - startOf(date)) / 86_400_000);
  const day = days === 0 ? "heute" : days === 1 ? "gestern" : date.toLocaleDateString("de-DE", { day: "numeric", month: "short", year: date.getFullYear() === now.getFullYear() ? undefined : "numeric" });
  return `${day} um ${time}`;
}

/** Sizes the German way and without an empty decimal: "4,2 GB", "512 MB". */
export function size(bytes: number): string {
  return formatBytesDe(bytes);
}

/** "1 Datei", "1.284 Dateien". */
export function count(amount: number, one: string, many: string): string {
  return `${amount.toLocaleString("de-DE")} ${amount === 1 ? one : many}`;
}

/** How long a file has been lying around, roughly, the way one would say it. */
export function age(days: number): string {
  if (days <= 0) return "heute";
  if (days === 1) return "gestern";
  if (days < 60) return `vor ${days} Tagen`;
  if (days < 365) return `vor ${Math.floor(days / 30)} Monaten`;
  const years = Math.floor(days / 365);
  return years === 1 ? "vor einem Jahr" : `vor ${years} Jahren`;
}
