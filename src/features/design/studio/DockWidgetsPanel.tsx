import { Check, LayoutGrid, Layers, Palette, Pencil, X } from "lucide-react";
import { useState } from "react";
import { WidgetsIcon } from "@/components/icons";
import { DOCK_WIDGETS, dockWidget } from "@/features/dock/widgets/registry";
import { normalizeStacks, stackOf } from "@/features/dock/widgets/stacks";
import { tuneOf, WIDGET_ACCENTS, type TileStyle } from "@/features/dock/widgets/WidgetTune";
import type { DockLook, DockWidget, DockWidgetSize } from "@/features/dock/types";
import { cn } from "@/lib/cn";
import { WidgetGallery } from "./WidgetGallery";

const SIZE_SHORT: Record<DockWidgetSize, string> = { s: "S", m: "M", l: "L" };
const ZONE_TEXT = {
  lead: "vor den Apps",
  apps: "zwischen den Apps",
  tail: "nach den Apps",
} as const;
/** What a screen reader (and the tooltip) calls each colour of WIDGET_ACCENTS. */
const ACCENT_NAMES: Record<string, string> = {
  "#8fb6ff": "Blau",
  "#5eead4": "Türkis",
  "#4ade80": "Grün",
  "#fbbf24": "Gelb",
  "#fb923c": "Orange",
  "#f87171": "Rot",
  "#f472b6": "Pink",
  "#a78bfa": "Violett",
};
const accentName = (color: string | null) => (color ? (ACCENT_NAMES[color.toLowerCase()] ?? color) : "Wie das Dock");
const STYLE_TEXT: readonly { value: TileStyle; label: string }[] = [
  { value: "glass", label: "Glas" },
  { value: "bold", label: "Kräftig" },
  { value: "clear", label: "Ohne" },
];

/**
 * The dock's widgets in the studio: what is in the bar (size, out again), the gallery with all of
 * them, and the dock's own edit mode, where they are put in place by hand.
 */
