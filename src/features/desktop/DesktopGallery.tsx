import { Check, Globe, Plus, Search, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { boxOf, DESKTOP_CATEGORIES, type DesktopCategory, type DesktopKind, findDesktopKinds } from "./catalog";
import { type DesktopDress, WidgetPicture } from "./DesktopWidgetView";
import type { DesktopWidget } from "./types";
import type { Wall } from "./wallpaper";
import "./gallery.css";

/** A picture's room in the gallery (px). */
const CELL = { w: 232, h: 148 } as const;

interface DesktopGalleryProps {
  dress: DesktopDress;
  wall: Wall | null;
  /** The kinds that are on this display already. */
  placed: readonly string[];
  /** Puts one there; says whether there was room for it. */
  onAdd: (kind: string) => boolean;
  onClose: () => void;
}

/** Everything that can stand on the desktop, live and small, to be put there with a click. */
export function DesktopGallery({ dress, wall, placed, onAdd, onClose }: DesktopGalleryProps) {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<DesktopCategory | null>("wall");
  const [full, setFull] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  // Searching looks through everything, whatever part was open.
  const shown = useMemo(() => findDesktopKinds(query, query.trim() ? null : category), [query, category]);
  useEffect(() => search.current?.focus(), []);
  return (
    <div
      className="nd-gallery"
      role="dialog"
      aria-label="Widgets für den Desktop"
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.stopPropagation();
        onClose();
      }}
    >
      <header>
        <label>
          <Search size={15} aria-hidden />
          <input ref={search} value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Widget suchen …" aria-label="Widget suchen" />
        </label>
        <button type="button" className="nd-round" aria-label="Galerie schließen" onClick={onClose}>
          <X size={17} />
        </button>
      </header>
      <div className="nd-tabs" role="radiogroup" aria-label="Bereiche">
        {[...DESKTOP_CATEGORIES, { id: null, label: "Alle" } as const].map((part) => {
          const on = !query.trim() && category === part.id;
          return (
            <button
              key={part.label}
              type="button"
              role="radio"
              aria-checked={on}
              tabIndex={on || (query.trim() && part.id === "wall") ? 0 : -1}
              onClick={() => {
                setQuery("");
                setCategory(part.id);
              }}
            >
              {part.label}
            </button>
          );
        })}
      </div>
      {full && (
        <p className="nd-note" role="status">
          Dafür ist hier kein Platz mehr. Nimm etwas weg oder mach ein Widget kleiner.
        </p>
      )}
      {shown.length === 0 ? (
        <p className="nd-empty">Kein Widget passt zu „{query}“.</p>
      ) : (
        <ul className="nd-cells">
          {shown.map((kind) => {
            // The dock's widgets once each, the desktop's own as often as one likes.
            const there = placed.includes(kind.kind);
            const done = there && kind.card !== null;
            return (
              <li key={kind.kind} data-there={there || undefined}>
                <GalleryPicture kind={kind} dress={dress} wall={wall} />
                <div className="nd-cell-text">
                  <b>
                    {kind.name}
                    {kind.card?.network && <Globe size={11} aria-label="nutzt das Internet" />}
                  </b>
                  <span>{kind.description}</span>
                </div>
                <button type="button" className="nd-round" data-add disabled={done} aria-label={done ? `${kind.name} liegt schon auf dem Desktop` : `${kind.name} auf den Desktop`} title={done ? "Liegt schon da" : "Auf den Desktop"} onClick={() => setFull(!onAdd(kind.kind))}>
                  {done ? <Check size={15} strokeWidth={3} /> : <Plus size={16} />}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

/** A widget as it would look, as large as fits; drawn once it comes into view. */
function GalleryPicture({ kind, dress, wall }: { kind: DesktopKind; dress: DesktopDress; wall: Wall | null }) {
  const cell = useRef<HTMLDivElement>(null);
  const [seen, setSeen] = useState(typeof IntersectionObserver === "undefined");
  useEffect(() => {
    const element = cell.current;
    if (seen || !element) return;
    const observer = new IntersectionObserver((entries) => entries.some((entry) => entry.isIntersecting) && setSeen(true), { rootMargin: "160px" });
    observer.observe(element);
    return () => observer.disconnect();
  }, [seen]);
  const box = boxOf({ kind: kind.kind, size: "m", config: {} });
  const widget: DesktopWidget = { id: `gallery-${kind.kind}`, kind: kind.kind, style: kind.defaultStyle, size: "m", x: 0, y: 0, w: box.w, h: box.h, config: {} };
  const zoom = kind.wall ? Math.min((CELL.w - 28) / box.w, (CELL.h - 24) / box.h) : Math.min(0.62, (CELL.w - 28) / box.w);
  return (
    <div ref={cell} className="nd-cell-picture" data-card={kind.card ? "" : undefined} inert aria-hidden>
      {seen && (
        <div style={{ zoom }}>
          <WidgetPicture widget={widget} dress={dress} wall={kind.defaultStyle === "bare" ? null : wall} width={box.w} height={kind.wall ? box.h : undefined} />
        </div>
      )}
    </div>
  );
}
