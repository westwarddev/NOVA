import { listen } from "@tauri-apps/api/event";
import { type CSSProperties, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useWallpaperBackdrop } from "@/design/wallpaper";
import { useAssistantAppearance } from "@/features/nova-assistant/appearance";
import { ASSISTANT_EVENTS } from "@/features/nova-assistant/types";
import { callNative } from "@/lib/native";
import type { PinnedApp } from "./api";
import { useQuery } from "@tanstack/react-query";
import { useMedia } from "@/features/island/hooks";
import type { Forecast } from "@/features/live/api";
import type { DockSystemPart } from "./DockStatus";
import { useDockTray } from "./DockTray";
import { NATIVE_DOCK_FIND, useDockFindPrefetch, type DockFindings } from "./DockFind";
import type { AppWindow, DockPreviewNative, PreviewSlot } from "./DockPreview";
import { type DockModuleAction, type DockWall, DockView } from "./DockView";
import type { DockApp, DockModules, DockPrefs, DockSystem, DockWidget } from "./types";
import { useMustGoOn } from "./widgets/runtime";

/** Where the dock is; mirrors `DockMode` in dock.rs. */
export type DockMode = "off" | "preview" | "replace";

interface DockBoot {
  prefs: DockPrefs;
  apps: PinnedApp[];
  mode: DockMode;
  system: DockSystem;
  tucked: boolean;
  /** Started for its edit mode (the studio's "Am Dock bearbeiten"). */
  editing?: boolean;
}

type NovaState = "idle" | "listening" | "thinking" | "speaking";

/** What the engine reports (`assistant://activity`), as the Start button shows it. */
function novaStateOf(state: string): NovaState {
  if (state === "listening") return "listening";
  if (state === "speaking") return "speaking";
  if (state === "thinking" || state === "searching" || state === "executing") return "thinking";
  return "idle";
}

interface Bounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** A bar's rectangle as Rust takes it, where it sits when it is there (not slid away or on its
 * way), rounded so a re-render that moves nothing says nothing. */
function boundsOf(element: Element): Bounds {
  const r = element.getBoundingClientRect();
  const slide = element.closest(".dock-slide");
  const moved = slide && typeof DOMMatrixReadOnly !== "undefined" ? getComputedStyle(slide).transform : "none";
  const shift = moved && moved !== "none" ? new DOMMatrixReadOnly(moved) : null;
  // The slide's shift is in its own pixels; on the screen it is as much smaller as the bar is
  // zoomed to fit (many apps): measured, as keepInside does.
  const own = element instanceof HTMLElement ? element.offsetWidth : 0;
  const zoom = own > 0 && r.width > 0 ? r.width / own : 1;
  return { x: Math.round(r.left - (shift?.m41 ?? 0) * zoom), y: Math.round(r.top - (shift?.m42 ?? 0) * zoom), width: Math.round(r.width), height: Math.round(r.height) };
}

/** The pinned apps in the order of `ids` (any not mentioned after them), then the open ones. */
export function inOrder(apps: readonly PinnedApp[], ids: readonly string[]): PinnedApp[] {
  const pinned = apps.filter((app) => app.pinned);
  const ordered = ids.flatMap((id) => pinned.filter((app) => app.id === id));
  return [...ordered, ...pinned.filter((app) => !ids.includes(app.id)), ...apps.filter((app) => !app.pinned)];
}

/** Room kept free beside the bar when many apps make it wide (px). */
const SIDE_ROOM = 24;
const NO_WIDGETS: readonly DockWidget[] = [];
/** The smallest the bar gets to fit the screen. */
const SMALLEST_FIT = 0.6;

const failed = (error: unknown) => console.error("NOVA Dock:", error);

/**
 * NOVA's dock on the desktop (dock.html): the same DockView as on the Design Studio's
 * stage, with the user's apps, real glass from the wallpaper, NOVA in the Start button and
 * the system corner. Rust decides where the window is, when clicks reach it and when the
 * dock makes way for a window.
 */
