import { type CSSProperties, type HTMLAttributes, memo, type ReactNode, useEffect, useRef } from "react";
import { dockVariables } from "@/features/dock/DockView";
import { DEFAULT_DOCK_LOOK, type DockMaterial, type DockWidget } from "@/features/dock/types";
import type { DockWidgetProps } from "@/features/dock/widgets/types";
import { WidgetGuard } from "@/features/dock/widgets/WidgetGuard";
import { configOf, desktopKind, zoomOf } from "./catalog";
import { behind, readable } from "./contrast";
import type { Rect } from "./layout";
import type { DesktopWidget } from "./types";
import type { Wall } from "./wallpaper";
import "@/features/dock/dock.css";
import "@/features/dock/widgets/widgets.css";
import "./desktop.css";
import "./wall/wall.css";

/** How the desktop's widgets are dressed: NOVA's own material and corners. */
export interface DesktopDress {
  material: DockMaterial;
  /** In percent of NOVA's own. */
  corners: number;
}
export const PLAIN_DRESS: DesktopDress = { material: "glass", corners: 100 };

/** What a widget may ask for while it is used (a picture asks for nothing). */
export interface DesktopUse {
  /** The id its data is kept under: the dock's, where the same widget is in the dock too. */
  dataId: (widget: DesktopWidget) => string;
  onConfig: (id: string, patch: Record<string, unknown>) => void;
  keyboard: (on: boolean) => void;
}

/** The dock's variables for cards that lie open on the desktop. */
const CARD_VARIABLES = dockVariables({ ...DEFAULT_DOCK_LOOK, iconSize: 46, labels: false });

export interface SurfaceProps {
  widget: DesktopWidget;
  /** Where it is in the canvas (its own pixels). */
  rect: Rect;
  wall: Wall | null;
  /** The whole display in the canvas's pixels: the wallpaper is laid there. */
  display: Rect;
  dress: DesktopDress;
}

/** What its panel needs from the wallpaper: the ink, the shade, the fog, and the cut itself. */
export function surfaceOf({ widget, rect, wall, display, dress }: SurfaceProps): { ink: "light" | "dark"; shade: number; style: CSSProperties; cut: CSSProperties } {
  const at = { x: (rect.x - display.x) / display.w, y: (rect.y - display.y) / display.h, w: rect.w / display.w, h: rect.h / display.h };
  const card = !desktopKind(widget.kind)?.wall;
  const how = wall ? readable(behind(wall.light, at), card || widget.style !== "bare") : { ink: "light" as const, shade: 0, fog: 0.62 };
  const shade = widget.style === "bare" ? how.shade : 0;
  const accent = typeof widget.config._accent === "string" && /^#[0-9a-f]{6}$/i.test(widget.config._accent) ? widget.config._accent : null;
  return {
    ink: how.ink,
    shade,
    style: {
      "--nd-radius": `${Math.round((26 * dress.corners) / 100)}px`,
      "--nd-fog": how.fog.toFixed(3),
      "--nd-shade": shade.toFixed(3),
      ...(accent ? { "--nova-accent": accent } : {}),
    } as CSSProperties,
    cut: wall ? { backgroundImage: `url("${wall.url}")`, backgroundSize: `${display.w}px ${display.h}px`, backgroundPosition: `calc(${display.x - rect.x}px + var(--nd-out, 0px)) calc(${display.y - rect.y}px + var(--nd-out, 0px))` } : {},
  };
}

