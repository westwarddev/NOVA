import { useQuery } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import { create } from "zustand";
import type { Forecast } from "@/features/live/api";
import { callNative, isDesktop } from "@/lib/native";
import type { DockWidget, DockWidgetSize, DockWidgetZone } from "../types";

// ---------------------------------------------------------------------------
// What a widget keeps (a note's text, a running timer): in NOVA's database, one entry each
// ---------------------------------------------------------------------------

/** Which window this is: what it says to the others ("dock", or the desktop's own name). */
let host = "dock";
export const widgetHost = () => host;
export function setWidgetHost(name: string): void {
  host = name;
}

const useKept = create<{ data: Record<string, unknown>; read: Record<string, true> }>(() => ({ data: {}, read: {} }));
const asked = new Set<string>();
/** Saves waiting (typing): the value, and the timer that sends it. */
const saving = new Map<string, { value: unknown; timer: ReturnType<typeof setTimeout> }>();

let hearing = false;
/** The same widget may be in the dock and on the desktop: what it keeps is one thing, and what
 * one window writes the others show at once. Something typed here that isn't saved yet stays:
 * it is the newer one, and is written a moment later. */
function hearOthers() {
  if (hearing || !isDesktop()) return;
  hearing = true;
  listen<{ id: string; value: string; from: string }>("dock://widget-data", ({ payload }) => {
    const { id, value, from } = payload;
    if (from === host || !asked.has(id) || saving.has(id)) return;
    try {
      const next: unknown = JSON.parse(value);
      useKept.setState((s) => ({ data: { ...s.data, [id]: next }, read: s.read[id] ? s.read : { ...s.read, [id]: true } }));
    } catch {
      // Nothing readable: what is shown stays.
    }
  }).catch(() => {
    hearing = false;
  });
}

/** Reads what a widget kept. `fresh` (a picture): again each time, over what was read before;
 * else once, and never over a change made here meanwhile. A failed read is tried again later. */
function load(id: string, fresh: boolean) {
  if (!fresh) hearOthers();
  if (!fresh && asked.has(id)) return;
  asked.add(id);
  callNative<string | null>("dock_widget_data", { id, value: null }).then(
    (raw) => {
      const read = (s: { read: Record<string, true> }) => (s.read[id] ? s.read : { ...s.read, [id]: true as const });
      let value: unknown;
      try {
        value = raw ? JSON.parse(raw) : undefined;
      } catch {
        value = undefined;
      }
      if (value === undefined) {
        useKept.setState((s) => ({ read: read(s) }));
        return;
      }
      useKept.setState((s) => (!fresh && id in s.data ? { read: read(s) } : { data: { ...s.data, [id]: value }, read: read(s) }));
    },
    () => asked.delete(id),
  );
}

function send(id: string, value: unknown) {
  void callNative("dock_widget_data", { id, value: JSON.stringify(value) }).catch(() => {});
}

function save(id: string, value: unknown, delay: number) {
  const waiting = saving.get(id);
  if (waiting) clearTimeout(waiting.timer);
  if (delay <= 0) {
    saving.delete(id);
    send(id, value);
    return;
  }
  saving.set(id, {
    value,
    timer: setTimeout(() => {
      saving.delete(id);
      send(id, value);
    }, delay),
  });
}

/** Everything still waiting goes now (the page is going away: the dock moved or NOVA ends). */
export function flushWidgetData(): void {
  for (const [id, { value, timer }] of saving) {
    clearTimeout(timer);
    send(id, value);
  }
  saving.clear();
}
if (typeof window !== "undefined") {
  window.addEventListener("pagehide", flushWidgetData);
  window.addEventListener("beforeunload", flushWidgetData);
}

/** Widgets that left the bar: their last words are saved, and nothing of theirs is held here
 * anymore. Rust keeps it for when they, or another of their kind, come back (dock/kept.rs). */
export function dropWidgetData(ids: readonly string[]): void {
  if (!ids.length) return;
  for (const id of ids) {
    const waiting = saving.get(id);
    if (waiting) {
      clearTimeout(waiting.timer);
      send(id, waiting.value);
    }
    saving.delete(id);
    asked.delete(id);
  }
  useKept.setState((s) => ({ data: Object.fromEntries(Object.entries(s.data).filter(([id]) => !ids.includes(id))), read: Object.fromEntries(Object.entries(s.read).filter(([id]) => !ids.includes(id))) as Record<string, true> }));
}

/** Tests start from nothing kept. */
export function forgetWidgetData(): void {
  useKept.setState({ data: {}, read: {} });
  asked.clear();
}

/**
 * Whether what a widget kept was read (or there was nothing to read). A widget that changes its
 * state by itself (not on a click) waits for it: written before, it would replace what was kept.
 * While the read fails (it is tried again), it stays false.
 */
