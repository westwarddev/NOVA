import { Check, Plus, Redo2, Undo2 } from "lucide-react";
import { type RefObject, useCallback, useEffect, useState } from "react";
import { addWidget, configWidget, current, type Heights, removeWidget, sizeWidget, styleWidget } from "./arrange";
import { desktopKind } from "./catalog";
import { DesktopGallery } from "./DesktopGallery";
import type { DesktopDress } from "./DesktopWidgetView";
import type { Rect } from "./layout";
import { arrange, editDesktop, step, useDesktopLayer } from "./store";
import type { Area, DesktopLayout } from "./types";
import type { Wall } from "./wallpaper";
import { WidgetSettings } from "./WidgetSettings";

const PANEL = { w: 344, h: 556 } as const;

interface DesktopEditingProps {
  display: string;
  layout: DesktopLayout;
  room: Area;
  heights: RefObject<Heights>;
  /** Where the widgets are, in the order of the layout's. */
  rects: readonly Rect[];
  wall: Wall | null;
  dress: DesktopDress;
  picked: string | null;
  onPick: (id: string | null) => void;
  busy: boolean;
}

/** Beside the picked widget: where there is room, never under the bar. */
export function panelSpot(rect: Rect, room: Area): { left: number; top: number } {
  const right = rect.x + rect.w + 18;
  const left = right + PANEL.w <= room.w - 12 ? right : rect.x - 18 - PANEL.w >= 12 ? rect.x - 18 - PANEL.w : Math.max(12, Math.min(room.w - PANEL.w - 12, rect.x + rect.w - PANEL.w - 18));
  return { left: Math.round(left), top: Math.round(Math.max(116, Math.min(rect.y, room.h - PANEL.h - 12))) };
}

/** What lies over the desktop while it is arranged: the bar, the gallery, the picked widget's settings. */
export default function DesktopEditing({ display, layout, room, heights, rects, wall, dress, picked, onPick, busy }: DesktopEditingProps) {
  const { canUndo, canRedo } = useDesktopLayer((s) => s.status);
  const [gallery, setGallery] = useState(layout.widgets.length === 0);
  const now = useCallback(() => current(layout, room, heights.current), [layout, room, heights]);
  const put = (next: DesktopLayout | null, tag?: string) => next && void arrange(display, next, tag);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const typing = (event.target as HTMLElement | null)?.closest?.("input, textarea, [contenteditable=true]");
      if (event.key === "Escape") {
        event.preventDefault();
        if (gallery) setGallery(false);
        else if (picked) onPick(null);
        else void editDesktop(null);
      } else if ((event.ctrlKey || event.metaKey) && !typing) {
        const key = event.key.toLowerCase();
        if (key !== "z" && key !== "y") return;
        event.preventDefault();
        void step(key === "z" && !event.shiftKey);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [gallery, picked, onPick]);

  const index = layout.widgets.findIndex((widget) => widget.id === picked);
  const widget = layout.widgets[index];
  const rect = rects[index];
  return (
    <>
      <div className="nd-bar" role="toolbar" aria-label="Desktop anordnen">
        <button type="button" aria-pressed={gallery} onClick={() => setGallery((open) => !open)}>
          <Plus size={16} aria-hidden /> Widget hinzufügen
        </button>
        <hr aria-hidden />
        <button type="button" data-icon aria-label="Rückgängig (Strg+Z)" title="Rückgängig (Strg+Z)" disabled={!canUndo} onClick={() => void step(true)}>
          <Undo2 size={16} />
        </button>
        <button type="button" data-icon aria-label="Wiederholen (Strg+Y)" title="Wiederholen (Strg+Y)" disabled={!canRedo} onClick={() => void step(false)}>
          <Redo2 size={16} />
        </button>
        <hr aria-hidden />
        <button type="button" data-main onClick={() => void editDesktop(null)}>
          <Check size={16} strokeWidth={2.6} aria-hidden /> Fertig
        </button>
      </div>
      {gallery && (
        <div className="nd-panel" data-gallery>
          <DesktopGallery
            dress={dress}
            wall={wall}
            placed={layout.widgets.map((w) => w.kind)}
            onAdd={(kind) => {
              const added = addWidget(now(), kind);
              if (!added) return false;
              void arrange(display, added.layout);
              onPick(added.id);
              return true;
            }}
            onClose={() => setGallery(false)}
          />
        </div>
      )}
      {widget && rect && !gallery && !busy && (
        <div className="nd-panel" role="group" aria-label={`${desktopKind(widget.kind)?.name ?? "Widget"} einstellen`} style={{ width: PANEL.w, ...panelSpot(rect, room) }}>
          <b>{desktopKind(widget.kind)?.name}</b>
          <WidgetSettings
            widget={widget}
            onStyle={(style) => put(styleWidget(now(), widget.id, style))}
            onSize={(size) => put(sizeWidget(now(), widget.id, size, heights.current))}
            onConfig={(patch) => put(configWidget(now(), widget.id, patch, heights.current), `config:${widget.id}`)}
            onRemove={() => {
              put(removeWidget(now(), widget.id));
              onPick(null);
            }}
          />
        </div>
      )}
      {!gallery && !widget && <p className="nd-hint">Zieh die Widgets dahin, wo du sie haben willst. Ein Klick zeigt, was du an ihnen einstellen kannst.</p>}
    </>
  );
}