/** A card's own height, told again whenever it changes. */
function useNaturalHeight(width: number, onHeight: ((height: number) => void) | undefined) {
  const box = useRef<HTMLDivElement>(null);
  const tell = useRef(onHeight);
  tell.current = onHeight;
  useEffect(() => {
    const element = box.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const measure = () => {
      const seen = element.getBoundingClientRect();
      // Whatever it is zoomed by, its width is known in its own pixels.
      if (seen.width > 0) tell.current?.(Math.round((seen.height * width) / seen.width));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [width]);
  return box;
}

/** The widget as the dock's catalogue knows it: what its card and its tile take. */
function dockPropsOf(widget: DesktopWidget, use: DesktopUse | null, preview: boolean): DockWidgetProps {
  const size = desktopKind(widget.kind)!.card!.defaultSize;
  const asDock: DockWidget = { id: use ? use.dataId(widget) : widget.id, kind: widget.kind, size, zone: "tail", index: 0, config: widget.config };
  return {
    widget: asDock,
    config: configOf(widget),
    setConfig: (patch) => use?.onConfig(widget.id, patch as Record<string, unknown>),
    size,
    vertical: false,
    preview,
    keyboard: use?.keyboard ?? (() => {}),
    closeCard: () => {},
  };
}

/** A widget's tile, unseen: in the dock's catalogue it is the tile that rings, counts and
 * remembers, and on the desktop only the card shows. */
export function WidgetEngine({ widget, use }: { widget: DesktopWidget; use: DesktopUse }) {
  const card = desktopKind(widget.kind)?.card;
  if (!card?.Tile) return null;
  const Tile = card.Tile;
  return (
    <span hidden aria-hidden>
      <WidgetGuard name={card.name} as="nothing">
        <Tile {...dockPropsOf(widget, use, false)} />
      </WidgetGuard>
    </span>
  );
}

function CardContent({ widget, use, preview, onHeight }: { widget: DesktopWidget; use: DesktopUse | null; preview: boolean; onHeight?: (height: number) => void }) {
  const card = desktopKind(widget.kind)!.card!;
  const width = card.cardWidth ?? 300;
  const box = useNaturalHeight(width, onHeight);
  const Card = card.Card!;
  return (
    <div className="nova-dock nova-dock-bare" data-material="glass" style={CARD_VARIABLES}>
      <div ref={box} className="nova-dock-card nova-dock-card-static" data-kind={widget.kind} style={{ width }}>
        <WidgetGuard name={card.name} as="card">
          <Card {...dockPropsOf(widget, use, preview)} />
        </WidgetGuard>
      </div>
    </div>
  );
}

/** What is in a widget's panel. Drawn again only when the widget itself changes, not while it is dragged. */
export const WidgetContent = memo(function WidgetContent({ widget, use, preview, onHeight }: { widget: DesktopWidget; use: DesktopUse | null; preview: boolean; onHeight?: (id: string, height: number) => void }) {
  const known = desktopKind(widget.kind);
  if (!known) return null;
  const zoom = zoomOf(widget.kind, widget.size);
  if (known.wall) {
    const config = configOf(widget);
    const box = known.wall.box(config);
    const View = known.wall.View;
    return (
      <div style={{ zoom, width: box.w, height: box.h }}>
        <WidgetGuard name={known.name} as="card">
          <View id={widget.id} config={config} style={widget.style} preview={preview} />
        </WidgetGuard>
      </div>
    );
  }
  return (
    <div style={{ zoom }}>
      <CardContent widget={widget} use={use} preview={preview} onHeight={onHeight && ((height) => onHeight(widget.id, height))} />
    </div>
  );
});

/** A widget on its own, for the gallery: as large as its panel. */
export function WidgetPicture({ widget, dress, wall, width, height }: { widget: DesktopWidget; dress: DesktopDress; wall: Wall | null; width: number; height?: number }) {
  const rect = { x: 0, y: 0, w: width, h: height ?? widget.h };
  const surface = surfaceOf({ widget, rect, wall, display: { x: -300, y: -200, w: 1280, h: 720 }, dress });
  return (
    <div className="nd-canvas" style={{ width, height }}>
      <WidgetPanel widget={widget} surface={surface} dress={dress} style={{ position: "relative", width, height }}>
        <WidgetContent widget={widget} use={null} preview />
      </WidgetPanel>
    </div>
  );
}

/** `still`: what is in it takes no clicks and no keys (it is being arranged). */
export function WidgetPanel({ widget, surface, dress, style, still = false, children, after, ...rest }: { widget: DesktopWidget; surface: ReturnType<typeof surfaceOf>; dress: DesktopDress; style: CSSProperties; still?: boolean; children: ReactNode; after?: ReactNode } & Omit<HTMLAttributes<HTMLDivElement>, "style" | "children">) {
  const known = desktopKind(widget.kind);
  return (
    <div
      {...rest}
      className="nd-widget"
      data-desktop-widget={widget.id}
      data-style={widget.style}
      data-ink={surface.ink}
      data-material={dress.material}
      data-wall={known?.wall ? "" : undefined}
      data-card={known?.card ? "" : undefined}
      style={{ ...surface.style, ...style }}
    >
      {widget.style === "bare" ? (
        surface.shade > 0.01 && (
          <span className="nd-shade" aria-hidden>
            <span className="nd-cut" style={surface.cut} />
          </span>
        )
      ) : (
        <span className="nd-surface" aria-hidden>
          {widget.style === "glass" && dress.material !== "black" && <span className="nd-cut" style={surface.cut} />}
        </span>
      )}
      <div className="nd-content" inert={still}>
        {children}
      </div>
      {after}
    </div>
  );
}