export function useWidgetDataRead(id: string): boolean {
  return useKept((s) => Boolean(s.read[id]));
}

/**
 * A widget's own state, shared by its tile and its card and kept in NOVA's database. A picture
 * of it (`keep` false: the studio, the gallery) shows what is kept but keeps nothing itself.
 */
export function useWidgetData<T>(id: string, fallback: T, keep = true, delay = 0): [T, (next: T | ((now: T) => T)) => void] {
  // A picture reads afresh each time it is drawn (the dock may have changed it since).
  useEffect(() => load(id, !keep), [id, keep]);
  const stored = useKept((s) => s.data[id]) as T | undefined;
  const fallbackRef = useRef(fallback);
  fallbackRef.current = fallback;
  const set = useCallback(
    (next: T | ((now: T) => T)) => {
      const now = (useKept.getState().data[id] as T | undefined) ?? fallbackRef.current;
      const value = typeof next === "function" ? (next as (now: T) => T)(now) : next;
      useKept.setState((s) => ({ data: { ...s.data, [id]: value } }));
      if (keep) save(id, value, delay);
    },
    [id, keep, delay],
  );
  return [stored ?? fallback, set];
}

/** Widgets that count along by themselves, also while a game hides the dock. */
const ALWAYS_ON: ReadonlySet<string> = new Set(["workday", "screentime", "gametime"]);

/** Whether a widget must go on while nobody can see the dock: one that counts, a timer that runs,
 * an alarm that is set, a brightness that follows the time of day. With none of these the page may rest. */
export function mustGoOn(kind: string, data: unknown, config?: Readonly<Record<string, unknown>>): boolean {
  if (ALWAYS_ON.has(kind)) return true;
  if (kind === "brightness") return config?.auto === true;
  const kept = data && typeof data === "object" ? (data as { endsAt?: unknown; alarms?: unknown; snooze?: unknown; ringing?: unknown }) : {};
  if (kind === "timer" || kind === "focus") return typeof kept.endsAt === "number";
  if (kind === "alarm") return Boolean(kept.ringing || kept.snooze) || (Array.isArray(kept.alarms) && kept.alarms.some((alarm: { on?: unknown } | null) => alarm?.on === true));
  return false;
}

/** The same for all of them, as it is now. */
export const useMustGoOn = (widgets: readonly DockWidget[]): boolean => useKept((s) => widgets.some((widget) => mustGoOn(widget.kind, s.data[widget.id], widget.config)));

// ---------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------

/** The time now, again every `ms` while `active` (nothing ticks at rest). */
export function useNow(ms: number, active = true): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    setNow(Date.now());
    if (!active) return;
    const timer = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(timer);
  }, [ms, active]);
  // While it runs, the time of this very drawing (not of the last tick, nor of before a pause).
  return active ? Date.now() : now;
}

/** "4:05", "1:02:09"; with `tenths` "4:05,3" (`hundredths`: "4:05,31"). */
export function formatSpan(ms: number, digits: 0 | 1 | 2 = 0): string {
  const safe = Math.max(0, ms);
  const total = Math.floor(safe / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const base = h > 0 ? `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}` : `${m}:${String(s).padStart(2, "0")}`;
  if (digits === 0) return base;
  const fraction = Math.floor((safe % 1000) / (digits === 1 ? 100 : 10));
  return `${base},${String(fraction).padStart(digits, "0")}`;
}

/** A soft two-note chime (a timer is done); `times` in a row. */
export function chime(times = 1): void {
  try {
    const Context = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Context) return;
    const audio = new Context();
    // A page that wasn't clicked yet may start its sound suspended.
    void audio.resume?.().catch(() => {});
    const at = audio.currentTime + 0.02;
    for (let round = 0; round < times; round++) {
      [880, 1318.5].forEach((frequency, step) => {
        const start = at + round * 0.9 + step * 0.18;
        const tone = audio.createOscillator();
        const gain = audio.createGain();
        tone.type = "sine";
        tone.frequency.value = frequency;
        gain.gain.setValueAtTime(0.0001, start);
        gain.gain.exponentialRampToValueAtTime(0.22, start + 0.02);
        gain.gain.exponentialRampToValueAtTime(0.0001, start + 0.85);
        tone.connect(gain).connect(audio.destination);
        tone.start(start);
        tone.stop(start + 0.9);
      });
    }
    setTimeout(() => void audio.close().catch(() => {}), times * 900 + 1200);
  } catch {
    // No sound where there is no audio: the tile still shows it.
  }
}

// ---------------------------------------------------------------------------
// NOVA's place (Live-Infos) and its weather
// ---------------------------------------------------------------------------

