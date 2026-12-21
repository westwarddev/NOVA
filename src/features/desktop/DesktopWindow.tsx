import { useQuery } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { DockDataContext } from "@/features/dock/widgets/context";
import type { DockApp, DockSystem } from "@/features/dock/types";
import { useAssistantAppearance } from "@/features/nova-assistant/appearance";
import { ASSISTANT_EVENTS } from "@/features/nova-assistant/types";
import { callNative, isDesktop } from "@/lib/native";
import { configWidget, current, type Heights } from "./arrange";
import { displayOfLabel } from "./calm";
import { DesktopCanvas } from "./DesktopCanvas";
import { type DesktopDress, type DesktopUse, WidgetEngine } from "./DesktopWidgetView";
import { enginesOf, goesOn, pcNeeds } from "./engines";
import type { Rect } from "./layout";
import { arrange, layoutOf, useDesktopLayer, useDesktopStatus } from "./store";
import type { DesktopLayout } from "./types";
import { WallDataContext } from "./wall/parts";
import { useWall } from "./wallpaper";

/** Everything for arranging is loaded only when someone arranges. */
const DesktopEditing = lazy(() => import("./DesktopEditing"));

/** The widgets wait this long for their glass before they show without it (ms). */
const GLASS_WAIT = 1500;
const failed = (error: unknown) => console.error("NOVA Desktop:", error);

/** NOVA's corners (percent), from its settings; asked again when its looks change. */
function useCorners(): number {
  const settings = useQuery({
    queryKey: ["desktop", "corners"],
    queryFn: async () => {
      const raw = await callNative<string | null>("settings_get", { key: "nova.settings" });
      const scale = raw ? (JSON.parse(raw) as { state?: { cornerScale?: number } }).state?.cornerScale : undefined;
      return typeof scale === "number" && Number.isFinite(scale) ? Math.min(150, Math.max(0, scale)) : 100;
    },
    refetchInterval: 60_000,
  });
  const { refetch } = settings;
  useEffect(() => {
    if (!isDesktop()) return;
    let later: ReturnType<typeof setTimeout>;
    const stop = listen(ASSISTANT_EVENTS.appearance, () => {
      clearTimeout(later);
      // The main window saves its settings a moment after it tells of them.
      later = setTimeout(() => void refetch(), 900);
    });
    return () => {
      clearTimeout(later);
      void stop.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [refetch]);
  return settings.data ?? 100;
}

/**
 * One display's widgets on the desktop (desktop.html), behind every window. Rust says when
 * anyone can see them: asleep the page is empty, but for what must ring or count all the same.
 */
export function DesktopWindow({ label }: { label: string }) {
  const { displayName } = useAssistantAppearance();
  const key = displayOfLabel(label);
  const { status, ready } = useDesktopStatus();
  const [awake, setAwake] = useState(true);
  const [wallTurn, setWallTurn] = useState(0);
  const [waited, setWaited] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [rects, setRects] = useState<Rect[]>([]);
  const heights = useRef<Heights>({});
  const corners = useCorners();

  useEffect(() => {
    if (!isDesktop()) return;
    const stops = [listen<boolean>("desktop://awake", ({ payload }) => setAwake(payload)), listen("desktop://wall", () => setWallTurn((turn) => turn + 1))];
    return () => stops.forEach((stop) => void stop.then((unlisten) => unlisten()).catch(() => {}));
  }, []);
  useEffect(() => {
    const timer = setTimeout(() => setWaited(true), GLASS_WAIT);
    return () => clearTimeout(timer);
  }, []);

  const display = status.displays.find((d) => d.key === key) ?? null;
  const layout = layoutOf(status, key);
  const editing = status.editing === key;
  const wall = useWall(display ? key : null, `${wallTurn}:${display?.width}x${display?.height}`);
  const dress: DesktopDress = useMemo(() => ({ material: status.material, corners }), [status.material, corners]);

  const room = useMemo(() => ({ w: display?.free.w ?? 0, h: display?.free.h ?? 0 }), [display?.free.w, display?.free.h]);
  const whole: Rect = useMemo(() => ({ x: -(display?.free.x ?? 0), y: -(display?.free.y ?? 0), w: display?.width ?? 1, h: display?.height ?? 1 }), [display?.free.x, display?.free.y, display?.width, display?.height]);

  const kinds = layout.widgets.map((widget) => widget.kind);
  const engines = enginesOf(layout.widgets, status, key, awake);
  const rings = goesOn(layout.widgets, status, key);
  const needs = pcNeeds(awake ? kinds : engines.map((widget) => widget.kind));
  const pc = useQuery({
    queryKey: ["desktop", "pc", needs?.apps ?? false],
    queryFn: () => callNative<{ system: DockSystem; apps: DockApp[] }>("desktop_layer_pc", { apps: needs?.apps ?? false }),
    enabled: isDesktop() && ready && needs !== null,
    refetchInterval: needs?.every ?? false,
  });
  const data = useMemo(() => ({ system: pc.data?.system ?? null, apps: pc.data?.apps ?? [] }), [pc.data]);
  const known = useMemo(() => ({ name: displayName }), [displayName]);

  const change = useCallback((next: DesktopLayout, tag?: string) => void arrange(key, next, tag), [key]);
  const keepHeights = useCallback((next: Heights) => void (heights.current = next), []);
  const use: DesktopUse = useMemo(
    () => ({
      dataId: (widget) => status.data[widget.kind] ?? widget.id,
      onConfig: (id, patch) => {
        const now = useDesktopLayer.getState().status;
        const next = configWidget(current(layoutOf(now, key), room, heights.current), id, patch, heights.current);
        if (next) void arrange(key, next, `config:${id}`);
      },
      keyboard: (on) => void callNative("desktop_layer_keyboard", { on }).catch(failed),
    }),
    [status.data, key, room],
  );

  // Where clicks are taken, and that there is something to see now.
  const drawn = ready && display !== null && (wall !== null || waited);
  const places = JSON.stringify(rects.map((r) => ({ x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.w), h: Math.round(r.h) })));
  const told = useRef<boolean | null>(null);
  useEffect(() => {
    // Asleep there is only one thing to tell: that something in here must ring, or no longer.
    if (!drawn || !isDesktop() || (!awake && told.current === rings)) return;
    told.current = rings;
    void callNative("desktop_layer_bounds", { widgets: JSON.parse(places) as Rect[], rings }).catch(failed);
  }, [drawn, awake, places, rings]);

  useEffect(() => {
    if (!editing) setPicked(null);
  }, [editing]);

  return (
    <DockDataContext.Provider value={data}>
      <WallDataContext.Provider value={known}>
        <div className="nd-stage" data-editing={editing || undefined}>
          {drawn && awake && (
            <DesktopCanvas
              layout={layout}
              room={room}
              display={whole}
              wall={wall}
              dress={dress}
              use={use}
              editing={editing}
              picked={picked}
              onPick={setPicked}
              onChange={change}
              onHeights={keepHeights}
              onRects={setRects}
              onBusy={setBusy}
            />
          )}
          {editing && drawn && awake && (
            <Suspense fallback={null}>
              <DesktopEditing display={key} layout={layout} room={room} heights={heights} rects={rects} wall={wall} dress={dress} picked={picked} onPick={setPicked} busy={busy} />
            </Suspense>
          )}
          {ready && engines.map((widget) => <WidgetEngine key={widget.kind} widget={widget} use={use} />)}
        </div>
      </WallDataContext.Provider>
    </DockDataContext.Provider>
  );
}
