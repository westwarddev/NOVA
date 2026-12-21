import { Maximize2, X } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type PointerEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { current, type Heights, liveRects, moveWidget, nudgeWidget, placeText, removeWidget, sizeNear, sizeWidget } from "./arrange";
import { boxOf, desktopKind, SIZE_NAMES } from "./catalog";
import { type DesktopDress, type DesktopUse, surfaceOf, WidgetContent, WidgetPanel } from "./DesktopWidgetView";
import { GRID, type Guide, type Rect, resolve, snap } from "./layout";
import type { Area, DesktopLayout, DesktopSize, DesktopWidget } from "./types";
import type { Wall } from "./wallpaper";

interface DesktopCanvasProps {
  layout: DesktopLayout;
  /** The free part of the display (logical px), and the whole display seen from its corner. */
  room: Area;
  display: Rect;
  wall: Wall | null;
  dress: DesktopDress;
  /** A picture: it shows, nothing it does is kept. */
  preview?: boolean;
  use?: DesktopUse | null;
  /** Widgets can be moved, resized and taken off. */
  editing?: boolean;
  /** How much larger handles and lines are drawn (the stage is a miniature). */
  hair?: number;
  picked?: string | null;
  onPick?: (id: string | null) => void;
  onChange?: (layout: DesktopLayout, tag?: string) => void;
  /** Cards' heights as they are drawn here. */
  onHeights?: (heights: Heights) => void;
  /** Where each widget is, in the room's pixels (for clicks that must reach it). */
  onRects?: (rects: Rect[]) => void;
  /** A widget is being dragged or stretched (whatever lies beside it should step back). */
  onBusy?: (busy: boolean) => void;
}

interface Drag {
  id: string;
  pointer: { x: number; y: number };
  start: Rect;
  at: { x: number; y: number };
  guides: Guide[];
  moved: boolean;
}

interface Stretch {
  id: string;
  start: Rect;
  size: DesktopSize;
}

const STEPS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
/** A pointer that moved less than this only clicked. */
const CLICK = 4;

/**
 * A display's widgets, each in its place: on the desktop itself, and in miniature on the
 * studio's stage. While editing they are dragged (with lines for what they line up with),
 * stretched by the corner through their sizes, moved with the arrow keys and taken off.
 */
