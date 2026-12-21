import { Check, Globe, Plus, Search, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type CSSProperties, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { WidgetsIcon } from "@/components/icons";
import { dockVariables } from "@/features/dock/DockView";
import { DEFAULT_DOCK_LOOK, type DockLook, type DockWidget, type DockWidgetSize } from "@/features/dock/types";
import { DOCK_WIDGETS, findDockWidgets, NEW_KINDS } from "@/features/dock/widgets/registry";
import { makeWidget } from "@/features/dock/widgets/runtime";
import { WIDGET_SETS, widgetsOfSet } from "@/features/dock/widgets/sets";
import { DOCK_WIDGET_CATEGORIES, type DockWidgetCategory, type DockWidgetDefinition } from "@/features/dock/widgets/types";
import { WidgetPicture } from "@/features/dock/widgets/WidgetDrawer";
import { cn } from "@/lib/cn";
import "@/features/dock/dock.css";
import "@/features/dock/widgets/widgets.css";

const SIZE_LABEL: Record<DockWidgetSize, string> = { s: "Klein", m: "Mittel", l: "Groß" };

/** The dock's look for the gallery's pictures: the user's colours and material, a size that reads well. */
function pictureLook(look: DockLook, icon = 46): CSSProperties {
  return dockVariables({ ...DEFAULT_DOCK_LOOK, ...look, iconSize: icon, labels: false });
}

/** Widgets as the dock draws them, outside the dock: a bare dock around them for its variables. */
function Bare({ look, children, className, icon }: { look: DockLook; children: ReactNode; className?: string; icon?: number }) {
  return (
    <div className={cn("nova-dock nova-dock-bare", className)} data-material={look.material} style={pictureLook(look, icon)}>
      {children}
    </div>
  );
}

/**
 * The widget gallery: every widget live, with search and areas; one picked shows all its sizes
 * and its card, working, before it goes into the dock.
 */
export function WidgetGallery({ open, look, widgets, onAdd, onResize, onReplace, onClose }: { open: boolean; look: DockLook; widgets: readonly DockWidget[]; onAdd: (widget: DockWidget) => void; onResize: (kind: string, size: DockWidgetSize) => void; onReplace?: (widgets: DockWidget[]) => void; onClose: () => void }) {
  // A set replaces the widgets there are: a second click confirms that.
  const [asking, setAsking] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<DockWidgetCategory | null>(null);
  const [picked, setPicked] = useState<string>(DOCK_WIDGETS[0]!.kind);
  const [size, setSize] = useState<DockWidgetSize | null>(null);
  const [added, setAdded] = useState<string | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const shown = useMemo(() => findDockWidgets(query, category), [query, category]);
  const definition = DOCK_WIDGETS.find((w) => w.kind === picked) ?? DOCK_WIDGETS[0]!;
  const chosenSize = size && definition.sizes.includes(size) ? size : definition.defaultSize;
  const inDock = (kind: string) => widgets.filter((w) => w.kind === kind).length;

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    const focus = setTimeout(() => search.current?.focus(), 60);
    return () => {
      window.removeEventListener("keydown", onKey);
      clearTimeout(focus);
    };
  }, [open, onClose]);
  useEffect(() => {
    if (!added) return;
    const timer = setTimeout(() => setAdded(null), 1600);
    return () => clearTimeout(timer);
  }, [added]);

  const add = (target: DockWidgetDefinition, targetSize: DockWidgetSize) => {
    // Each widget once.
    if (inDock(target.kind)) return;
    onAdd(makeWidget(target.kind, targetSize));
    setAdded(target.kind);
  };
  const placed = widgets.find((w) => w.kind === definition.kind) ?? null;
  const placedSize = placed ? (definition.sizes.includes(placed.size) ? placed.size : definition.defaultSize) : null;
  const Card = definition.Card;

  return createPortal(
    <AnimatePresence>
      {open && (
        <motion.div className="fixed inset-0 z-[60] grid place-items-center bg-black/55 p-6 backdrop-blur-md" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onPointerDown={(event) => event.target === event.currentTarget && onClose()}>
          <motion.div
            role="dialog"
            aria-modal="true"
            aria-label="Widget-Galerie"
            className="flex h-[min(780px,92vh)] w-[min(1180px,96vw)] flex-col overflow-hidden rounded-[26px] border border-white/10 bg-[linear-gradient(180deg,rgb(24_27_34/0.97),rgb(13_15_19/0.98))] shadow-[0_40px_120px_rgb(0_0_0/0.6)]"
            initial={{ opacity: 0, scale: 0.96, y: 18 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.97, y: 10 }}
            transition={{ type: "spring", stiffness: 380, damping: 32 }}
          >
            <header className="flex items-center gap-4 border-b border-white/[0.07] px-6 py-4">
              <div className="min-w-0">
                <h2 className="text-[19px] font-semibold tracking-tight text-fg">Widget-Galerie</h2>
                <p className="text-[12.5px] text-fg-muted">
                  {DOCK_WIDGETS.length} Widgets für dein Dock, alle live – und es kommen noch mehr dazu.
                </p>
              </div>
              <label className="ml-auto flex h-10 w-[min(340px,40vw)] items-center gap-2 rounded-full border border-white/10 bg-white/[0.05] px-4 focus-within:border-[var(--color-accent)]">
                <Search size={15} className="text-fg-muted" aria-hidden />
                <input ref={search} value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Widget suchen …" aria-label="Widget suchen" className="min-w-0 flex-1 bg-transparent text-[13.5px] text-fg outline-none placeholder:text-fg-subtle" />
                {query && (
                  <button type="button" aria-label="Suche leeren" onClick={() => setQuery("")} className="text-fg-muted hover:text-fg">
                    <X size={14} />
                  </button>
                )}
              </label>
              <button type="button" aria-label="Galerie schließen" onClick={onClose} className="grid size-9 place-items-center rounded-full text-fg-muted transition-colors hover:bg-white/[0.08] hover:text-fg">
                <X size={18} />
              </button>
            </header>

            <div className="flex min-h-0 flex-1">
              <nav aria-label="Bereiche" className="flex w-[186px] shrink-0 flex-col gap-1 border-r border-white/[0.07] p-3">
                {[{ id: null, label: "Alle Widgets" } as const, ...DOCK_WIDGET_CATEGORIES].map((cat) => {
                  const count = cat.id ? DOCK_WIDGETS.filter((w) => w.category === cat.id).length : DOCK_WIDGETS.length;
                  const on = category === cat.id;
                  return (
                    <button
                      key={cat.label}
                      type="button"
                      aria-pressed={on}
                      onClick={() => setCategory(cat.id)}
                      className={cn("flex h-9 items-center justify-between rounded-[11px] px-3 text-left text-[13px] font-medium transition-colors", on ? "bg-white/[0.1] text-fg" : "text-fg-muted hover:bg-white/[0.05] hover:text-fg")}
                    >
                      {cat.label}
                      <span className="text-[11.5px] text-fg-subtle tabular-nums">{count}</span>
                    </button>
                  );
                })}
              </nav>

              <div className="min-w-0 flex-1 overflow-y-auto p-5">
                {onReplace && !query && category === null && (
                  <section aria-label="Widget-Sets" className="mb-5">
                    <p className="mb-2.5 flex items-center gap-1.5 text-[12px] font-semibold tracking-[0.06em] text-fg-subtle uppercase">
                      <WidgetsIcon size={14} className="text-accent-text" aria-hidden /> Sets – ein Klick, ein ganzes Dock
                    </p>
                    <div className="grid grid-cols-[repeat(auto-fill,minmax(250px,1fr))] gap-3">
                      {WIDGET_SETS.map((set) => {
                        const members = set.widgets.flatMap(([kind, size]) => {
                          const definition = DOCK_WIDGETS.find((w) => w.kind === kind);
                          return definition ? [{ definition, size: definition.sizes.includes(size) ? size : definition.defaultSize }] : [];
                        });
                        if (members.length === 0) return null;
                        const confirm = asking === set.id;
                        return (
                          <div key={set.id} className="flex flex-col gap-2.5 rounded-[18px] border border-white/[0.08] bg-[radial-gradient(120%_120%_at_0%_0%,color-mix(in_srgb,var(--color-accent)_14%,transparent),transparent_60%)] p-3.5">
                            <div className="flex items-start justify-between gap-2">
                              <span className="min-w-0">
                                <span className="block text-[14px] font-semibold text-fg">{set.name}</span>
                                <span className="block truncate text-[11.5px] text-fg-muted">{set.mood}</span>
                              </span>
                              <button
                                type="button"
                                onClick={() => {
                                  if (widgets.length > 0 && !confirm) {
                                    setAsking(set.id);
                                    return;
                                  }
                                  setAsking(null);
                                  onReplace(widgetsOfSet(set.id));
                                }}
                                onBlur={() => confirm && setAsking(null)}
                                className={cn("h-8 shrink-0 rounded-full px-3 text-[12px] font-semibold transition-colors", confirm ? "bg-[#e5484d] text-white" : "bg-[var(--color-accent)] text-[#0b0d14] hover:brightness-110")}
                              >
                                {confirm ? `${widgets.length} ersetzen?` : "Übernehmen"}
                              </button>
                            </div>
                            <Bare look={look} className="nova-dock-set-strip" icon={32}>
                              {members.map(({ definition, size }) => (
                                <WidgetPicture key={definition.kind} definition={definition} size={size} />
                              ))}
                            </Bare>
                          </div>
                        );
                      })}
                    </div>
                  </section>
                )}
                {shown.length === 0 ? (
                  <p className="pt-16 text-center text-[13.5px] text-fg-muted">Kein Widget passt zu „{query}“.</p>
                ) : (
                  <div className="grid grid-cols-[repeat(auto-fill,minmax(210px,1fr))] gap-3">
                    {shown.map((widget) => {
                      const count = inDock(widget.kind);
                      const on = widget.kind === definition.kind;
                      return (
                        <div
                          key={widget.kind}
                          role="button"
                          tabIndex={0}
                          aria-pressed={on}
                          onClick={() => {
                            setPicked(widget.kind);
                            setSize(null);
                          }}
                          onKeyDown={(event) => {
                            if (event.target !== event.currentTarget || (event.key !== "Enter" && event.key !== " ")) return;
                            event.preventDefault();
                            setPicked(widget.kind);
                            setSize(null);
                          }}
                          className={cn(
                            "group relative flex cursor-pointer flex-col overflow-hidden rounded-[18px] border transition-[border-color,transform,box-shadow] duration-200 ease-nova hover:-translate-y-0.5",
                            on ? "border-[var(--color-accent)] shadow-[0_0_0_1px_var(--color-accent),0_16px_40px_-18px_var(--color-accent)]" : "border-white/[0.08] hover:border-white/20",
                          )}
                        >
                          <div className="grid h-[104px] place-items-center bg-[radial-gradient(120%_120%_at_50%_0%,rgb(255_255_255/0.07),transparent_60%),linear-gradient(180deg,rgb(255_255_255/0.03),transparent)]">
                            <Bare look={look}>
                              <WidgetPicture definition={widget} />
                            </Bare>
                          </div>
                          <div className="flex items-start gap-2 border-t border-white/[0.06] px-3.5 py-3">
                            <div className="min-w-0 flex-1">
                              <p className="flex items-center gap-1.5 text-[13.5px] font-semibold text-fg">
                                {widget.name}
                                {widget.network && <Globe size={11} className="text-fg-subtle" aria-label="nutzt das Internet" />}
                                {NEW_KINDS.has(widget.kind) && count === 0 && <span className="rounded-full bg-[#ef4444] px-1.5 text-[9.5px] font-bold tracking-wide text-white uppercase">Neu</span>}
                              </p>
                              <p className="mt-0.5 line-clamp-2 text-[11.5px] leading-snug text-fg-muted">{widget.description}</p>
                            </div>
                            <button
                              type="button"
                              aria-label={count > 0 ? `${widget.name} ist schon im Dock` : `${widget.name} ins Dock`}
                              title={count > 0 ? "Schon im Dock" : "Ins Dock"}
                              disabled={count > 0}
                              onClick={(event) => {
                                event.stopPropagation();
                                add(widget, widget.defaultSize);
                              }}
                              className={cn("grid size-8 shrink-0 place-items-center rounded-full transition-colors", count > 0 ? "bg-[var(--color-accent)]/20 text-accent-text" : "bg-white/[0.07] text-fg hover:bg-[var(--color-accent)] hover:text-[#0b0d14]")}
                            >
                              {count > 0 ? <Check size={15} strokeWidth={3} /> : <Plus size={16} />}
                            </button>
                          </div>
                          {count > 0 && <span className="absolute top-2.5 right-2.5 rounded-full bg-[var(--color-accent)] px-2 py-0.5 text-[10.5px] font-semibold text-[#0b0d14]">im Dock</span>}
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>

              <aside aria-label={`${definition.name} ansehen`} className="flex w-[360px] shrink-0 flex-col gap-4 overflow-y-auto border-l border-white/[0.07] bg-white/[0.015] p-5">
                <div>
                  <p className="text-[11px] font-semibold tracking-[0.08em] text-fg-subtle uppercase">{DOCK_WIDGET_CATEGORIES.find((c) => c.id === definition.category)?.label}</p>
                  <h3 className="mt-1 text-[18px] font-semibold tracking-tight text-fg">{definition.name}</h3>
                  <p className="mt-1 text-[12.5px] leading-relaxed text-fg-muted">{definition.description}</p>
                </div>
                <div>
                  <p className="mb-2 text-[12px] font-medium text-fg-muted">In der Leiste</p>
                  <div className="flex flex-wrap items-end gap-3">
                    {definition.sizes.map((s) => (
                      <button
                        key={s}
                        type="button"
                        aria-pressed={s === chosenSize}
                        onClick={() => setSize(s)}
                        className={cn("flex flex-col items-center gap-1.5 rounded-[14px] border p-2.5 transition-colors", s === chosenSize ? "border-[var(--color-accent)] bg-white/[0.05]" : "border-white/[0.07] hover:border-white/20")}
                      >
                        <Bare look={look}>
                          <WidgetPicture definition={definition} size={s} />
                        </Bare>
                        <span className="text-[11px] font-medium text-fg-muted">{SIZE_LABEL[s]}</span>
                      </button>
                    ))}
                  </div>
                </div>
                {Card && (
                  <div>
                    <p className="mb-2 text-[12px] font-medium text-fg-muted">Ein Klick öffnet die Karte – probier sie aus:</p>
                    <Bare look={look} className="nova-dock-gallery-card">
                      <div className="nova-dock-card nova-dock-card-static" data-kind={definition.kind} style={{ width: definition.cardWidth ?? 300 }}>
                        <Card
                          widget={{ id: `preview-${definition.kind}`, kind: definition.kind, size: chosenSize, zone: "tail", index: 0, config: {} }}
                          config={definition.defaults}
                          setConfig={() => {}}
                          size={chosenSize}
                          vertical={false}
                          preview
                          keyboard={() => {}}
                          closeCard={() => {}}
                        />
                      </div>
                    </Bare>
                  </div>
                )}
                {placed ? (
                  <button
                    type="button"
                    disabled={placedSize === chosenSize}
                    onClick={() => onResize(definition.kind, chosenSize)}
                    className="mt-auto flex h-11 items-center justify-center gap-2 rounded-full border border-[var(--color-accent)]/50 text-[14px] font-semibold text-fg transition-colors enabled:hover:bg-white/[0.06] disabled:opacity-70"
                  >
                    <Check size={16} strokeWidth={3} className="text-accent-text" />
                    {placedSize === chosenSize ? `Im Dock (${SIZE_LABEL[chosenSize]})` : `Im Dock – auf ${SIZE_LABEL[chosenSize]} ändern`}
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => add(definition, chosenSize)}
                    className="mt-auto flex h-11 items-center justify-center gap-2 rounded-full bg-[var(--color-accent)] text-[14px] font-semibold text-[#0b0d14] transition-[filter,transform] hover:brightness-110 active:scale-[0.98]"
                  >
                    <Plus size={16} strokeWidth={2.5} />
                    {`${SIZE_LABEL[chosenSize]} ins Dock`}
                  </button>
                )}
              </aside>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>,
    document.body,
  );
}