export interface WeatherPlace {
  name: string;
  latitude: number;
  longitude: number;
}

/** The place chosen in NOVA's Live-Infos (read from its database, again now and then). */
export function useWeatherPlace(enabled = true) {
  return useQuery({
    queryKey: ["dock", "weather-place"],
    queryFn: async () => {
      const raw = await callNative<string | null>("settings_get", { key: "nova.settings" });
      const state = raw ? (JSON.parse(raw) as { state?: { weatherPlace?: WeatherPlace | null; weatherFahrenheit?: boolean } }).state : undefined;
      return { place: state?.weatherPlace ?? null, fahrenheit: state?.weatherFahrenheit ?? false };
    },
    enabled,
    refetchInterval: 60_000,
    retry: false,
  });
}

/** The forecast for a place (every 20 minutes). */
export function useForecastFor(place: WeatherPlace | null, fahrenheit: boolean, enabled = true) {
  return useQuery({
    queryKey: ["dock", "weather", place?.latitude, place?.longitude, fahrenheit],
    queryFn: () => callNative<Forecast>("weather_forecast", { latitude: place!.latitude, longitude: place!.longitude, fahrenheit }),
    enabled: enabled && place !== null,
    staleTime: 15 * 60_000,
    refetchInterval: 20 * 60_000,
    retry: false,
  });
}

/** To the Live-Infos (where the place is chosen): from the dock only. */
export function openLive(preview: boolean): void {
  if (!preview) void callNative("dock_customize", { target: "live" }).catch(() => {});
}

// ---------------------------------------------------------------------------
// Where widgets are in the bar
// ---------------------------------------------------------------------------

/** A place in the bar a widget can be put: the zone, among the apps how many pinned ones come
 * before it, and the widget it goes in front of (null: last there). */
export interface DockSlot {
  zone: DockWidgetZone;
  index: number;
  before: string | null;
}

/** A new widget's id: its kind and something unique (the shape Rust keeps). */
export function newWidgetId(kind: string): string {
  return `${kind.slice(0, 14)}-${Date.now().toString(36)}${Math.floor(Math.random() * 1296)
    .toString(36)
    .padStart(2, "0")}`;
}

/** A new widget of `kind`, last in the bar (after the apps) unless a slot says where. */
export function makeWidget(kind: string, size: DockWidgetSize, config: Record<string, unknown> = {}): DockWidget {
  return { id: newWidgetId(kind), kind, size, zone: "tail", index: 0, config };
}

/** The widgets once `widget` (new or moved) is at `slot`. */
export function placeWidget(widgets: readonly DockWidget[], widget: DockWidget, slot: DockSlot): DockWidget[] {
  const rest = widgets.filter((w) => w.id !== widget.id);
  const placed: DockWidget = { ...widget, zone: slot.zone, index: slot.zone === "apps" ? Math.max(0, slot.index) : 0 };
  const at = slot.before ? rest.findIndex((w) => w.id === slot.before) : -1;
  return at < 0 ? [...rest, placed] : [...rest.slice(0, at), placed, ...rest.slice(at)];
}

/** A pinned app at `from` came off the dock: the widgets after it among the apps stay where they
 * were (next to the same apps), one fewer app before them now. */
export function afterUnpin(widgets: readonly DockWidget[], from: number): DockWidget[] {
  return widgets.map((w) => (w.zone === "apps" && w.index > from ? { ...w, index: w.index - 1 } : w));
}

/** The widgets among the apps that come after `count` pinned apps (the last place takes any beyond). */
export function widgetsAt(widgets: readonly DockWidget[], count: number, pinned: number): DockWidget[] {
  return widgets.filter((w) => w.zone === "apps" && Math.min(w.index, pinned) === count);
}

/** One place a drop could go, `at` px along the bar. */
export interface DropSpot {
  at: number;
  slot: DockSlot;
}

/** The place nearest to `at`. */
export function nearestSpot(spots: readonly DropSpot[], at: number): DropSpot | null {
  let best: DropSpot | null = null;
  for (const spot of spots) if (!best || Math.abs(spot.at - at) < Math.abs(best.at - at)) best = spot;
  return best;
}

/**
 * Every place in a drawn dock a widget could be dropped, measured along the bar (in the dock's
 * own pixels from its start): before, between and after the widgets before the apps, among the
 * pinned apps, and after the apps. The widget `moving` itself doesn't count.
 */
