import { Check, Search } from "lucide-react";
import { type PointerEvent, useEffect, useState } from "react";
import type { DockWidget } from "../types";
import { findDockWidgets, NEW_KINDS } from "./registry";
import { DOCK_WIDGET_CATEGORIES, type DockWidgetCategory, type DockWidgetDefinition } from "./types";

/** A widget drawn as a picture: live, but nothing it does is kept (the gallery, the drawer, a drag). */
export function WidgetPicture({ definition, size = definition.defaultSize, vertical = false }: { definition: DockWidgetDefinition; size?: DockWidget["size"]; vertical?: boolean }) {
  const widget: DockWidget = { id: `preview-${definition.kind}`, kind: definition.kind, size, zone: "tail", index: 0, config: {} };
  const Tile = definition.Tile;
  return (
    <span className="nova-dock-widget" data-size={vertical ? "s" : size} data-picture>
      <Tile widget={widget} config={definition.defaults} setConfig={() => {}} size={vertical ? "s" : size} vertical={vertical} preview keyboard={() => {}} closeCard={() => {}} />
    </span>
  );
}

/**
 * The dock's edit mode: a drawer out of the bar with every widget, live. A click puts one at the
 * end of the bar; dragged, it goes where it is dropped.
 */
export function WidgetDrawer({
  taken,
  onAdd,
  onGrab,
  onMove,
  onDrop,
  onCancel,
  onDone,
  onTyping,
}: {
  /** Kinds already in the bar: each widget comes once. */
  taken: ReadonlySet<string>;
  onAdd: (kind: string) => void;
  onGrab: (kind: string, event: PointerEvent<HTMLElement>) => void;
  onMove: (event: PointerEvent<HTMLElement>) => void;
  onDrop: () => void;
  onCancel: () => void;
  onDone: () => void;
  /** The search field takes the keyboard (the dock asks for it). */
  onTyping?: (on: boolean) => void;
}) {
  const [category, setCategory] = useState<DockWidgetCategory | null>(null);
  const [query, setQuery] = useState("");
  const shown = findDockWidgets(query, category);
  useEffect(() => () => onTyping?.(false), [onTyping]);
  return (
    <div className="nova-dock-drawer" role="dialog" aria-label="Widgets hinzufügen">
      <div className="nova-dock-drawer-head">
        <b>Widgets</b>
        <label className="nova-dock-drawer-search">
          <Search size={13} aria-hidden />
          <input value={query} placeholder="Widget suchen …" aria-label="Widget suchen" onPointerDown={() => onTyping?.(true)} onFocus={() => onTyping?.(true)} onChange={(event) => setQuery(event.target.value)} spellCheck={false} />
        </label>
        <span className="nova-dock-drawer-hint">Klicken oder in die Leiste ziehen</span>
        <button type="button" className="nova-dock-drawer-done" onClick={onDone}>
          <Check size={13} strokeWidth={3} /> Fertig
        </button>
      </div>
      <div className="nova-dock-drawer-cats" role="tablist" aria-label="Bereiche">
        <button type="button" role="tab" aria-selected={category === null} onClick={() => setCategory(null)}>
          Alle
        </button>
        {DOCK_WIDGET_CATEGORIES.map((cat) => (
          <button key={cat.id} type="button" role="tab" aria-selected={category === cat.id} onClick={() => setCategory(cat.id)}>
            {cat.label}
          </button>
        ))}
      </div>
      <div className="nova-dock-drawer-grid">
        {shown.map((definition) => (
          <button
            key={definition.kind}
            type="button"
            className="nova-dock-drawer-item"
            data-taken={taken.has(definition.kind) || undefined}
            aria-disabled={taken.has(definition.kind) || undefined}
            title={taken.has(definition.kind) ? `${definition.name} ist schon im Dock` : definition.description}
            onPointerDown={(event) => !taken.has(definition.kind) && onGrab(definition.kind, event)}
            onPointerMove={onMove}
            onPointerUp={onDrop}
            onPointerCancel={onCancel}
            onKeyDown={(event) => (event.key === "Enter" || event.key === " ") && !taken.has(definition.kind) && onAdd(definition.kind)}
          >
            <span className="nova-dock-drawer-picture">
              <WidgetPicture definition={definition} />
            </span>
            <span className="nova-dock-drawer-name">{definition.name}</span>
            {NEW_KINDS.has(definition.kind) && !taken.has(definition.kind) && <span className="nova-dock-drawer-new">Neu</span>}
            {taken.has(definition.kind) && (
              <span className="nova-dock-drawer-taken">
                <Check size={10} strokeWidth={3.4} /> im Dock
              </span>
            )}
          </button>
        ))}
      </div>
    </div>
  );
}
