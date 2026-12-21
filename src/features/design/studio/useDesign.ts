import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { designOf, type NovaDesign, presetOf } from "@/design/design";
import { configureDock, DOCK_PREFS_KEY, dockStatus, setDockWidgets } from "@/features/dock/api";
import { listen } from "@tauri-apps/api/event";
import { DEFAULT_DOCK_PREFS, type DockHide, type DockPrefs, type DockWidget } from "@/features/dock/types";
import { configureIsland, ISLAND_STATUS_KEY, islandStatus } from "@/features/island/api";
import { commit, type History, redo, startHistory, undo } from "@/features/island/studio/history";
import { DEFAULT_ISLAND_PREFS, type IslandPrefs } from "@/features/island/types";
import { notifyError } from "@/features/notifications/store";
import { isDesktop } from "@/lib/native";
import { pickLook, useSettings } from "@/stores/settings";

/** Without Rust (the browser preview) the island's and dock's design live here, so leaving the page keeps them. */
const memory: { island?: IslandPrefs; dock?: DockPrefs; base?: string | null } = {};

/** Tests start from nothing set. */
export function forgetDesignMemory(): void {
  memory.island = undefined;
  memory.dock = undefined;
  memory.base = undefined;
}

/** How long a change waits before it is saved, so a dragged slider saves once. */
const SAVE_AFTER_MS = 300;

export interface DesignState {
  /** The design every surface wears now. */
  design: NovaDesign;
  /** The design when the studio opened (for "Vorher"), once known. */
  before: NovaDesign | null;
  /** Rust has answered (or there is no Rust: the browser preview). */
  ready: boolean;
  desktop: boolean;
  /** Puts on a design: the window at once, island and dock a moment later. `tag` merges a dragged slider into one step. */
  apply: (next: NovaDesign | ((now: NovaDesign) => NovaDesign), tag?: string) => void;
  undo: () => void;
  redo: () => void;
  canUndo: boolean;
  canRedo: boolean;
  /** The dock's preferences beyond its look (whether it replaces the taskbar). */
  dock: DockPrefs;
  /** The island's preferences, the rest of them included (to draw it as the user has it). */
  island: IslandPrefs;
  /** The preset the current design started from (changed since, perhaps), if any. */
  base: string | null;
  /** Switches the dock in for the taskbar, or out again (saved at once). */
  setDockEnabled: (enabled: boolean) => void;
  /** When the dock makes way for windows (saved at once). */
  setDockHide: (hide: DockHide) => void;
  /** A preset was put on: it is the new starting point. */
  setBase: (id: string | null) => void;
  /** The widgets in the dock. */
  widgets: readonly DockWidget[];
  /** Saved at once (and shown in the dock). */
  setWidgets: (widgets: DockWidget[]) => void;
}

/** The dock's saves, one after the other: Rust saves them in this order, and only the last
 * answer counts (an older one arriving late must not undo a newer choice). Only what changed
 * here is put onto what Rust has by then: the rest may have been set elsewhere meanwhile (the
 * setup over this page, the dock itself). */
const dockTurn: { chain: Promise<unknown>; count: number } = { chain: Promise.resolve(), count: 0 };

function sendDock(change: Partial<DockPrefs>, saved: (prefs: DockPrefs) => void, failure: string) {
  const turn = ++dockTurn.count;
  dockTurn.chain = dockTurn.chain
    .catch(() => {})
    .then(async () => configureDock({ ...(await dockStatus()), ...change }))
    .then(
      (answer) => {
        if (turn === dockTurn.count) saved(answer);
      },
      (error: unknown) => {
        notifyError(failure, error);
      },
    );
}

/**
 * The Design Studio's working design. It is the design itself, not a copy: the window's
 * look lives in the settings, the island's and the dock's in Rust, and every change shows
 * on all of them at once, can be taken back and is saved by itself.
 */