export function DesktopCanvas({ layout, room, display, wall, dress, preview = false, use = null, editing = false, hair = 1, picked = null, onPick, onChange, onHeights, onRects, onBusy }: DesktopCanvasProps) {
  const root = useRef<HTMLDivElement>(null);
  const { zoom, area, widgets } = useMemo(() => resolve(layout, room), [layout, room.w, room.h]);
  const [heights, setHeights] = useState<Heights>({});
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const [stretch, setStretch] = useState<Stretch | null>(null);
  const measured = useCallback((id: string, height: number) => setHeights((now) => (now[id] === height ? now : { ...now, [id]: height })), []);
  const rects = useMemo(() => liveRects(widgets, area, heights), [widgets, area, heights]);
  const whole: Rect = useMemo(() => ({ x: display.x / zoom, y: display.y / zoom, w: display.w / zoom, h: display.h / zoom }), [display.x, display.y, display.w, display.h, zoom]);

  useEffect(() => onHeights?.(heights), [heights, onHeights]);
  useEffect(() => onRects?.(rects.map((r) => ({ x: r.x * zoom, y: r.y * zoom, w: r.w * zoom, h: r.h * zoom }))), [rects, zoom, onRects]);

  const busy = Boolean(drag?.moved || stretch);
  useEffect(() => onBusy?.(busy), [busy, onBusy]);

  /** How many screen pixels one of the canvas's pixels is. */
  const scale = () => (root.current ? root.current.getBoundingClientRect().width / area.w || 1 : 1);
  const base = () => current(layout, room, heights);
  const put = (next: DesktopLayout | null, tag?: string) => next && onChange?.(next, tag);

  const track = (next: Drag | null) => {
    dragRef.current = next;
    setDrag(next);
  };

  const grab = (event: PointerEvent<HTMLElement>, widget: DesktopWidget, rect: Rect) => {
    if (!editing || event.button !== 0 || (event.target as Element).closest("[data-nd-handle]")) return;
    event.stopPropagation();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    onPick?.(widget.id);
    track({ id: widget.id, pointer: { x: event.clientX, y: event.clientY }, start: rect, at: { x: rect.x, y: rect.y }, guides: [], moved: false });
  };
  const pull = (event: PointerEvent<HTMLElement>) => {
    const now = dragRef.current;
    if (!now) return;
    const [dx, dy] = [event.clientX - now.pointer.x, event.clientY - now.pointer.y];
    if (!now.moved && Math.hypot(dx, dy) < CLICK) return;
    const s = scale();
    const others = rects.filter((_, i) => widgets[i]!.id !== now.id);
    const { x, y, guides } = snap({ ...now.start, x: now.start.x + dx / s, y: now.start.y + dy / s }, others, area, event.altKey);
    track({ ...now, at: { x, y }, guides, moved: true });
  };
  const drop = () => {
    const now = dragRef.current;
    if (!now) return;
    track(null);
    if (now.moved) put(moveWidget(base(), now.id, now.at.x, now.at.y));
  };

  const onKey = (event: KeyboardEvent<HTMLElement>, widget: DesktopWidget) => {
    if (!editing || event.target !== event.currentTarget) return;
    const step = STEPS[event.key];
    if (step) {
      event.preventDefault();
      event.stopPropagation();
      const by = event.shiftKey ? 1 : GRID;
      put(nudgeWidget(base(), widget.id, step[0] * by, step[1] * by), `nudge:${widget.id}`);
    } else if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      put(removeWidget(base(), widget.id));
      onPick?.(null);
    } else if (event.key === "+" || event.key === "-") {
      event.preventDefault();
      const sizes = desktopKind(widget.kind)?.sizes ?? [];
      const next = sizes[sizes.indexOf(widget.size) + (event.key === "+" ? 1 : -1)];
      if (next) put(sizeWidget(base(), widget.id, next, heights));
    } else if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onPick?.(widget.id);
    }
  };

  return (
    <div
      ref={root}
      className="nd-canvas"
      data-editing={editing || undefined}
      style={{ width: area.w, height: area.h, zoom, "--nd-hair": hair / zoom } as CSSProperties}
      onPointerDown={editing ? () => onPick?.(null) : undefined}
    >
      {widgets.map((widget, i) => {
        const known = desktopKind(widget.kind);
        if (!known) return null;
        const dragging = drag?.id === widget.id && drag.moved;
        const stretching = stretch?.id === widget.id ? stretch : null;
        const rect = dragging ? { ...rects[i]!, ...drag.at } : rects[i]!;
        const surface = surfaceOf({ widget, rect, wall, display: whole, dress });
        return (
          <WidgetPanel
            key={widget.id}
            widget={widget}
            surface={surface}
            dress={dress}
            still={editing}
            style={{ left: rect.x, top: rect.y, width: rect.w, height: rect.h, ...(known.card ? { maxHeight: rect.h } : {}) }}
            {...(editing
              ? {
                  role: "button",
                  tabIndex: 0,
                  "aria-pressed": picked === widget.id,
                  "aria-label": `${known.name}, ${placeText(rect, area)}. Mit den Pfeiltasten verschieben, mit Entf entfernen.`,
                  "data-picked": picked === widget.id || undefined,
                  "data-dragging": dragging || undefined,
                  onPointerDown: (event: PointerEvent<HTMLElement>) => grab(event, widget, rects[i]!),
                  onPointerMove: pull,
                  onPointerUp: drop,
                  onPointerCancel: () => track(null),
                  onKeyDown: (event: KeyboardEvent<HTMLElement>) => onKey(event, widget),
                }
              : { role: "group", "aria-label": known.name })}
            after={
              editing && (
                <>
                  <span className="nd-frame" aria-hidden />
                  <span className="nd-tools" data-nd-handle>
                    <button
                      type="button"
                      className="nd-tool"
                      aria-label={`${known.name} entfernen`}
                      title="Entfernen"
                      onClick={() => {
                        put(removeWidget(base(), widget.id));
                        onPick?.(null);
                      }}
                    >
                      <X strokeWidth={2.6} />
                    </button>
                  </span>
                  {known.sizes.length > 1 && (
                    <span
                      className="nd-grip"
                      data-nd-handle
                      aria-hidden
                      title="Größe: ziehen"
                      onPointerDown={(event) => {
                        event.stopPropagation();
                        event.currentTarget.setPointerCapture?.(event.pointerId);
                        setStretch({ id: widget.id, start: rects[i]!, size: widget.size });
                      }}
                      onPointerMove={(event) => {
                        if (!stretching || !root.current) return;
                        const edge = (event.clientX - root.current.getBoundingClientRect().left) / scale();
                        // Widgets at the right keep that edge: there the corner is pulled the other way.
                        const size = sizeNear(widget, Math.max(edge - stretching.start.x, 40));
                        if (size !== stretching.size) setStretch({ ...stretching, size });
                      }}
                      onPointerUp={() => {
                        if (!stretching) return;
                        setStretch(null);
                        if (stretching.size !== widget.size) put(sizeWidget(base(), widget.id, stretching.size, heights));
                      }}
                      onPointerCancel={() => setStretch(null)}
                    >
                      <Maximize2 strokeWidth={2.6} />
                      {stretching && <span className="nd-grip-size">{SIZE_NAMES[stretching.size]}</span>}
                    </span>
                  )}
                  {stretching && stretching.size !== widget.size && <StretchGhost widget={widget} size={stretching.size} height={heights[widget.id]} />}
                </>
              )
            }
          >
            <WidgetContent widget={widget} use={use} preview={preview} onHeight={measured} />
          </WidgetPanel>
        );
      })}
      {drag?.guides.map((guide) => (
        <span
          key={`${guide.axis}${guide.at}`}
          className="nd-guide"
          aria-hidden
          style={
            guide.axis === "x"
              ? { left: guide.at - hair / zoom / 2, top: guide.from, width: hair / zoom, height: guide.to - guide.from }
              : { top: guide.at - hair / zoom / 2, left: guide.from, height: hair / zoom, width: guide.to - guide.from }
          }
        />
      ))}
    </div>
  );
}

/** The outline a widget would have in the size the corner is at. */
function StretchGhost({ widget, size, height }: { widget: DesktopWidget; size: DesktopSize; height?: number }) {
  const box = boxOf({ ...widget, size }, height);
  return <span className="nd-frame nd-ghost" aria-hidden style={{ inset: "auto", left: 0, top: 0, width: box.w, height: box.h }} />;
}
