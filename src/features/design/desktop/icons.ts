import { Channel } from "@tauri-apps/api/core";
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { create } from "zustand";
import { callNative, isDesktop } from "@/lib/native";

// The icons on the desktop: what lies there, and NOVA's glass tiles on them.
// Mirrors src-tauri/src/windows_look/icons/commands.rs.

export type TileStyle = "fog" | "clear" | "milk" | "graphite" | "color" | "kiln";
export type TintFrom = "none" | "logo" | "accent" | "wallpaper";

export interface TileLook {
  style: TileStyle;
  /** 0 (nearly square) to 100 (a circle). */
  corners: number;
  /** How much of the tile the logo takes, in percent. */
  logo: number;
  tint: TintFrom;
  /** The colour for "accent" and "wallpaper": Rust doesn't know which one it is right now. */
  color: string;
  strength: number;
  /** Square pictures (most games) fill the whole tile. */
  fill: boolean;
}

export const DEFAULT_TILE: TileLook = { style: "fog", corners: 46, logo: 68, tint: "logo", color: "#8fb6ff", strength: 70, fill: false };

/** "shared": on the desktop of all accounts, needs administrator rights. "other": NOVA leaves it alone. */
export type IconKind = "own" | "shared" | "system" | "folder" | "other";

export interface DeskIcon {
  id: string;
  name: string;
  kind: IconKind;
  /** Wears one of NOVA's tiles (a folder: one of NOVA's looks). */
  dressed: boolean;
  /** Where the picture lies on the screen (its pixels); null when it lies on another screen. */
  x: number | null;
  y: number | null;
}

export interface DeskScreen {
  width: number;
  height: number;
  /** How large an icon is, in pixels of the screen. */
  icon: number;
  scale: number;
}

export interface FolderLook {
  style: TileStyle;
  color: string;
  sign: string | null;
}

export interface DeskScan {
  screen: DeskScreen | null;
  items: DeskIcon[];
  look: TileLook;
  skipped: string[];
  auto: boolean;
  shared: boolean;
  applied: boolean;
  /** "pending": switched since Explorer started, so it doesn't show yet. */
  arrows: { state: "shown" | "hidden" | "other"; pending: boolean };
  folders: Record<string, FolderLook>;
  /** The desktop lies in OneDrive: other PCs get the shortcuts, but not the pictures of the tiles. */
  synced?: boolean;
}

/** How Windows' administrator question ended. */
export type Answer = "done" | "cancelled" | "failed";

export interface Outcome {
  dressed: number;
  back: number;
  left: { name: string; reason: string }[];
  asked: Answer | null;
}

export interface Progress {
  done: number;
  total: number;
}

const KEY = ["desktop-icons"] as const;
export const SCAN_KEY = [...KEY, "scan"] as const;
/** What "Alles zurück auf Original" lists; every change here may change it. */
export const STATUS_KEY = ["windows-look", "status"] as const;

/** The desktop as it is. Looked at again whenever NOVA's window comes to the front. */
export function useDeskScan() {
  return useQuery({ queryKey: SCAN_KEY, queryFn: () => callNative<DeskScan>("windows_desktop_scan"), retry: false, staleTime: 3000, refetchOnWindowFocus: true });
}

export type Pictures = Readonly<Record<string, string>>;

/** Pictures of these icons, `size` pixels large: as they are without NOVA, or (with a look) as tiles. */
export function usePictures(ids: readonly string[], size: number, look: TileLook | null): Pictures | undefined {
  return useQuery({
    queryKey: [...KEY, "pictures", size, look, ids],
    queryFn: async () => {
      const shown = await callNative<{ id: string; url: string | null }[]>("windows_desktop_pictures", { ids, look, size });
      return Object.fromEntries(shown.flatMap(({ id, url }) => (url ? [[id, url]] : [])));
    },
    enabled: isDesktop() && ids.length > 0,
    // The old tiles stay until the new ones are drawn.
    placeholderData: keepPreviousData,
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 30_000,
    retry: false,
  }).data;
}

/** Pictures of folders in these looks, in the same order. */
export function useFolderPictures(looks: readonly FolderLook[], size: number): readonly string[] | undefined {
  return useQuery({
    queryKey: [...KEY, "folder-pictures", size, looks],
    queryFn: () => callNative<string[]>("windows_folders_pictures", { looks, size }),
    enabled: isDesktop() && looks.length > 0,
    placeholderData: keepPreviousData,
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 30_000,
    retry: false,
  }).data;
}

/** A value once it has come to rest: a slider on the move doesn't draw every step. */
export function useSettled<T>(value: T, ms = 80): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return settled;
}

/** What was changed on the page and not applied yet. It outlives the tab, but not NOVA. */
export interface Draft {
  look: TileLook | null;
  skipped: string[] | null;
  shared: boolean | null;
}
export const useDraft = create<Draft>(() => ({ look: null, skipped: null, shared: null }));