export function dropSpots(dock: HTMLElement, vertical: boolean, moving: string | null): DropSpot[] {
  const base = dock.getBoundingClientRect();
  const size = vertical ? dock.offsetHeight : dock.offsetWidth;
  const shown = vertical ? base.height : base.width;
  const scale = size > 0 && shown > 0 ? shown / size : 1;
  const span = (element: Element) => {
    const box = element.getBoundingClientRect();
    const start = ((vertical ? box.top : box.left) - (vertical ? base.top : base.left)) / scale;
    return { start, end: start + (vertical ? box.height : box.width) / scale };
  };
  const spots: DropSpot[] = [];
  const zone = (name: DockWidgetZone, items: Element[], anchor: Element | null) => {
    if (items.length === 0) {
      if (anchor) {
        const { start, end } = span(anchor);
        spots.push({ at: (start + end) / 2, slot: { zone: name, index: 0, before: null } });
      }
      return;
    }
    items.forEach((item, i) => {
      const { start } = span(item);
      const previous = i > 0 ? span(items[i - 1]!).end : start - 6;
      spots.push({ at: (previous + start) / 2, slot: { zone: name, index: 0, before: (item as HTMLElement).dataset.widget ?? null } });
    });
    spots.push({ at: span(items.at(-1)!).end + 6, slot: { zone: name, index: 0, before: null } });
  };
  const widgetsOf = (name: DockWidgetZone) => [...dock.querySelectorAll<HTMLElement>(`[data-widget][data-zone="${name}"]`)].filter((w) => w.dataset.widget !== moving);
  zone("lead", widgetsOf("lead"), dock.querySelector("[data-anchor='lead']"));
  // Among the apps: pinned apps and the widgets between them, in the order they are drawn.
  const row = [...dock.querySelectorAll<HTMLElement>("[data-dock-app][data-pinned], [data-widget][data-zone='apps']")].filter((item) => item.dataset.widget !== moving);
  let pinnedBefore = 0;
  row.forEach((item, i) => {
    const { start } = span(item);
    const previous = i > 0 ? span(row[i - 1]!).end : start - 6;
    spots.push({ at: (previous + start) / 2, slot: { zone: "apps", index: pinnedBefore, before: item.dataset.widget ?? null } });
    if (item.dataset.pinned !== undefined) pinnedBefore++;
  });
  if (row.length) spots.push({ at: span(row.at(-1)!).end + 6, slot: { zone: "apps", index: pinnedBefore, before: null } });
  else {
    const apps = dock.querySelector("[data-anchor='apps']");
    if (apps) spots.push({ at: span(apps).start + 4, slot: { zone: "apps", index: 0, before: null } });
  }
  zone("tail", widgetsOf("tail"), dock.querySelector("[data-anchor='tail']"));
  return spots;
}

/** Copies text. The clipboard wants a page that has the keyboard: if it refuses, the dock asks
 * for it a moment (and gives it back). */
export async function copyText(text: string, keyboard?: (on: boolean) => void): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    // Not now: with the keyboard, once more.
  }
  if (!keyboard) return false;
  keyboard(true);
  await new Promise((resolve) => setTimeout(resolve, 160));
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  } finally {
    keyboard(false);
  }
}

/** Today as YYYY-MM-DD (local). */
export function todayKey(at = new Date()): string {
  return `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, "0")}-${String(at.getDate()).padStart(2, "0")}`;
}

// ---------------------------------------------------------------------------
// Alerts: a widget has something to say (a badge on its tile, a message on the Island)
// ---------------------------------------------------------------------------

export interface WidgetAlert {
  /** On the tile: a number, a short word, or true for a dot. */
  badge: number | string | true;
  /** Shown until its card is opened (or the widget clears it). */
  at: number;
}

const useAlerts = create<{ alerts: Record<string, WidgetAlert> }>(() => ({ alerts: {} }));

/**
 * A widget says something: `badge` on its tile (until its card opens or it is cleared), and
 * with `message` also a notification (on the Island when it is on, else from Windows).
 * A picture (`preview`) says nothing.
 */
export function alertWidget(id: string, alert: { badge?: number | string | true | null; title?: string; message?: string; preview?: boolean }): void {
  if (alert.preview) return;
  const badge = alert.badge;
  if (badge !== undefined) {
    useAlerts.setState((s) => {
      const alerts = { ...s.alerts };
      if (badge === null) delete alerts[id];
      else alerts[id] = { badge, at: Date.now() };
      return { alerts };
    });
  }
  if (alert.message) void callNative("dock_alert", { title: alert.title ?? "NOVA", text: alert.message }).catch(() => {});
}

/** The badge goes (its card was opened, or what it said is over). */
export function clearWidgetAlert(id: string): void {
  if (!(id in useAlerts.getState().alerts)) return;
  useAlerts.setState((s) => {
    const alerts = { ...s.alerts };
    delete alerts[id];
    return { alerts };
  });
}

export function useWidgetAlert(id: string): WidgetAlert | null {
  return useAlerts((s) => s.alerts[id] ?? null);
}