export function DockWindow() {
  useAssistantAppearance();
  const [prefs, setPrefs] = useState<DockPrefs | null>(null);
  const [apps, setApps] = useState<PinnedApp[]>([]);
  const [mode, setMode] = useState<DockMode>("off");
  const [system, setSystem] = useState<DockSystem | null>(null);
  const [tucked, setTucked] = useState(false);
  const [busy, setBusy] = useState(false);
  const [fit, setFit] = useState(1);
  const [left, setLeft] = useState(0);
  const [nova, setNova] = useState<{ state: NovaState; level: number }>({ state: "idle", level: 0 });
  const [wallAt, setWallAt] = useState<{ x: number; y: number } | null>(null);
  const holder = useRef<HTMLDivElement>(null);
  // The icons move when apps come, go or change places: their places are told again then.
  const appOrder = apps.map((app) => app.id).join("|");
  const reported = useRef("");
  // The glass shows the wallpaper behind the bar while the dock is in the taskbar's place, however
  // it makes way: the bar looks the same in every hide mode (shown over a window for a moment it
  // still shows the wallpaper, so its colour never changes). Shown above the taskbar for a moment
  // (the preview), the taskbar lies behind it: no glass then.
  const glassy = prefs !== null && prefs.look.material !== "black" && mode === "replace";
  const wallpaper = useWallpaperBackdrop(glassy);
  const look = prefs?.look;
  // Behind a game this page rests, unless something on it must go on (Rust is told with the bounds).
  const rings = useMustGoOn(prefs?.widgets ?? NO_WIDGETS);
  const vertical = look ? look.position === "left" || look.position === "right" : false;
  const [editing, setEditing] = useState(false);
  const widgetsChangedAt = useRef(0);
  const keyboardCalls = useRef<Promise<unknown>>(Promise.resolve());
  const pictureCalls = useRef<Promise<unknown>>(Promise.resolve());
  /** Who wants to know that pictures over an icon went by themselves (the open card). */
  const picturesLost = useRef<(() => void) | null>(null);

  // The modules: what plays, the weather of NOVA's place, the newest downloads, the recycle bin.
  const media = useMedia(Boolean(look?.music));
  // NOVA's settings live in its database (the main window's store): read from there, again now
  // and then, as the place may be chosen while the dock is up.
  const weatherSettings = useQuery({
    queryKey: ["dock", "weather-place"],
    queryFn: async () => {
      const raw = await callNative<string | null>("settings_get", { key: "nova.settings" });
      const state = raw ? (JSON.parse(raw) as { state?: { weatherPlace?: { name: string; latitude: number; longitude: number } | null; weatherFahrenheit?: boolean } }).state : undefined;
      return { place: state?.weatherPlace ?? null, fahrenheit: state?.weatherFahrenheit ?? false };
    },
    enabled: Boolean(look?.weather),
    refetchInterval: 60_000,
  });
  const place = weatherSettings.data?.place ?? null;
  const fahrenheit = weatherSettings.data?.fahrenheit ?? false;
  const forecast = useQuery({
    queryKey: ["dock", "weather", place?.latitude, place?.longitude, fahrenheit],
    queryFn: () => callNative<Forecast>("weather_forecast", { latitude: place!.latitude, longitude: place!.longitude, fahrenheit }),
    enabled: Boolean(look?.weather && place),
    staleTime: 15 * 60_000,
    refetchInterval: 20 * 60_000,
  });
  const shelf = useQuery({
    queryKey: ["dock", "shelf", look?.downloads, look?.trash],
    queryFn: () => callNative<{ downloads: { id: string; name: string; icon: string | null }[]; trash: number | null }>("dock_shelf"),
    enabled: Boolean(look?.downloads || look?.trash),
    refetchInterval: 4000,
  });
  const modules: DockModules = {
    music: media.state ? { title: media.state.title, artist: media.state.artist, artwork: media.artwork, playing: media.state.status === "playing", canNext: media.state.canNext } : null,
    weather: forecast.data && place
      ? { temperature: forecast.data.current.temperature, unit: forecast.data.temperatureUnit, code: forecast.data.current.weatherCode, isDay: forecast.data.current.isDay, place: place.name }
      : weatherSettings.data && !place
        ? { temperature: null, unit: "", code: 3, isDay: true, place: null }
        : null,
    downloads: shelf.data ? { items: shelf.data.downloads } : null,
    trash: shelf.data && shelf.data.trash !== null ? { items: shelf.data.trash } : null,
  };

  useEffect(() => {
    let alive = true;
    const stops = [
      // Rust's answer to a widget change made here a moment ago can be older than a newer one:
      // the widgets as they are here count until things rest.
      listen<DockPrefs>("dock://prefs", ({ payload }) => setPrefs((now) => (now && Date.now() - widgetsChangedAt.current < 1500 ? { ...payload, widgets: now.widgets } : payload))),
      listen<PinnedApp[]>("dock://apps", ({ payload }) => setApps(payload)),
      listen<boolean>("dock://hover", ({ payload }) => !payload && setLeft((n) => n + 1)),
      listen<DockMode>("dock://mode", ({ payload }) => setMode(payload)),
      listen<DockSystem>("dock://system", ({ payload }) => setSystem(payload)),
      listen<boolean>("dock://tucked", ({ payload }) => setTucked(payload)),
      // A window closed while its picture was shown, or the dock was hidden.
      listen("dock://previews", () => picturesLost.current?.()),
      // "Am Dock bearbeiten" in the studio.
      listen<boolean>("dock://edit", ({ payload }) => setEditing(payload)),
      listen<{ state: string; level: number }>(ASSISTANT_EVENTS.activity, ({ payload }) => setNova({ state: novaStateOf(payload.state), level: Math.min(1, Math.max(0, payload.level || 0)) })),
    ];
    callNative<DockBoot>("dock_ready").then((boot) => {
      if (!alive) return;
      setPrefs(boot.prefs);
      setApps(boot.apps);
      setMode(boot.mode);
      setSystem(boot.system);
      setTucked(boot.tucked);
      if (boot.editing) setEditing(true);
    }, failed);
    // The dock is not a web page: no browser menu on a right-click.
    const noMenu = (event: MouseEvent) => event.preventDefault();
    window.addEventListener("contextmenu", noMenu);
    return () => {
      alive = false;
      window.removeEventListener("contextmenu", noMenu);
      for (const stop of stops) void stop.then((unlisten) => unlisten());
    };
  }, []);

  // Rust needs to know where the bar is: clicks reach the window only there (and everywhere in
  // it while a menu, a popover or a drag is under way). The wallpaper behind the bar is cut to
  // the same place, so the glass shows what the desktop shows.
  const report = useCallback(() => {
    const bar = holder.current?.querySelector(".nova-dock");
    if (!bar) return;
    const own = boundsOf(bar);
    // Only a change draws anew: this runs at the end of every animation in the bar.
    const wall = { x: window.screenX + own.x, y: window.screenY + own.y };
    setWallAt((now) => (now && now.x === wall.x && now.y === wall.y ? now : wall));
    const bounds = busy ? { x: 0, y: 0, width: window.innerWidth, height: window.innerHeight } : own;
    // Each app's icon too: windows glide out of their icon and back into it.
    const icons = [...bar.querySelectorAll<HTMLElement>("[data-dock-app]")].map((cell) => ({ id: cell.dataset.id ?? "", ...boundsOf(cell) }));
    // How far above the bar a magnified icon reaches: the pointer stays the dock's up there.
    const look = prefs?.look;
    const reach = look ? Math.ceil(look.iconSize * (look.magnify / 100) * 1.45 * fit) + 10 : 30;
    const key = JSON.stringify([bounds, icons, reach, rings]);
    if (key === reported.current) return;
    reported.current = key;
    void callNative<void>("dock_bounds", { ...bounds, icons, reach, rings }).catch(() => {});
  }, [busy, look, fit, rings]);
  useLayoutEffect(() => {
    if (!prefs) return;
    report();
    const bar = holder.current?.querySelector(".nova-dock");
    if (!bar || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(report);
    observer.observe(bar);
    return () => observer.disconnect();
  }, [prefs, appOrder, fit, report]);

  // The notification area's icons, while the dock stands in for the taskbar (slid away: not read,
  // but kept, so the bar keeps its length on the way).
  const tray = useDockTray(mode === "replace" && !tucked, mode === "replace");

  // Many apps on a small screen: the whole bar gets smaller rather than running off it. The tray's
  // icons come a moment after the bar: they make it longer too.
  useLayoutEffect(() => {
    const bar = holder.current?.querySelector<HTMLElement>(".nova-dock");
    if (!bar) return;
    const room = (vertical ? window.innerHeight : window.innerWidth) - SIDE_ROOM * 2;
    const length = vertical ? bar.offsetHeight : bar.offsetWidth;
    setFit(length > room ? Math.max(SMALLEST_FIT, room / length) : 1);
  }, [prefs, apps.length, system, vertical, shelf.data, media.state, forecast.data, weatherSettings.data, tray.length, mode]);
  // The search opens on its start view at once: pins, recent things and all apps are loaded ahead.
  useDockFindPrefetch(NATIVE_DOCK_FIND, mode !== "off");
  const call = useCallback((command: string, args?: Record<string, unknown>) => void callNative<void>(command, args).catch(failed), []);
  const onReorder = useCallback(
    (ids: string[]) => {
      // At once on the dock; Rust saves the order and sends the list back.
      setApps((now) => inOrder(now, ids));
      call("dock_reorder", { ids });
    },
    [call],
  );
  const onPin = useCallback(
    (app: DockApp, pinned: boolean) => {
      // Taken off and not open: gone at once (an open one moves after the pinned ones with Rust's list).
      if (!pinned && !app.running) setApps((now) => now.filter((other) => other.id !== app.id));
      call("dock_pin", { id: app.id, pinned });
    },
    [call],
  );
  const volumeCall = useRef<{ running: boolean; next: { level?: number; muted?: boolean } | null }>({ running: false, next: null });
  const onVolume = useCallback((change: { level?: number; muted?: boolean }) => {
    const calls = volumeCall.current;
    // A call is on its way: this one goes after it (only the latest of those waiting).
    if (calls.running) {
      calls.next = { ...calls.next, ...change };
      return;
    }
    calls.running = true;
    const send = (next: { level?: number; muted?: boolean }) => {
      callNative<{ level: number; muted: boolean }>("media_volume_set", { level: next.level ?? null, muted: next.muted ?? null })
        .then((volume) => {
          if (!calls.next) setSystem((now) => (now ? { ...now, volume } : now));
        }, failed)
        .finally(() => {
          const waiting = calls.next;
          calls.next = null;
          if (waiting) send(waiting);
          else calls.running = false;
        });
    };
    send(change);
  }, []);
  const onSystemOpen = useCallback((part: DockSystemPart) => call("dock_system_open", { part }), [call]);
  const onWidgets = useCallback(
    (widgets: DockWidget[]) => {
      // At once on the dock; Rust keeps them and tells every window.
      widgetsChangedAt.current = Date.now();
      setPrefs((now) => (now ? { ...now, widgets } : now));
      call("dock_widgets_set", { widgets });
    },
    [call],
  );
  // One after the other, in the order asked: "off" never overtakes the "on" before it.
  const onKeyboard = useCallback((on: boolean, back?: boolean) => {
    keyboardCalls.current = keyboardCalls.current.then(() => callNative<void>("dock_keyboard", { on, back: back ?? true }).catch(failed));
  }, []);
  // The dock's own search.
  const onFind = useCallback((query: string) => callNative<DockFindings>("dock_find", { query }), []);
  const onFindOpen = useCallback((kind: string, id: string) => call("dock_find_open", { kind, id }), [call]);
  // An open app's windows over its icon. What puts the pictures there and what takes them away
  // go one after the other: none is put there after the card has closed.
  const previews = useMemo<DockPreviewNative>(() => {
    const next = <T,>(ask: () => Promise<T>): Promise<T> => {
      const asked = pictureCalls.current.then(ask);
      pictureCalls.current = asked.catch(() => {});
      return asked;
    };
    return {
      windowsOf: (appId) => callNative<AppWindow[]>("dock_windows_of", { appId }),
      show: (slots, scale) => next(() => callNative<PreviewSlot[]>("dock_preview_show", { slots, scale })),
      hide: () => void next(() => callNative<void>("dock_preview_hide")).catch(failed),
      focus: (id) => void pictureCalls.current.then(() => call("dock_window_focus", { id })),
      close: (id) => call("dock_window_close", { id }),
      onLost: (lost) => {
        picturesLost.current = lost;
        return () => {
          if (picturesLost.current === lost) picturesLost.current = null;
        };
      },
    };
  }, [call]);
  // Shown only for a while (preview) and being edited: it stays while the editing goes on.
  useEffect(() => {
    if (!editing || mode !== "preview") return;
    const keep = () => void callNative("dock_preview", { seconds: 30 }).catch(() => {});
    keep();
    const timer = setInterval(keep, 20_000);
    return () => clearInterval(timer);
  }, [editing, mode]);
  // Shown only for its edit mode (the dock was off): done editing, it goes again soon.
  const onEditing = useCallback(
    (on: boolean) => {
      setEditing(on);
      if (!on && mode === "preview") call("dock_preview", { seconds: 4 });
    },
    [call, mode],
  );
  const onModule = useCallback(
    (action: DockModuleAction) => {
      if (action.module === "music") call("media_control", { action: action.action });
      else if (action.module === "weather") call("dock_customize", { target: "live" });
      else if (action.module === "download") call("dock_shelf_open", { what: "download", id: action.id });
      else if (action.module === "downloads") call("dock_shelf_open", { what: "downloads" });
      else if (action.module === "trash") call("dock_shelf_open", { what: action.action === "empty" ? "emptyTrash" : "trash" });
    },
    [call],
  );

  if (!prefs) return null;
  const wall: DockWall | null = glassy && wallpaper && wallAt ? { url: wallpaper, x: wallAt.x / fit, y: wallAt.y / fit, width: window.screen.width / fit, height: window.screen.height / fit } : null;

  return (
    // Once the bar has risen into place (or slid back), its place is told again: measured on the way, it was off.
    <div
      ref={holder}
      className="dock-stage"
      data-form={prefs.look.form}
      data-position={prefs.look.position}
      data-align={prefs.look.align}
      data-tucked={tucked || undefined}
      style={{ "--edge-gap": `${prefs.look.form === "floating" ? prefs.look.gap : 0}px` } as CSSProperties}
      onAnimationEnd={report}
      onTransitionEnd={(event) => event.target === event.currentTarget.firstElementChild && report()}
    >
      <div className="dock-slide" style={fit < 1 ? ({ zoom: fit } as CSSProperties) : undefined}>
        <DockView
          look={prefs.look}
          apps={apps}
          wall={wall}
          solid={!wall}
          nova={nova}
          pointerGone={left}
          system={system}
          className="nova-dock-arrive"
          onLaunch={(app) => call("dock_launch", { id: app.id })}
          onStart={() => call("dock_start")}
          onSearch={() => call("dock_search")}
          onReorder={onReorder}
          onPin={onPin}
          onNewWindow={(app) => call("dock_new_window", { id: app.id })}
          onCloseApp={(app) => call("dock_close_app", { id: app.id })}
          onVolume={onVolume}
          onSystemOpen={onSystemOpen}
          tray={mode === "replace" ? tray : undefined}
          onTrayClick={(id, button) => call("dock_tray_click", { id, button })}
          onShowDesktop={mode === "replace" ? () => call("dock_show_desktop") : undefined}
          modules={modules}
          onModule={onModule}
          onCustomize={() => call("dock_customize", { target: "dock" })}
          onBusy={setBusy}
          widgets={prefs.widgets ?? []}
          onWidgets={onWidgets}
          editing={editing}
          onEditing={onEditing}
          onKeyboard={onKeyboard}
          onFind={onFind}
          onFindOpen={onFindOpen}
          findMore={NATIVE_DOCK_FIND}
          previews={previews}
        />
      </div>
    </div>
  );
}