/** The look to draw: with the colour NOVA's accent or the wallpaper has right now. */
export function withColour(look: TileLook, accent: string, wallpaper: string | null): TileLook {
  const color = look.tint === "accent" ? accent : look.tint === "wallpaper" ? (wallpaper ?? accent) : look.color;
  return color.toLowerCase() === look.color.toLowerCase() ? look : { ...look, color: color.toLowerCase() };
}

export function sameTile(a: TileLook, b: TileLook): boolean {
  const coloured = a.tint === "accent" || a.tint === "wallpaper";
  return a.style === b.style && a.corners === b.corners && a.logo === b.logo && a.tint === b.tint && a.fill === b.fill && (a.tint === "none" || a.strength === b.strength) && (!coloured || a.color.toLowerCase() === b.color.toLowerCase());
}

/** The icons that can wear a tile at all. */
export const tileable = (items: readonly DeskIcon[]) => items.filter((item) => item.kind === "own" || item.kind === "shared" || item.kind === "system");

/** The icons that take part. */
export function partOf(items: readonly DeskIcon[], skipped: readonly string[], shared: boolean): DeskIcon[] {
  const off = new Set(skipped);
  return tileable(items).filter((item) => !off.has(item.id) && (item.kind !== "shared" || shared));
}

export interface Plan {
  look: TileLook;
  skipped: readonly string[];
  shared: boolean;
}

export type PlanState = "new" | "change" | "rest" | "done";

/** What "Anwenden" would do: "new" puts tiles on for the first time, "change" restyles, "rest" reaches icons that have none yet. */
export function planState(scan: DeskScan, plan: Plan): PlanState {
  if (!scan.applied) return "new";
  const known = new Set(tileable(scan.items).map((item) => item.id));
  const here = (ids: readonly string[]) => ids.filter((id) => known.has(id)).sort().join();
  if (!sameTile(plan.look, scan.look) || plan.shared !== scan.shared || here(plan.skipped) !== here(scan.skipped)) return "change";
  return partOf(scan.items, plan.skipped, plan.shared).some((item) => !item.dressed) ? "rest" : "done";
}

export const icons = (count: number) => (count === 1 ? "1 Icon" : `${count} Icons`);

/** How it went, in a sentence or two. `what` names one and many: icons, or folders. */
export function outcomeText(outcome: Outcome, what: (count: number) => string = icons): string {
  const parts: string[] = [];
  if (outcome.dressed > 0) parts.push(`${what(outcome.dressed)} angepasst`);
  if (outcome.back > 0) parts.push(`${what(outcome.back)} wieder im Original`);
  if (outcome.left.length > 0) parts.push(`${outcome.left.length} übersprungen`);
  if (parts.length === 0 && outcome.asked !== "cancelled" && outcome.asked !== "failed") parts.push("Es gab nichts zu ändern");
  const said = parts.length > 0 ? `${parts.join(", ")}.` : "";
  const asked = outcome.asked === "cancelled" ? "Die Icons für alle Konten bleiben, wie sie sind: Windows hat kein Ja bekommen." : outcome.asked === "failed" ? "Bei den Icons für alle Konten hat es trotz Erlaubnis nicht geklappt." : "";
  return [said, asked].filter(Boolean).join(" ");
}

/** Puts tiles on and takes them off, and says how far it is and how it went. */
export function useTiles() {
  const client = useQueryClient();
  const [progress, setProgress] = useState<Progress | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [error, setError] = useState<string | null>(null);
  const work = useMutation({
    mutationFn: async (plan: Plan | null) => {
      setProgress(null);
      setOutcome(null);
      setError(null);
      const channel = new Channel<Progress>();
      channel.onmessage = setProgress;
      return plan ? callNative<Outcome>("windows_icons_apply", { ...plan, progress: channel }) : callNative<Outcome>("windows_icons_restore", { progress: channel });
    },
    onSuccess: setOutcome,
    onError: (reason) => setError(reason instanceof Error ? reason.message : String(reason)),
    onSettled: () => Promise.all([client.invalidateQueries({ queryKey: SCAN_KEY }), client.invalidateQueries({ queryKey: STATUS_KEY })]),
  });
  return {
    busy: work.isPending,
    /** Puts tiles on (a plan) or takes them all off (null). */
    working: work.isPending ? (work.variables ? ("apply" as const) : ("restore" as const)) : null,
    /** What the outcome is about. */
    done: outcome && !work.isPending ? (work.variables ? ("apply" as const) : ("restore" as const)) : null,
    progress,
    outcome,
    error,
    apply: (plan: Plan) => work.mutate(plan),
    restore: () => work.mutate(null),
    forget: () => {
      setOutcome(null);
      setError(null);
    },
  };
}
