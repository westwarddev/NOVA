import { type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { accentOf, type NovaDesign } from "@/design/design";
import { DockView } from "@/features/dock/DockView";
import { SAMPLE_DOCK_APPS, SAMPLE_DOCK_MODULES, SAMPLE_DOCK_SYSTEM } from "@/features/dock/sampleApps";
import type { DockApp, DockWidget } from "@/features/dock/types";
import type { IslandActions } from "@/features/island/data";
import { IslandView } from "@/features/island/IslandView";
import { SCENE_MODULE, sceneById } from "@/features/island/scenes";
import type { IslandPrefs, SceneId } from "@/features/island/types";
import { cn } from "@/lib/cn";
import { CrossFade } from "./CrossFade";
import { MiniWindow } from "./MiniWindow";
import "./studio.css";
import "@/features/island/island.css";

export type Surface = "island" | "window" | "dock";

export const SURFACE_LABEL: Record<Surface, string> = { island: "Island", window: "Fenster", dock: "Dock" };

/** What the stage's desktop shows behind everything. */
export type StageBackdrop = "desktop" | "light" | "dark";

/** What can be changed by dragging on the stage. */
export type StageAdjust = "dockSize" | "islandScale" | "corners";

/** The stage is a desktop of this size, scaled to fit. */
const DESKTOP = { width: 1280, height: 720 } as const;
/** A desktop for when the real wallpaper isn't there (the browser preview). */
const FALLBACK_WALLPAPER = "radial-gradient(120% 80% at 15% 10%, #2c4a6e 0%, transparent 55%), radial-gradient(90% 70% at 85% 90%, #4b2f7a 0%, transparent 60%), linear-gradient(160deg, #101726, #07090f)";
const BACKDROPS: Record<Exclude<StageBackdrop, "desktop">, string> = {
  light: "radial-gradient(90% 70% at 20% 10%, #ffffff 0%, transparent 60%), radial-gradient(80% 70% at 85% 85%, #c9d8ff 0%, transparent 60%), linear-gradient(160deg, #eef1f7, #cfd6e4)",
  dark: "radial-gradient(80% 60% at 30% 20%, #1a1d24 0%, transparent 60%), linear-gradient(160deg, #0b0c0f, #050506)",
};

const NO_ACTIONS: IslandActions = {
  mediaControl: () => {},
  lyrics: async () => [],
  callAction: () => {},
  talk: () => {},
  send: () => {},
  command: () => {},
  menu: () => {},
};

interface DesignStageProps {
  design: NovaDesign;
  /** The island's other preferences (modules, slots …), so it looks like the user's. */
  islandBase: IslandPrefs;
  /** The desktop's wallpaper as an image URL, or null. */
  wallpaper: string | null;
  /** The dock's apps: the user's pinned ones, or examples. */
  apps?: readonly DockApp[];
  backdrop?: StageBackdrop;
  /** What the island shows. */
  scene?: SceneId;
  selected?: Surface | null;
  onSelect?: (surface: Surface) => void;
  /** Dragging a handle on the picked surface: the new value, and whether the drag ended. */
  onAdjust?: (what: StageAdjust, value: number, done: boolean) => void;
  /** The dock shows its magnification as if the pointer rested on it. */
  dockDemo?: boolean;
  /** The widgets in the dock's bar. */
  widgets?: readonly DockWidget[];
  /** A preset's small picture: still, nothing to click. */
  thumbnail?: boolean;
  /** "Vorher", "Vorschau: Aurora": a quiet label says what is shown. */
  badge?: ReactNode;
  /** The desktop's own widgets, behind NOVA's window. */
  behind?: ReactNode;
  /** NOVA's window steps aside, so the desktop lies free. */
  bare?: boolean;
  /** Laid over the stage, top right (e.g. the backdrop switch). */
  corner?: ReactNode;
  greeting?: string;
  className?: string;
}

/**
 * The user's desktop in miniature, worn in a design: the island at the top, NOVA's window
 * in the middle, the dock at the bottom. On the studio's stage each of them can be picked
 * to edit it; the picked one has a handle to drag; hovering shows which one is under the pointer.
 */
export function DesignStage({
  design,
  islandBase,
  wallpaper,
  apps = SAMPLE_DOCK_APPS,
  backdrop = "desktop",
  scene = "music",
  selected = null,
  onSelect,
  onAdjust,
  dockDemo = false,
  widgets,
  thumbnail = false,
  badge,
  behind,
  bare = false,
  corner,
  greeting = "Guten Abend",
  className,
}: DesignStageProps) {
  const frame = useRef<HTMLDivElement>(null);
  const [scale, setScale] = useState(0.5);
  useEffect(() => {
    const element = frame.current;
    if (!element) return;
    const fit = () => setScale(element.clientWidth / DESKTOP.width || 0.5);
    fit();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(fit);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const [startedAt] = useState(() => Date.now());
  const shown = sceneById(scene);
  const data = useMemo(() => shown.data(startedAt), [shown, startedAt]);
  const islandPrefs: IslandPrefs = useMemo(() => {
    const prefs = { ...islandBase, ...design.island, enabled: true };
    // The scene's module shows even while it is switched off, so every scene can be seen.
    const needed = SCENE_MODULE[shown.id];
    return needed && !prefs.modules[needed] ? { ...prefs, modules: { ...prefs.modules, [needed]: true } } : prefs;
  }, [islandBase, design.island, shown.id]);
  const accent = accentOf(design);
  const background = backdrop === "desktop" ? (wallpaper ? `url("${wallpaper}")` : FALLBACK_WALLPAPER) : BACKDROPS[backdrop];

  return (
    <div
      ref={frame}
      // A thumbnail takes its card's corners (the card clips it); the stage has the window's own.
      className={cn("relative isolate w-full overflow-hidden bg-[#07090f]", thumbnail ? "rounded-none" : "rounded-widget border border-white/10", className)}
      inert={thumbnail || undefined}
      style={{ aspectRatio: `${DESKTOP.width} / ${DESKTOP.height}`, "--color-accent": accent, "--nova-accent": accent, "--nova-accent-text": accent } as CSSProperties}
    >
      <div className="absolute top-0 left-0 origin-top-left" style={{ width: DESKTOP.width, height: DESKTOP.height, transform: `scale(${scale})` }}>
        <CrossFade background={background} />
        {behind}

        <SurfaceSpot surface="window" selected={selected} onSelect={onSelect} thumbnail={thumbnail} className={cn("absolute top-[118px] left-1/2 h-[430px] w-[760px] -translate-x-1/2 transition-[opacity,scale,visibility] duration-300 ease-nova", bare && "invisible scale-95 opacity-0")} radius={18}>
          <MiniWindow look={design.window} greeting={greeting} />
          {selected === "window" && onAdjust && (
            <Handle
              label="Ecken: ziehen"
              className="-right-3 -bottom-3 cursor-nwse-resize"
              scale={scale}
              start={design.window.cornerScale}
              toValue={(start, dx, dy) => start + (dx + dy) / 5}
              range={[60, 150]}
              format={(value) => `Ecken ${value} %`}
              onChange={(value, done) => onAdjust("corners", value, done)}
            >
              <svg width="22" height="22" viewBox="0 0 22 22" aria-hidden>
                <path d="M19 5v7a7 7 0 0 1-7 7H5" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" />
              </svg>
            </Handle>
          )}
        </SurfaceSpot>

        <SurfaceSpot
          surface="island"
          selected={selected}
          onSelect={onSelect}
          thumbnail={thumbnail}
          // On the edge the pill hangs from the top of the desktop; the island's own room above it is off the screen.
          className={cn("absolute left-1/2 -translate-x-1/2", design.island.edge ? "-top-[10px]" : "top-0")}
          radius={30}
        >
          <div className="pointer-events-none" aria-hidden inert>
            <IslandView prefs={islandPrefs} data={data} actions={NO_ACTIONS} expanded={shown.expanded} lyrics={shown.lyrics} hovered={false} onExpanded={() => {}} onLyrics={() => {}} />
          </div>
          {selected === "island" && onAdjust && (
            <Handle
              label="Größe: ziehen"
              className="-bottom-5 left-1/2 -translate-x-1/2 cursor-ns-resize"
              scale={scale}
              start={design.island.look.scale}
              toValue={(start, _dx, dy) => start + dy / 4}
              range={[80, 130]}
              step={5}
              format={(value) => `Größe ${value} %`}
              onChange={(value, done) => onAdjust("islandScale", value, done)}
            >
              <span className="block h-1.5 w-9 rounded-full bg-current" />
            </Handle>
          )}
        </SurfaceSpot>

        <SurfaceSpot surface="dock" selected={selected} onSelect={onSelect} thumbnail={thumbnail} className={dockSpot(design.dock).className} style={dockSpot(design.dock).style} radius={design.dock.radius + 8} labelSide={design.dock.position === "left" ? "right" : design.dock.position === "right" ? "left" : "top"}>
          <FittedDock look={design.dock}>
            <DockView look={design.dock} apps={apps} system={SAMPLE_DOCK_SYSTEM} modules={SAMPLE_DOCK_MODULES} widgets={widgets} preview demo={dockDemo} onLaunch={() => onSelect?.("dock")} />
          </FittedDock>
          {selected === "dock" && onAdjust && (
            <Handle
              label="Symbolgröße: ziehen"
              className={design.dock.position === "left" ? "top-1/2 -right-6 -translate-y-1/2 cursor-ew-resize" : design.dock.position === "right" ? "top-1/2 -left-6 -translate-y-1/2 cursor-ew-resize" : "-top-6 left-1/2 -translate-x-1/2 cursor-ns-resize"}
              scale={scale}
              start={design.dock.iconSize}
              toValue={(start, dx, dy) => (design.dock.position === "left" ? start + dx / 6 : design.dock.position === "right" ? start - dx / 6 : start - dy / 6)}
              range={[30, 56]}
              format={(value) => `Symbole ${value} px`}
              onChange={(value, done) => onAdjust("dockSize", value, done)}
            >
              <span className="block h-1.5 w-9 rounded-full bg-current" />
            </Handle>
          )}
        </SurfaceSpot>
      </div>
      {badge && <div className="pointer-events-none absolute top-3 left-3 z-10 rounded-full bg-black/60 px-3 py-1 text-[11.5px] font-semibold tracking-wide text-white backdrop-blur-md">{badge}</div>}
      {corner && <div className="absolute top-3 right-3 z-10 rounded-full bg-[#0d101a]/70 backdrop-blur-md">{corner}</div>}
    </div>
  );
}

/** One surface on the stage: a ring and its name while the pointer is on it or it is picked. */
/** The dock on the stage, smaller where it would run off it (as the real dock does on a small screen). */
function FittedDock({ look, children }: { look: NovaDesign["dock"]; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [fit, setFit] = useState(1);
  const vertical = look.position !== "bottom";
  useLayoutEffect(() => {
    const dock = box.current?.querySelector<HTMLElement>(".nova-dock");
    if (!dock) return;
    const measure = () => {
      const length = vertical ? dock.offsetHeight : dock.offsetWidth;
      const room = (vertical ? DESKTOP.height - (look.align === "start" ? 96 : 48) : DESKTOP.width - 48);
      setFit(length > room ? room / length : 1);
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(dock);
    return () => observer.disconnect();
  }, [vertical, look.align]);
  return (
    <div ref={box} style={fit < 1 ? ({ zoom: fit } as CSSProperties) : undefined}>
      {children}
    </div>
  );
}

/** Where the dock sits on the stage: at its edge (bottom, left, right), in the middle or at the
 * start, as far from the edge as its look says (on the edge: right on it). */
function dockSpot(dock: NovaDesign["dock"]): { className: string; style: CSSProperties } {
  const gap = dock.form === "edge" ? 0 : dock.gap;
  // As in the dock's window (dock-window.css): the ears' room at least.
  const start = Math.max(gap, 8) + 6;
  if (dock.position === "bottom") {
    return dock.align === "start" ? { className: "absolute", style: { bottom: gap, left: start } } : { className: "absolute left-1/2 -translate-x-1/2", style: { bottom: gap } };
  }
  const side = dock.position === "left" ? { left: gap } : { right: gap };
  return dock.align === "start" ? { className: "absolute", style: { ...side, top: start } } : { className: "absolute top-1/2 -translate-y-1/2", style: side };
}

function SurfaceSpot({
  surface,
  selected,
  onSelect,
  thumbnail,
  className,
  style,
  radius,
  labelSide = surface === "dock" ? "top" : "bottom",
  children,
}: {
  surface: Surface;
  /** Where its name shows: above or below it, beside a dock that is a column. */
  labelSide?: "top" | "bottom" | "left" | "right";
  selected: Surface | null;
  onSelect?: (surface: Surface) => void;
  thumbnail: boolean;
  className: string;
  style?: CSSProperties;
  radius: number;
  children: ReactNode;
}) {
  if (thumbnail || !onSelect) return <div className={className} style={style}>{children}</div>;
  const picked = selected === surface;
  const choose = () => onSelect(surface);
  return (
    <div
      role="button"
      tabIndex={0}
      aria-pressed={picked}
      aria-label={`${SURFACE_LABEL[surface]} gestalten`}
      data-surface={surface}
      data-picked={picked || undefined}
      onClick={choose}
      onKeyDown={(event: KeyboardEvent) => {
        if (event.target !== event.currentTarget) return;
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          choose();
        }
      }}
      className={cn("group/spot cursor-pointer outline-none", className)}
      style={style}
    >
      {children}
      <span
        aria-hidden
        className={cn(
          "pointer-events-none absolute -inset-[10px] border-2 transition-[opacity,transform,border-color,box-shadow] duration-300 ease-nova",
          picked
            ? "scale-100 border-[var(--color-accent)] opacity-100 shadow-[0_0_0_6px_color-mix(in_srgb,var(--color-accent)_22%,transparent),0_0_40px_color-mix(in_srgb,var(--color-accent)_35%,transparent)]"
            : "scale-[1.02] border-white/70 border-dashed opacity-0 group-hover/spot:scale-100 group-hover/spot:opacity-100 group-focus-visible/spot:scale-100 group-focus-visible/spot:opacity-100",
        )}
        style={{ borderRadius: radius + 10 }}
      />
      <span
        aria-hidden
        className={cn(
          "pointer-events-none absolute z-10 rounded-full px-3 py-1 text-[15px] font-semibold whitespace-nowrap shadow-[0_8px_24px_rgb(0_0_0/0.45)] transition-[opacity,transform] duration-300 ease-nova",
          labelSide === "top" && "left-1/2 -top-[58px] -translate-x-1/2",
          labelSide === "bottom" && "left-1/2 -bottom-[54px] -translate-x-1/2",
          labelSide === "right" && "top-1/2 left-[calc(100%+18px)] -translate-y-1/2",
          labelSide === "left" && "top-1/2 right-[calc(100%+18px)] -translate-y-1/2",
          picked ? "bg-[var(--color-accent)] text-[#0b0d14] opacity-100" : cn("bg-black/75 text-white opacity-0 group-hover/spot:opacity-100", (labelSide === "top" || labelSide === "bottom") && "translate-y-1 group-hover/spot:translate-y-0"),
        )}
      >
        {SURFACE_LABEL[surface]}
      </span>
    </div>
  );
}

interface HandleProps {
  label: string;
  className: string;
  /** The stage's scale: pointer pixels are worth 1/scale on the desktop. */
  scale: number;
  start: number;
  /** The value for a drag of (dx, dy) desktop pixels from where it started. */
  toValue: (start: number, dx: number, dy: number) => number;
  range: [number, number];
  step?: number;
  format: (value: number) => string;
  onChange: (value: number, done: boolean) => void;
  children: ReactNode;
}

/** A grip on the picked surface: drag it and the value follows, with a bubble saying it. */
function Handle({ label, className, scale, start, toValue, range, step = 1, format, onChange, children }: HandleProps) {
  const drag = useRef<{ x: number; y: number; start: number } | null>(null);
  const [value, setValue] = useState<number | null>(null);
  const valueAt = (event: PointerEvent) => {
    const origin = drag.current!;
    const raw = toValue(origin.start, (event.clientX - origin.x) / scale, (event.clientY - origin.y) / scale);
    return Math.min(range[1], Math.max(range[0], Math.round(raw / step) * step));
  };
  return (
    <span
      role="slider"
      tabIndex={0}
      aria-label={label}
      aria-valuemin={range[0]}
      aria-valuemax={range[1]}
      aria-valuenow={value ?? start}
      className={cn(
        "absolute z-20 grid min-h-9 min-w-9 touch-none place-items-center rounded-full border border-white/30 bg-[var(--color-accent)] px-2 text-[#0b0d14] shadow-[0_6px_20px_rgb(0_0_0/0.5),0_0_0_4px_color-mix(in_srgb,var(--color-accent)_30%,transparent)] transition-transform duration-200 ease-nova hover:scale-110 active:scale-95",
        className,
      )}
      onClick={(event) => event.stopPropagation()}
      onPointerDown={(event) => {
        event.stopPropagation();
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { x: event.clientX, y: event.clientY, start };
        setValue(start);
      }}
      onPointerMove={(event) => {
        if (!drag.current) return;
        const next = valueAt(event);
        setValue(next);
        onChange(next, false);
      }}
      onPointerUp={(event) => {
        if (!drag.current) return;
        onChange(valueAt(event), true);
        drag.current = null;
        setValue(null);
      }}
      onKeyDown={(event) => {
        const delta = event.key === "ArrowUp" || event.key === "ArrowRight" ? step : event.key === "ArrowDown" || event.key === "ArrowLeft" ? -step : 0;
        if (!delta) return;
        event.preventDefault();
        event.stopPropagation();
        onChange(Math.min(range[1], Math.max(range[0], start + delta)), true);
      }}
    >
      {children}
      {value !== null && <span className="pointer-events-none absolute -top-12 left-1/2 -translate-x-1/2 rounded-full bg-black/80 px-3 py-1 text-[15px] font-semibold whitespace-nowrap text-white">{format(value)}</span>}
    </span>
  );
}