export function useDesign(): DesignState {
  const desktop = isDesktop();
  const client = useQueryClient();
  const islandQuery = useQuery({ queryKey: ISLAND_STATUS_KEY, queryFn: islandStatus, enabled: desktop });
  const dockQuery = useQuery({ queryKey: DOCK_PREFS_KEY, queryFn: dockStatus, enabled: desktop });
  const windowLook = useSettings(useShallow(pickLook));
  // What is known already: Rust's last answer in the cache, or what was set here before.
  const [island, setIsland] = useState<IslandPrefs>(() => client.getQueryData<{ prefs: IslandPrefs }>(ISLAND_STATUS_KEY)?.prefs ?? memory.island ?? DEFAULT_ISLAND_PREFS);
  const [dock, setDock] = useState<DockPrefs>(() => client.getQueryData<DockPrefs>(DOCK_PREFS_KEY) ?? memory.dock ?? DEFAULT_DOCK_PREFS);
  /** A design changed here that Rust doesn't have yet: what it says about that meanwhile is old. */
  const unsaved = useRef({ island: false, dock: false });

  // What Rust has: also what was changed elsewhere (the setup over this page, the dock itself).
  useEffect(() => {
    const prefs = islandQuery.data?.prefs;
    if (prefs) setIsland((now) => (unsaved.current.island ? { ...prefs, theme: now.theme, edge: now.edge, look: now.look, motion: now.motion } : prefs));
  }, [islandQuery.data]);
  useEffect(() => {
    const prefs = dockQuery.data;
    if (prefs) setDock((now) => (unsaved.current.dock ? { ...prefs, look: now.look } : prefs));
  }, [dockQuery.data]);

  const ready = !desktop || (islandQuery.data !== undefined && dockQuery.data !== undefined) || islandQuery.isError || dockQuery.isError;
  const design = useMemo(() => designOf(windowLook, island, dock.look), [windowLook, island, dock.look]);
  const [before, setBefore] = useState<NovaDesign | null>(null);
  const [base, setBaseState] = useState<string | null>(memory.base ?? null);
  useEffect(() => {
    if (!ready || before !== null) return;
    setBefore(design);
    // Opened on a preset: that is where changes start from.
    if (memory.base === undefined) {
      const id = presetOf(design)?.id ?? null;
      memory.base = id;
      setBaseState(id);
    }
  }, [ready, before, design]);
  const setDockPrefs = useCallback(
    (patch: Partial<Pick<DockPrefs, "enabled" | "hide">>) => {
      const next = { ...current.current.dock, ...patch };
      current.current = { ...current.current, dock: next };
      memory.dock = next;
      setDock(next);
      if (!desktop) return;
      // A look still waiting to be saved goes along.
      const look = timers.current.dock ? { look: next.look } : {};
      clearTimeout(timers.current.dock);
      timers.current.dock = undefined;
      // One after the other, so Rust saves them in this order; only the last answer is kept.
      sendDock({ ...patch, ...look }, (saved) => client.setQueryData(DOCK_PREFS_KEY, saved), "Das Dock ließ sich nicht umschalten");
    },
    [client, desktop],
  );
  // The widgets: saved at once, through their own command (the dock's edit mode changes them too).
  const setWidgets = useCallback(
    (widgets: DockWidget[]) => {
      const next = { ...current.current.dock, widgets };
      current.current = { ...current.current, dock: next };
      memory.dock = next;
      setDock(next);
      if (!desktop) return;
      setDockWidgets(widgets).then(
        (saved) => client.setQueryData(DOCK_PREFS_KEY, saved),
        (error: unknown) => notifyError("Die Widgets ließen sich nicht speichern", error),
      );
    },
    [client, desktop],
  );
  // Changed in the dock itself (its edit mode): the studio shows it too.
  useEffect(() => {
    if (!desktop) return;
    const stop = listen<DockPrefs>("dock://prefs", ({ payload }) => {
      const widgets = payload.widgets ?? [];
      if (JSON.stringify(widgets) === JSON.stringify(current.current.dock.widgets ?? [])) return;
      const next = { ...current.current.dock, widgets };
      current.current = { ...current.current, dock: next };
      memory.dock = next;
      setDock(next);
    });
    return () => void stop.then((unlisten) => unlisten());
  }, [desktop]);
  const setDockEnabled = useCallback((enabled: boolean) => setDockPrefs({ enabled }), [setDockPrefs]);
  const setDockHide = useCallback((hide: DockHide) => setDockPrefs({ hide }), [setDockPrefs]);
  const setBase = useCallback((id: string | null) => {
    memory.base = id;
    setBaseState(id);
  }, []);

  // Saving: a moment after the last change, to Rust; the window's look saves itself.
  const timers = useRef<{ island?: ReturnType<typeof setTimeout>; dock?: ReturnType<typeof setTimeout> }>({});
  const sendIsland = useCallback(() => {
    clearTimeout(timers.current.island);
    timers.current.island = undefined;
    const { theme, edge, look, motion } = current.current.island;
    islandStatus()
      .then(({ prefs }) => configureIsland({ ...prefs, theme, edge, look, motion }))
      .then(
        (status) => {
          unsaved.current.island = timers.current.island !== undefined;
          client.setQueryData(ISLAND_STATUS_KEY, status);
        },
        (error: unknown) => notifyError("Die Island ließ sich nicht ändern", error),
      );
  }, [client]);
  const sendDockLook = useCallback(() => {
    clearTimeout(timers.current.dock);
    timers.current.dock = undefined;
    sendDock(
      { look: current.current.dock.look },
      (saved) => {
        unsaved.current.dock = timers.current.dock !== undefined;
        client.setQueryData(DOCK_PREFS_KEY, saved);
      },
      "Das Dock ließ sich nicht ändern",
    );
  }, [client]);
  const save = useCallback(() => {
    if (!desktop) return;
    clearTimeout(timers.current.island);
    clearTimeout(timers.current.dock);
    timers.current = { island: setTimeout(sendIsland, SAVE_AFTER_MS), dock: setTimeout(sendDockLook, SAVE_AFTER_MS) };
  }, [desktop, sendIsland, sendDockLook]);

  const current = useRef({ design, island, dock });
  current.current = { design, island, dock };
  const write = useCallback(
    (next: NovaDesign) => {
      unsaved.current = { island: true, dock: true };
      useSettings.setState(next.window);
      const nextIsland = { ...current.current.island, ...next.island };
      const nextDock = { ...current.current.dock, look: next.dock };
      current.current = { design: next, island: nextIsland, dock: nextDock };
      memory.island = nextIsland;
      memory.dock = nextDock;
      setIsland(nextIsland);
      setDock(nextDock);
      save();
    },
    [save],
  );

  const [steps, setSteps] = useState<History<NovaDesign>>(() => startHistory(design));
  const apply = useCallback(
    (change: NovaDesign | ((now: NovaDesign) => NovaDesign), tag?: string) => {
      const now = current.current.design;
      const next = typeof change === "function" ? change(now) : change;
      setSteps((history) => commit({ ...history, present: now }, next, tag ?? null, Date.now()));
      write(next);
    },
    [write],
  );
  const back = useCallback(() => {
    const history = undo({ ...steps, present: current.current.design });
    if (history.present === current.current.design) return;
    setSteps(history);
    write(history.present);
  }, [steps, write]);
  const forward = useCallback(() => {
    const history = redo({ ...steps, present: current.current.design });
    if (history.present === current.current.design) return;
    setSteps(history);
    write(history.present);
  }, [steps, write]);

  useEffect(() => () => {
    // Leaving the studio saves what is still waiting.
    if (timers.current.island) sendIsland();
    if (timers.current.dock) sendDockLook();
  }, [sendIsland, sendDockLook]);

  return { design, before, ready, desktop, apply, undo: back, redo: forward, canUndo: steps.past.length > 0, canRedo: steps.future.length > 0, dock, island, base, setBase, setDockEnabled, setDockHide, widgets: dock.widgets ?? [], setWidgets };
}
