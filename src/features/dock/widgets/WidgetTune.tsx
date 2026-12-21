import { Check, Layers, Trash2, Unlink } from "lucide-react";
import type { CSSProperties } from "react";
import type { DockWidget, DockWidgetSize } from "../types";
import type { DockWidgetDefinition } from "./types";

/** A widget's own colour (null: the dock's accent). */
export const WIDGET_ACCENTS: readonly (string | null)[] = [null, "#8fb6ff", "#5eead4", "#4ade80", "#fbbf24", "#fb923c", "#f87171", "#f472b6", "#a78bfa"];

/** How a tile looks: glass like the dock, bold in its colour, or clear (no tile at all). */
export type TileStyle = "glass" | "bold" | "clear";
const STYLES: readonly { value: TileStyle; label: string }[] = [
  { value: "glass", label: "Glas" },
  { value: "bold", label: "Kräftig" },
  { value: "clear", label: "Ohne" },
];
const SIZES: Record<DockWidgetSize, string> = { s: "Klein", m: "Mittel", l: "Groß" };

/** What the dock keeps in a widget's config for itself (every widget has them). */
export function tuneOf(widget: DockWidget): { accent: string | null; style: TileStyle; stack: string | null } {
  const accent = typeof widget.config._accent === "string" && /^#[0-9a-f]{6}$/i.test(widget.config._accent) ? widget.config._accent : null;
  const style = widget.config._style === "bold" || widget.config._style === "clear" ? widget.config._style : "glass";
  const stack = typeof widget.config._stack === "string" && widget.config._stack ? widget.config._stack : null;
  return { accent, style, stack };
}

/**
 * A widget's own settings (from its right-click menu or the gear on its card): size, colour,
 * how its tile looks, stacking it with its neighbour, removing it.
 */
export function WidgetTune({
  widget,
  definition,
  vertical,
  at,
  canStack,
  onChange,
  onStack,
  onUnstack,
  onRemove,
}: {
  widget: DockWidget;
  definition: DockWidgetDefinition;
  vertical: boolean;
  at: number;
  /** There is a neighbour to stack with. */
  canStack: boolean;
  onChange: (change: { size?: DockWidgetSize; accent?: string | null; style?: TileStyle }) => void;
  onStack: () => void;
  onUnstack: () => void;
  onRemove: () => void;
}) {
  const tune = tuneOf(widget);
  const size = definition.sizes.includes(widget.size) ? widget.size : definition.defaultSize;
  const Icon = definition.icon;
  return (
    <div className="nova-dock-menu nova-dock-tune" role="dialog" aria-label={`${definition.name} anpassen`} style={{ "--at": `${at}px`, ...(tune.accent ? { "--dock-accent": tune.accent } : {}) } as CSSProperties}>
      <span className="nova-dock-tune-title">
        <Icon size={14} aria-hidden />
        {definition.name}
      </span>
      {definition.sizes.length > 1 && !vertical && (
        <div className="nova-dock-tune-row">
          <span>Größe</span>
          <div className="nova-dock-tune-chips" role="radiogroup" aria-label="Größe">
            {definition.sizes.map((s) => (
              <button key={s} type="button" role="radio" aria-checked={s === size} onClick={() => onChange({ size: s })}>
                {SIZES[s]}
              </button>
            ))}
          </div>
        </div>
      )}
      <div className="nova-dock-tune-row">
        <span>Farbe</span>
        <div className="nova-dock-tune-swatches" role="radiogroup" aria-label="Farbe">
          {WIDGET_ACCENTS.map((color) => (
            <button
              key={color ?? "dock"}
              type="button"
              role="radio"
              aria-checked={color === tune.accent}
              aria-label={color ?? "Wie das Dock"}
              title={color ?? "Wie das Dock"}
              data-dock={color === null || undefined}
              style={color ? { background: color } : undefined}
              onClick={() => onChange({ accent: color })}
            >
              {color === tune.accent && <Check size={11} strokeWidth={3.4} />}
            </button>
          ))}
        </div>
      </div>
      <div className="nova-dock-tune-row">
        <span>Kachel</span>
        <div className="nova-dock-tune-chips" role="radiogroup" aria-label="Kachel">
          {STYLES.map((s) => (
            <button key={s.value} type="button" role="radio" aria-checked={s.value === tune.style} onClick={() => onChange({ style: s.value })}>
              {s.label}
            </button>
          ))}
        </div>
      </div>
      <div className="nova-dock-tune-actions">
        {tune.stack ? (
          <button type="button" onClick={onUnstack}>
            <Unlink size={13} /> Aus dem Stapel lösen
          </button>
        ) : (
          <button type="button" disabled={!canStack} onClick={onStack} title={canStack ? "Mit dem Widget daneben auf einen Platz – das Mausrad wechselt" : "Kein Widget daneben"}>
            <Layers size={13} /> Mit dem Nachbarn stapeln
          </button>
        )}
        <button type="button" data-tone="danger" onClick={onRemove}>
          <Trash2 size={13} /> Entfernen
        </button>
      </div>
    </div>
  );
}
