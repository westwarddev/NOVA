import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { notifyError } from "@/features/notifications/store";
import { callNative } from "@/lib/native";

export type Edge = "left" | "top" | "right" | "bottom";
/** Names beside the icons of open apps: never, while there is room, always. */
export type Labels = "hide" | "full" | "show";

/** Everything NOVA can set on Windows' taskbar; mirrors `SETTINGS` in windows_look/taskbar.rs. */
export interface TaskbarValues {
  align: "left" | "center";
  search: "hidden" | "icon" | "label" | "box";
  taskView: boolean;
  widgets: boolean;
  labels: Labels;
  labelsOther: Labels;
  smallIcons: "always" | "never" | "full";
  size: "normal" | "small";
  position: Edge;
  allDisplays: boolean;
  appsOn: "all" | "mainAndHere" | "here";
  seconds: boolean;
  badges: boolean;
  flashing: boolean;
  endTask: boolean;
  autoHide: boolean;
  /** The bar (and Start) light instead of dark. */
  light: boolean;
  accent: boolean;
  transparency: boolean;
}

export type TaskbarId = keyof TaskbarValues;

/** Why a setting can't be changed; mirrors `Lock` in Rust. */
export type TaskbarLock = "policy" | "windows" | "notYet" | "dock" | "failed";

export interface TaskbarRefused {
  id: TaskbarId;
  why: TaskbarLock;
  detail: string | null;
}

export interface TaskbarState {
  values: TaskbarValues;
  /** What differs from how Windows was before NOVA. */
  changed: TaskbarId[];
  locked: Partial<Record<TaskbarId, TaskbarLock>>;
  /** Written, but the bar on the screen shows it only after Explorer starts anew. */
  pending: TaskbarId[];
  /** NOVA's dock has the taskbar's place. */
  dock: boolean;
  displays: number;
  /** Windows' accent colour, "#rrggbb". */
  accent: string | null;
  refused: TaskbarRefused[];
}

/** How Windows 11 comes (what counts while a value isn't set). */
export const WINDOWS_DEFAULTS: TaskbarValues = {
  align: "center",
  search: "box",
  taskView: true,
  widgets: true,
  labels: "hide",
  labelsOther: "hide",
  smallIcons: "full",
  size: "normal",
  position: "bottom",
  allDisplays: true,
  appsOn: "all",
  seconds: false,
  badges: true,
  flashing: true,
  endTask: false,
  autoHide: false,
  light: true,
  accent: false,
  transparency: true,
};

/** What every look sets, so that going from one to the next leaves nothing of the last behind. The colour stays the user's. */
type LookValues = Pick<TaskbarValues, "align" | "search" | "taskView" | "labels" | "labelsOther" | "smallIcons" | "size" | "position" | "autoHide" | "badges" | "seconds">;

export interface TaskbarLook {
  id: string;
  name: string;
  mood: string;
  values: LookValues;
}

const PLAIN: LookValues = { align: "center", search: "box", taskView: true, labels: "hide", labelsOther: "hide", smallIcons: "full", size: "normal", position: "bottom", autoHide: false, badges: true, seconds: false };

export const TASKBAR_LOOKS: readonly TaskbarLook[] = [
  { id: "tidy", name: "Aufgeräumt", mood: "Kleine Suche", values: { ...PLAIN, search: "icon", taskView: false } },
  { id: "classic", name: "Klassisch links", mood: "Mit App-Namen", values: { ...PLAIN, align: "left", search: "icon", labels: "show", labelsOther: "show" } },
  { id: "bare", name: "Das Nötigste", mood: "Klein, nur Apps", values: { ...PLAIN, search: "hidden", taskView: false, size: "small", badges: false } },
  { id: "room", name: "Viel Platz", mood: "Blendet sich aus", values: { ...PLAIN, search: "icon", taskView: false, autoHide: true } },
  { id: "side", name: "Seitenleiste", mood: "Am linken Rand", values: { ...PLAIN, search: "icon", taskView: false, position: "left" } },
  { id: "windows", name: "Standard", mood: "Wie ab Werk", values: PLAIN },
];

const ids = (values: Partial<TaskbarValues>) => Object.keys(values) as TaskbarId[];

/** The looks that make sense here: one that lives from a setting this PC can't change is left out. */
export function looksFor(locked: TaskbarState["locked"]): readonly TaskbarLook[] {
  return TASKBAR_LOOKS.filter((look) => !(look.id === "side" && locked.position) && !(look.id === "room" && locked.autoHide));
}