export function DockWidgetsPanel({ look, widgets, onWidgets: saveWidgets, onEditOnDock, desktop }: { look: DockLook; widgets: readonly DockWidget[]; onWidgets: (widgets: DockWidget[]) => void; onEditOnDock: () => void; desktop: boolean }) {
  const onWidgets = (list: DockWidget[]) => saveWidgets(normalizeStacks(list));
  const [gallery, setGallery] = useState(false);
  const [tuning, setTuning] = useState<string | null>(null);
  const retune = (widget: DockWidget, patch: { accent?: string | null; style?: TileStyle }) => {
    const config = { ...widget.config };
    if (patch.accent !== undefined) {
      if (patch.accent) config._accent = patch.accent;
      else delete config._accent;
    }
    if (patch.style !== undefined) {
      if (patch.style === "glass") delete config._style;
      else config._style = patch.style;
    }
    onWidgets(widgets.map((w) => (w.id === widget.id ? { ...w, config } : w)));
  };
  return (
    <div>
      {widgets.length === 0 ? (
        <div className="flex items-center gap-3 rounded-[14px] border border-dashed border-line-strong bg-white/[0.015] p-3">
          <span className="grid size-9 shrink-0 place-items-center rounded-[11px] bg-accent/15 text-accent-text">
            <WidgetsIcon size={18} aria-hidden />
          </span>
          <span className="min-w-0">
            <span className="block text-[13px] font-medium text-fg">Noch keine Widgets</span>
            <span className="block text-[12px] leading-snug text-fg-muted">Timer, Wetter, Notizen und mehr – {DOCK_WIDGETS.length} zur Auswahl.</span>
          </span>
        </div>
      ) : (
        <ul aria-label="Widgets im Dock" className="flex flex-col gap-1.5">
          {widgets.map((widget) => {
            const definition = dockWidget(widget.kind);
            if (!definition) return null;
            const Icon = definition.icon;
            const size = definition.sizes.includes(widget.size) ? widget.size : definition.defaultSize;
            const tune = tuneOf(widget);
            const open = tuning === widget.id;
            return (
              <li key={widget.id} className={cn("rounded-[13px] border transition-colors", open ? "border-line-strong bg-white/[0.05]" : "border-line bg-white/[0.025]")}>
                <div className="flex items-center gap-2.5 p-1.5">
                  <span className="grid size-8 shrink-0 place-items-center rounded-[10px] bg-white/[0.05]">
                    <Icon size={15} className={cn(!tune.accent && "text-accent-text")} style={tune.accent ? { color: tune.accent } : undefined} aria-hidden />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-[12.5px] font-medium text-fg">{definition.name}</span>
                    <span className="flex items-center gap-1 truncate text-[11px] text-fg-subtle">
                      {ZONE_TEXT[widget.zone]}
                      {stackOf(widget) && (
                        <span className="inline-flex items-center gap-0.5 text-fg-muted">
                          · <Layers size={10} aria-hidden /> gestapelt
                        </span>
                      )}
                    </span>
                  </span>
                  <button
                    type="button"
                    aria-label={`${definition.name}: Farbe und Kachel`}
                    aria-expanded={open}
                    onClick={() => setTuning(open ? null : widget.id)}
                    className={cn("grid size-7 place-items-center rounded-full transition-colors hover:bg-white/[0.08]", open ? "bg-white/[0.1] text-fg" : "text-fg-muted hover:text-fg")}
                  >
                    <Palette size={14} />
                  </button>
                  {/* Always as wide as three sizes, so the buttons stand in one column down the list. */}
                  <span className="flex w-[76px] shrink-0 justify-end">
                    {definition.sizes.length > 1 && (
                      <span className="flex rounded-full bg-black/20 p-0.5" role="radiogroup" aria-label={`Größe von ${definition.name}`}>
                        {definition.sizes.map((s) => (
                          <button
                            key={s}
                            type="button"
                            role="radio"
                            aria-checked={s === size}
                            aria-label={s === "s" ? "Klein" : s === "m" ? "Mittel" : "Groß"}
                            onClick={() => onWidgets(widgets.map((w) => (w.id === widget.id ? { ...w, size: s } : w)))}
                            className={cn("h-6 w-6 rounded-full text-[11px] font-semibold transition-colors", s === size ? "bg-white/[0.16] text-fg" : "text-fg-muted hover:text-fg")}
                          >
                            {SIZE_SHORT[s]}
                          </button>
                        ))}
                      </span>
                    )}
                  </span>
                  <button
                    type="button"
                    aria-label={`${definition.name} entfernen`}
                    onClick={() => onWidgets(widgets.filter((w) => w.id !== widget.id))}
                    className="grid size-7 place-items-center rounded-full text-fg-muted transition-colors hover:bg-white/[0.08] hover:text-fg"
                  >
                    <X size={14} />
                  </button>
                </div>
                {open && (
                  <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-white/[0.06] px-2.5 py-2">
                    <span className="flex items-center gap-1.5" role="radiogroup" aria-label={`Farbe von ${definition.name}`}>
                      {WIDGET_ACCENTS.map((color) => (
                        <button
                          key={color ?? "dock"}
                          type="button"
                          role="radio"
                          aria-checked={color === tune.accent}
                          aria-label={accentName(color)}
                          title={accentName(color)}
                          onClick={() => retune(widget, { accent: color })}
                          className={cn("grid size-5 place-items-center rounded-full text-[#0b0d12] ring-1 ring-white/20", color === tune.accent && "ring-2 ring-fg")}
                          style={{
                            background: color ?? "conic-gradient(#8fb6ff, #a78bfa, #f472b6, #fb923c, #4ade80, #8fb6ff)",
                          }}
                        >
                          {color === tune.accent && <Check size={11} strokeWidth={3.4} className={color ? undefined : "text-white"} />}
                        </button>
                      ))}
                    </span>
                    <span className="flex rounded-full bg-black/20 p-0.5" role="radiogroup" aria-label={`Kachel von ${definition.name}`}>
                      {STYLE_TEXT.map((s) => (
                        <button
                          key={s.value}
                          type="button"
                          role="radio"
                          aria-checked={s.value === tune.style}
                          onClick={() => retune(widget, { style: s.value })}
                          className={cn("h-6 rounded-full px-2.5 text-[11px] font-semibold transition-colors", s.value === tune.style ? "bg-white/[0.16] text-fg" : "text-fg-muted hover:text-fg")}
                        >
                          {s.label}
                        </button>
                      ))}
                    </span>
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <div className={cn("mt-3 grid gap-2", desktop && "grid-cols-2")}>
        <button
          type="button"
          onClick={() => setGallery(true)}
          className="flex h-9 items-center justify-center gap-2 rounded-full bg-[var(--color-accent)] px-3 text-[12.5px] font-semibold text-[#0b0d14] transition-[filter,transform] hover:brightness-110 active:scale-[0.97]"
        >
          <LayoutGrid size={14} aria-hidden />
          Galerie öffnen
        </button>
        {desktop && (
          <button
            type="button"
            onClick={onEditOnDock}
            title="Im Dock selbst: Widgets ziehen, anordnen, entfernen"
            className="flex h-9 items-center justify-center gap-2 rounded-full border border-line px-3 text-[12.5px] font-medium text-fg transition-colors hover:border-line-strong hover:bg-white/[0.06]"
          >
            <Pencil size={13} aria-hidden />
            Am Dock bearbeiten
          </button>
        )}
      </div>
      <WidgetGallery
        open={gallery}
        look={look}
        widgets={widgets}
        onAdd={(widget) => !widgets.some((w) => w.kind === widget.kind) && onWidgets([...widgets, widget])}
        onResize={(kind, size) => onWidgets(widgets.map((w) => (w.kind === kind ? { ...w, size } : w)))}
        onReplace={onWidgets}
        onClose={() => setGallery(false)}
      />
    </div>
  );
}
