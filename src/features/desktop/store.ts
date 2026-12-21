import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { create } from "zustand";
import { notifyError } from "@/features/notifications/store";
import { callNative, isDesktop } from "@/lib/native";
import { type DesktopDisplay, type DesktopLayout, type DesktopStatus, EMPTY_LAYOUT, MAIN_DISPLAY } from "./types";

// What is on the desktop, as every NOVA window sees it: Rust keeps it, changes show at once
// here and are sent along. Two windows may change it (the studio, and the desktop while it is
// arranged): each hears what the other did.

export const EVENT_STATE = "desktop://state";

/** The browser preview has no Windows: one display, and everything is kept in memory. */
const SAMPLE_DISPLAY: DesktopDisplay = { key: MAIN_DISPLAY, name: "Hauptbildschirm", primary: true, width: 1536, height: 864, free: { x: 0, y: 0, w: 1536, h: 816 } };
const START: DesktopStatus = { prefs: { enabled: false, displays: {} }, displays: [SAMPLE_DISPLAY], mode: "off", editing: null, canUndo: false, canRedo: false, data: {}, runs: {}, material: "glass" };

interface DesktopLayerStore {
  status: DesktopStatus;
  /** Rust has answered (or there is none to ask). */
  ready: boolean;
  /** It could not be read. */
  failed: boolean;
}

export const useDesktopLayer = create<DesktopLayerStore>(() => ({ status: START, ready: false, failed: false }));

/** Changes sent and not yet answered: until then what is shown here is the newest there is. */
let pending = 0;
/** An answer was passed over, or something failed: what Rust has is read once all are in. */
let missed = false;
/** One after the other: Rust works on several at once, and the last one sent must be the last one kept. */
let line: Promise<unknown> = Promise.resolve();
const past: DesktopStatus["prefs"]["displays"][] = [];
const future: DesktopStatus["prefs"]["displays"][] = [];

const take = (status: DesktopStatus) => useDesktopLayer.setState({ status, ready: true, failed: false });
const patch = (change: Partial<DesktopStatus>) => useDesktopLayer.setState((s) => ({ status: { ...s.status, ...change } }));

async function ask(command: string, args: Record<string, unknown>, sorry: string): Promise<boolean> {
  pending++;
  const turn = line.then(() => callNative<DesktopStatus>(command, args));
  line = turn.catch(() => {});
  try {
    const status = await turn;
    if (pending === 1 && !missed) take(status);
    else missed = true;
    return true;
  } catch (error) {
    missed = true;
    notifyError(sorry, error);
    return false;
  } finally {
    pending--;
    if (pending === 0 && missed) {
      missed = false;
      void reload();
    }
  }
}

/** Reads it afresh. */
export async function reload(): Promise<void> {
  if (!isDesktop()) {
    useDesktopLayer.setState({ ready: true });
    return;
  }
  try {
    const status = await callNative<DesktopStatus>("desktop_layer_status");
    if (pending === 0) take(status);
  } catch {
    useDesktopLayer.setState((s) => ({ failed: !s.ready }));
  }
}

/** Follows what is on the desktop while the component is there. */
export function useDesktopStatus(): DesktopLayerStore {
  useEffect(() => {
    void reload();
    if (!isDesktop()) return;
    const stops = [
      listen<DesktopStatus>(EVENT_STATE, ({ payload }) => {
        if (pending === 0) take(payload);
      }),
      // The dock's widgets share their data with the desktop's, and its material is the design's.
      listen("dock://prefs", () => void reload()),
      listen("dock://mode", () => void reload()),
    ];
    return () => stops.forEach((stop) => void stop.then((unlisten) => unlisten()).catch(() => {}));
  }, []);
  return useDesktopLayer();
}

export const layoutOf = (status: DesktopStatus, display: string): DesktopLayout => status.prefs.displays[display] ?? EMPTY_LAYOUT;

/** One display's widgets as they are now. `tag`: what it is about (many small steps become one). */
export async function arrange(display: string, layout: DesktopLayout, tag?: string): Promise<boolean> {
  const { status } = useDesktopLayer.getState();
  const displays = { ...status.prefs.displays, [display]: layout };
  if (!isDesktop()) {
    past.push(status.prefs.displays);
    future.length = 0;
  }
  patch({ prefs: { ...status.prefs, displays }, canUndo: true, canRedo: false });
  return isDesktop() ? ask("desktop_layer_arrange", { display, layout, tag: tag ?? null }, "Das ließ sich nicht speichern") : true;
}

/** Takes the last change back, or does it again. */
export async function step(back: boolean): Promise<void> {
  if (isDesktop()) {
    await ask("desktop_layer_step", { back }, back ? "Das ließ sich nicht zurücknehmen" : "Das ließ sich nicht wiederholen");
    return;
  }
  const { status } = useDesktopLayer.getState();
  const [from, to] = back ? [past, future] : [future, past];
  const displays = from.pop();
  if (!displays) return;
  to.push(status.prefs.displays);
  patch({ prefs: { ...status.prefs, displays }, canUndo: past.length > 0, canRedo: future.length > 0 });
}

export async function switchDesktop(enabled: boolean): Promise<boolean> {
  const { status } = useDesktopLayer.getState();
  patch({ prefs: { ...status.prefs, enabled }, mode: enabled ? "on" : "off" });
  return isDesktop() ? ask("desktop_layer_switch", { enabled }, "Die Desktop-Widgets ließen sich nicht umschalten") : true;
}

/** Arranging on the desktop itself (`null` ends it). */
export async function editDesktop(display: string | null): Promise<boolean> {
  if (isDesktop()) return ask("desktop_layer_edit", { display }, "Der Desktop ließ sich nicht öffnen");
  patch({ editing: display });
  return true;
}

/** Shows the desktop for some seconds; every window comes back by itself. */
export async function previewDesktop(seconds: number): Promise<boolean> {
  return isDesktop() ? ask("desktop_layer_preview", { seconds }, "Der Desktop ließ sich nicht zeigen") : true;
}

/** Tests start from an empty desktop. */
export function forgetDesktop(status: Partial<DesktopStatus> = {}): void {
  pending = 0;
  missed = false;
  line = Promise.resolve();
  past.length = 0;
  future.length = 0;
  useDesktopLayer.setState({ status: { ...START, ...status }, ready: false, failed: false });
}