/** What of `wanted` has to be changed: what is different already and can be set. */
export function changesTo(state: Pick<TaskbarState, "values" | "locked">, wanted: Partial<TaskbarValues>): Partial<TaskbarValues> {
  return Object.fromEntries(ids(wanted).filter((id) => wanted[id] !== state.values[id] && !state.locked[id]).map((id) => [id, wanted[id]]));
}

/** The look the taskbar wears, if it is one of NOVA's. */
export function lookOf(state: Pick<TaskbarState, "values" | "locked">): TaskbarLook | null {
  return looksFor(state.locked).find((look) => ids(changesTo(state, look.values)).length === 0) ?? null;
}

/** Windows hides the bar by itself only at the bottom: another edge switches that off, and hiding brings it down. */
export function togetherWith(values: TaskbarValues, change: Partial<TaskbarValues>): Partial<TaskbarValues> {
  if (change.position && change.position !== "bottom" && values.autoHide) return { ...change, autoHide: false };
  if (change.autoHide && values.position !== "bottom") return { ...change, position: "bottom" };
  return change;
}

export type BarColour = "dark" | "light" | "accent";
/** Windows shows its accent colour on a dark bar only, so the three go as one choice. */
export const colourOf = (values: Pick<TaskbarValues, "light" | "accent">): BarColour => (values.light ? "light" : values.accent ? "accent" : "dark");
export const withColour = (colour: BarColour): Pick<TaskbarValues, "light" | "accent"> => ({ light: colour === "light", accent: colour === "accent" });

const KEY = ["windows", "taskbar"] as const;

const load = () => callNative<TaskbarState>("windows_taskbar_state");
const save = (values: Partial<TaskbarValues>) => callNative<TaskbarState>("windows_taskbar_set", { changes: ids(values).map((id) => ({ id, value: values[id] })) });
const restore = () => callNative<TaskbarState>("windows_taskbar_restore");
const restart = () => callNative<TaskbarState>("windows_taskbar_restart");

export type TaskbarPage = "taskbar" | "colours" | "windhawk" | "translucenttb";
/** Opens one of the pages Rust knows by name. */
export const openTaskbarPage = (page: TaskbarPage) => callNative<void>("windows_taskbar_open", { page }).catch((error: unknown) => notifyError("Die Seite ließ sich nicht öffnen", error));

/** How often the panel looks whether something was changed in Windows itself (ms). */
const LOOK_AGAIN_MS = 3000;

/**
 * Windows' taskbar as it is now, and everything to change it with. A change shows at once and
 * is then replaced by what Windows really has; changes go to Windows one after the other.
 */
export function useWindowsTaskbar() {
  const client = useQueryClient();
  const [refused, setRefused] = useState<TaskbarRefused[]>([]);
  const query = useQuery({
    queryKey: KEY,
    queryFn: load,
    retry: false,
    refetchOnWindowFocus: true,
    refetchInterval: (now) => (now.state.data && client.isMutating({ mutationKey: KEY }) === 0 ? LOOK_AGAIN_MS : false),
  });

  const shared = { mutationKey: KEY, scope: { id: "windows-taskbar" } };
  // Only the last answer counts: an earlier one doesn't know what was clicked since.
  const keep = (state: TaskbarState) => {
    if (client.isMutating({ mutationKey: KEY }) <= 1) client.setQueryData(KEY, state);
  };
  const failed = (title: string) => (error: unknown) => {
    notifyError(title, error);
    void client.invalidateQueries({ queryKey: KEY });
  };
  const setting = useMutation({
    ...shared,
    mutationFn: save,
    onMutate: async (values: Partial<TaskbarValues>) => {
      setRefused([]);
      await client.cancelQueries({ queryKey: KEY });
      client.setQueryData<TaskbarState>(KEY, (now) => now && { ...now, values: { ...now.values, ...values } });
    },
    onSuccess: (state) => {
      setRefused(state.refused);
      keep(state);
    },
    onError: failed("Die Taskleiste ließ sich nicht ändern"),
  });
  const back = useMutation({ ...shared, mutationFn: restore, onSuccess: keep, onError: failed("Nicht alles ist zurück auf Original") });
  const anew = useMutation({ ...shared, mutationFn: restart, onSuccess: keep, onError: failed("Die Taskleiste ließ sich nicht neu starten") });

  const state = query.data;
  return {
    state,
    error: query.error,
    retry: () => void query.refetch(),
    /** What the last change couldn't do, until the next one. */
    refused,
    set: (change: Partial<TaskbarValues>) => {
      if (!state) return;
      const changes = changesTo(state, togetherWith(state.values, change));
      if (ids(changes).length > 0) setting.mutate(changes);
    },
    restore: () => back.mutate(),
    restoring: back.isPending,
    restart: () => anew.mutate(),
    restarting: anew.isPending,
  };
}
