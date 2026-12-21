import { Check, Plus, Trash2 } from "lucide-react";
import { type FormEvent, useRef, useState } from "react";
import { DESIGN_PRESETS, type NovaDesign, sameDesign, wearDesign } from "@/design/design";
import type { DockApp } from "@/features/dock/types";
import type { IslandPrefs } from "@/features/island/types";
import { cn } from "@/lib/cn";
import { DesignStage } from "./DesignStage";
import { useMyDesigns } from "./myDesigns";

interface PresetStripProps {
  design: NovaDesign;
  islandBase: IslandPrefs;
  wallpaper: string | null;
  /** Hovering a design shows it on the stage for as long as the pointer stays. */
  onPeek: (design: NovaDesign | null, name?: string) => void;
  /** A design was put on; `id` is the preset's or the own design's. */
  onApply: (design: NovaDesign, id: string) => void;
  /** The design this one started from: shown as "angepasst" while it differs. */
  base?: string | null;
}

/** How long the pointer rests on a design before the stage shows it (ms). */
const PEEK_AFTER = 140;

/**
 * Designs to start from and the user's own: hover to see one on the stage, click to put
 * it on. The current one is marked; the current design can be kept under a name.
 */
export function PresetStrip({ design, islandBase, wallpaper, apps, onPeek, onApply, base = null }: PresetStripProps & { apps?: readonly DockApp[] }) {
  const mine = useMyDesigns((s) => s.designs);
  const save = useMyDesigns((s) => s.save);
  const remove = useMyDesigns((s) => s.remove);
  const [naming, setNaming] = useState(false);
  const [name, setName] = useState("");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const peek = (next: NovaDesign | null, label?: string) => {
    if (timer.current) clearTimeout(timer.current);
    if (next === null) onPeek(null);
    else timer.current = setTimeout(() => onPeek(next, label), PEEK_AFTER);
  };
  const keep = (event: FormEvent) => {
    event.preventDefault();
    save(name, design);
    setName("");
    setNaming(false);
  };
  // Each as it would be put on: its look, the dock where and as the user has it.
  const items = [...DESIGN_PRESETS.map((p) => ({ id: p.id, name: p.name, mood: p.mood, design: wearDesign(design, p.design), own: false })), ...mine.map((m) => ({ id: m.id, name: m.name, mood: "Dein Design", design: wearDesign(design, m.design), own: true }))];

  return (
    <div className="-mx-1 flex snap-x gap-3 overflow-x-auto px-1 pt-1 pb-3 [mask-image:linear-gradient(90deg,#000_calc(100%-48px),transparent)]" onPointerLeave={() => peek(null)}>
      {items.map((item) => {
        const current = sameDesign(item.design, design);
        return (
          <div key={item.id} className="group/preset relative w-[188px] shrink-0 snap-start">
            {/* The picture and the name, with the card's button laid over them: a stage holds buttons of its own. */}
            <div
              className={cn(
                "flex w-full flex-col overflow-hidden rounded-[16px] border transition-[border-color,transform,box-shadow] duration-300 ease-nova group-hover/preset:-translate-y-0.5 group-active/preset:scale-[0.98]",
                current ? "border-accent shadow-[0_0_0_1px_var(--color-accent),0_14px_32px_-16px_var(--color-accent)]" : "border-line group-hover/preset:border-line-strong",
              )}
            >
              <DesignStage design={item.design} islandBase={islandBase} wallpaper={wallpaper} apps={apps} thumbnail />
              <span className="flex items-center gap-2 bg-white/[0.03] px-3 py-2">
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[13px] font-semibold text-fg">{item.name}</span>
                  <span className="block truncate text-[11.5px] text-fg-muted">{!current && base === item.id ? "Angepasst" : item.mood}</span>
                </span>
                {current && (
                  <span className="grid size-5 shrink-0 place-items-center rounded-full bg-accent text-on-accent">
                    <Check size={12} strokeWidth={3} aria-hidden />
                  </span>
                )}
              </span>
            </div>
            <button
              type="button"
              aria-pressed={current}
              aria-label={`Design ${item.name}${current ? ", aktiv" : ""}`}
              onPointerEnter={() => peek(item.design, item.name)}
              onFocus={() => peek(item.design, item.name)}
              onBlur={() => peek(null)}
              onClick={() => {
                peek(null);
                onApply(item.design, item.id);
              }}
              className="absolute inset-0 rounded-[16px] outline-none focus-visible:ring-2 focus-visible:ring-accent"
            >
              <span className="sr-only">{!current && base === item.id ? "Angepasst" : item.mood}</span>
            </button>
            {item.own && (
              <button
                type="button"
                aria-label={`${item.name} löschen`}
                onClick={() => remove(item.id)}
                className="absolute top-2 right-2 grid size-7 place-items-center rounded-full bg-black/60 text-white/80 opacity-0 backdrop-blur-md transition-opacity group-hover/preset:opacity-100 hover:text-danger focus-visible:opacity-100"
              >
                <Trash2 size={13} aria-hidden />
              </button>
            )}
          </div>
        );
      })}
      <div className="flex w-[188px] shrink-0 snap-start">
        {naming ? (
          <form onSubmit={keep} className="flex w-full flex-col justify-center gap-2 rounded-[16px] border border-dashed border-line-strong p-3">
            <label className="text-[12px] text-fg-muted" htmlFor="design-name">
              Wie soll es heißen?
            </label>
            <input
              id="design-name"
              autoFocus
              value={name}
              maxLength={40}
              onChange={(event) => setName(event.target.value)}
              onKeyDown={(event) => event.key === "Escape" && setNaming(false)}
              placeholder="Mein Design"
              className="h-8 rounded-[10px] border border-line bg-white/[0.04] px-2.5 text-[13px] text-fg outline-none focus:border-accent"
            />
            <button type="submit" className="h-8 rounded-[10px] bg-accent text-[12.5px] font-semibold text-on-accent transition-transform active:scale-[0.97]">
              Speichern
            </button>
          </form>
        ) : (
          <button
            type="button"
            onClick={() => setNaming(true)}
            className="flex w-full flex-col items-center justify-center gap-2 rounded-[16px] border border-dashed border-line text-[12.5px] font-medium text-fg-muted transition-colors hover:border-line-strong hover:text-fg"
          >
            <span className="grid size-9 place-items-center rounded-full bg-white/[0.06]">
              <Plus size={16} aria-hidden />
            </span>
            Als eigenes Design speichern
          </button>
        )}
      </div>
    </div>
  );
}
