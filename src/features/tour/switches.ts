import { useIsMutating, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { configureDock, DOCK_PREFS_KEY, dockStatus, setDockWidgets } from "@/features/dock/api";
import type { DockWidget } from "@/features/dock/types";
import { type TaskbarState, type TaskbarValues, useWindowsTaskbar } from "@/features/design/windows/taskbar";
import type { Arrangement } from "@/features/desktop/arrangements";
import { arrange, layoutOf, reload, switchDesktop, useDesktopStatus } from "@/features/desktop/store";
import { MAIN_DISPLAY } from "@/features/desktop/types";
import { configureIsland, ISLAND_STATUS_KEY, islandStatus } from "@/features/island/api";
import { isDesktop } from "@/lib/native";

// What the setup may switch on this PC, each through the same commands as the Design Studio.
// Every one of them says what is really so, and what went wrong as a plain sentence beside its
// switch: the setup goes on either way.

export interface PcSwitch {
  on: boolean;
  /** Known and not changing right now. */
  ready: boolean;
  /** What went wrong, for the user as it is. */
  problem: string | null;
  set: (on: boolean) => void;
  /** Asks again what is so, after it couldn't be read. */
  retry: () => void;
}

const DIDNT_CHANGE = "Das hat gerade nicht geklappt. Versuch es noch mal.";
const NO_ANSWER = "Das antwortet gerade nicht.";

export function useDockSwitch(): PcSwitch {
  const client = useQueryClient();
  const query = useQuery({ queryKey: DOCK_PREFS_KEY, queryFn: dockStatus, enabled: isDesktop() });
  const change = useMutation({
    // On top of what Rust has this moment: the look chosen a step before may just have been saved.
    mutationFn: async (enabled: boolean) => configureDock({ ...(await dockStatus()), enabled }),
    onSuccess: (prefs) => client.setQueryData(DOCK_PREFS_KEY, prefs),
  });
  return {
    on: change.isPending ? change.variables : (query.data?.enabled ?? false),
    ready: query.data !== undefined && !change.isPending,
    problem: change.isError ? DIDNT_CHANGE : query.isError ? NO_ANSWER : null,
    set: change.mutate,
    retry: () => void query.refetch(),
  };
}

const kinds = (widgets: readonly DockWidget[]) => widgets.map((widget) => widget.kind).sort().join();

/** The suggested widgets in the dock. `own`: the user has put some there already, and those stay. */
export function useDockWidgets(suggested: readonly DockWidget[]): PcSwitch & { own: boolean } {
  const client = useQueryClient();
  const query = useQuery({ queryKey: DOCK_PREFS_KEY, queryFn: dockStatus, enabled: isDesktop() });
  const placed = useRef<string | null>(null);
  const now = query.data?.widgets ?? [];
  const change = useMutation({
    mutationFn: async (on: boolean) => {
      const next = on ? [...suggested] : [];
      placed.current = kinds(next);
      return setDockWidgets(next);
    },
    onSuccess: (prefs) => client.setQueryData(DOCK_PREFS_KEY, prefs),
  });
  return {
    on: change.isPending ? change.variables : now.length > 0,
    own: !change.isPending && now.length > 0 && kinds(now) !== placed.current && kinds(now) !== kinds(suggested),
    ready: query.data !== undefined && !change.isPending,
    problem: change.isError ? DIDNT_CHANGE : null,
    set: change.mutate,
    retry: () => void query.refetch(),
  };
}

export function useIslandSwitch(): PcSwitch {
  const client = useQueryClient();
  const query = useQuery({ queryKey: ISLAND_STATUS_KEY, queryFn: islandStatus, enabled: isDesktop() });
  const change = useMutation({
    mutationFn: async (enabled: boolean) => configureIsland({ ...(await islandStatus()).prefs, enabled }),
    onSuccess: (status) => client.setQueryData(ISLAND_STATUS_KEY, status),
  });
  return {
    on: change.isPending ? change.variables : (query.data?.prefs.enabled ?? false),
    ready: query.data !== undefined && !change.isPending,
    problem: change.isError ? DIDNT_CHANGE : query.isError ? NO_ANSWER : null,
    set: change.mutate,
    retry: () => void query.refetch(),
  };
}

/** What "tidy" changes, and nothing else: whoever has their icons on the left keeps them there. */
export const TIDY = { search: "icon", taskView: false } as const satisfies Partial<TaskbarValues>;
const isTidy = ({ search, taskView }: TaskbarValues) => search !== "box" && search !== "label" && !taskView;
const byNova = (state: TaskbarState) => state.changed.some((id) => id in TIDY);

export interface TidyTaskbar extends PcSwitch {
  state: TaskbarState | undefined;
  /** It was like that before NOVA, so there is nothing to switch. */
  already: boolean;
  /** Can't be changed right now: NOVA's dock has its place, or Windows doesn't let anyone. */
  locked: "dock" | "windows" | null;
}

/** Windows' own taskbar with less on it, for whoever keeps it. */
export function useTidyTaskbar(): TidyTaskbar {
  const taskbar = useWindowsTaskbar();
  const { state } = taskbar;
  const before = useRef<Pick<TaskbarValues, "search" | "taskView"> | null>(null);
  const [wanted, setWanted] = useState<boolean | null>(null);
  const changing = useIsMutating({ mutationKey: ["windows", "taskbar"] }) > 0;
  const on = state ? isTidy(state.values) : false;
  // A change shows at once and jumps back when Windows didn't take it.
  const failed = wanted !== null && !changing && wanted !== on;
  return {
    state,
    on,
    already: state !== undefined && on && !byNova(state) && before.current === null,
    locked: state?.dock ? "dock" : state?.locked.search && state.locked.taskView ? "windows" : null,
    ready: state !== undefined,
    problem: taskbar.refused.some(({ id }) => id in TIDY) ? "Windows lässt das gerade nicht zu." : taskbar.error ? NO_ANSWER : failed ? DIDNT_CHANGE : null,
    set: (tidy) => {
      if (!state) return;
      setWanted(tidy);
      if (tidy) {
        before.current = { search: state.values.search, taskView: state.values.taskView };
        taskbar.set(TIDY);
      } else if (state.changed.every((id) => id in TIDY)) {
        // Nothing but this was changed: exactly as Windows had it.
        taskbar.restore();
      } else {
        taskbar.set(before.current ?? { search: "box", taskView: true });
      }
    },
    retry: taskbar.retry,
  };
}

/** Widgets on the desktop: what is there already, or else the suggested arrangement. */
export function useDesktopSwitch(suggested: Arrangement): PcSwitch {
  const { status, ready, failed } = useDesktopStatus();
  const [refused, setRefused] = useState(false);
  const change = async (on: boolean) => {
    setRefused(false);
    const filled = !on || layoutOf(status, MAIN_DISPLAY).widgets.length > 0 || (await arrange(MAIN_DISPLAY, suggested.build()));
    if (!filled || !(await switchDesktop(on))) setRefused(true);
  };
  return {
    on: status.prefs.enabled,
    ready,
    problem: failed ? NO_ANSWER : refused ? DIDNT_CHANGE : null,
    set: (on) => void change(on),
    retry: () => void reload(),
  };
}
