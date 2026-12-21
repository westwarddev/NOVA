import { Check, ChevronDown, LayoutTemplate } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type KeyboardEvent, useEffect, useId, useRef, useState } from "react";
import { useSpot } from "@/app/spot";
import { cn } from "@/lib/cn";
import { useChooseDesign, useStartDesign } from "./design";
import { DesignThumb } from "./DesignThumb";
import { START_DESIGNS, type StartDesignId } from "./model";

/** Cards per row: the up and down keys move by it. */
const COLUMNS = 3;

/** Where an arrow key leads from card `index` of `count`; null for keys that don't move. Sideways goes round, up and down stay in their column. */
export function nextCard(key: string, index: number, count: number): number | null {
  if (count === 0) return null;
  const row = { ArrowUp: -COLUMNS, ArrowDown: COLUMNS }[key];
  if (row !== undefined) {
    const next = index + row;
    if (next >= 0 && next < count) return next;
    // Round to the column's other end.
    const column = index % COLUMNS;
    return row < 0 ? column + COLUMNS * Math.floor((count - 1 - column) / COLUMNS) : column;
  }
  if (key === "ArrowRight") return (index + 1) % count;
  if (key === "ArrowLeft") return (index - 1 + count) % count;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return null;
}

/**
 * Every Start design as a card with a small picture, one of them chosen: on Start and in
 * Settings. One stop for the Tab key; the arrow keys choose, as in any radio group.
 */
export function DesignChoices({ label, autoFocus = false, onPick }: { label: string; autoFocus?: boolean; /** A card was clicked (or Enter pressed on it), not just passed with the arrow keys. */ onPick?: () => void }) {
  const design = useStartDesign((s) => s.design);
  const choose = useChooseDesign();
  const group = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (autoFocus) group.current?.querySelector<HTMLElement>("[aria-checked=true]")?.focus({ preventScroll: true });
  }, [autoFocus]);

  const onKeyDown = (event: KeyboardEvent, index: number) => {
    const next = nextCard(event.key, index, START_DESIGNS.length);
    if (next === null || event.ctrlKey || event.altKey || event.metaKey) return;
    event.preventDefault();
    choose(START_DESIGNS[next]!.id);
    group.current?.querySelectorAll<HTMLElement>("[role=radio]")[next]?.focus();
  };

  return (
    <div ref={group} role="radiogroup" aria-label={label} className="grid grid-cols-3 gap-2.5">
      {START_DESIGNS.map((option, index) => (
        <DesignCard
          key={option.id}
          option={option}
          selected={option.id === design}
          onChoose={() => {
            choose(option.id);
            onPick?.();
          }}
          onKeyDown={(event) => onKeyDown(event, index)}
        />
      ))}
    </div>
  );
}

function DesignCard({ option, selected, onChoose, onKeyDown }: { option: { id: StartDesignId; label: string; hint: string }; selected: boolean; onChoose: () => void; onKeyDown: (event: KeyboardEvent) => void }) {
  const hintId = useId();
  return (
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      aria-label={option.label}
      aria-describedby={hintId}
      tabIndex={selected ? 0 : -1}
      onClick={onChoose}
      onKeyDown={onKeyDown}
      className={cn(
        "group min-w-0 rounded-[16px] border p-1.5 text-left transition-[border-color,background-color,transform] duration-200 ease-nova active:scale-[0.985]",
        selected ? "border-accent bg-accent/[0.1] shadow-[inset_0_0_0_0.5px_var(--color-accent)]" : "border-line bg-white/[0.02] hover:border-line-strong hover:bg-white/[0.06]",
      )}
    >
      <span className="block aspect-[16/10] overflow-hidden rounded-[11px] shadow-[inset_0_0_0_1px_rgb(255_255_255/0.08)]">
        <DesignThumb design={option.id} className="transition-transform duration-500 ease-nova group-hover:scale-[1.04]" />
      </span>
      <span className="flex items-center gap-1.5 px-1.5 pt-2 pb-1">
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[12.5px] font-medium text-fg">{option.label}</span>
          <span id={hintId} className="block truncate text-[11.5px] text-fg-subtle">
            {option.hint}
          </span>
        </span>
        {selected && (
          <span className="flex size-4 shrink-0 items-center justify-center rounded-full bg-accent text-on-accent">
            <Check size={10} strokeWidth={3} aria-hidden />
          </span>
        )}
      </span>
    </button>
  );
}

/**
 * The one button on Start that changes its design. It opens the designs as cards: a click
 * takes one and closes, the arrow keys try one after the other with the page behind changing.
 */
export function DesignPicker({ className }: { className?: string }) {
  const current = useStartDesign((s) => START_DESIGNS.find((option) => option.id === s.design)!);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const panelId = useId();

  // "Startseite: Design wählen" in the command palette and the dock's search.
  useSpot("home", (part) => {
    if (part === "design") setOpen(true);
  });

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (!box.current?.contains(event.target as Node)) setOpen(false);
    };
    window.addEventListener("pointerdown", onPointerDown);
    return () => window.removeEventListener("pointerdown", onPointerDown);
  }, [open]);

  const close = () => {
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  };

  return (
    <div
      ref={box}
      className={cn("relative", className)}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !open) return;
        event.preventDefault();
        close();
      }}
      // Tab leads on to the page: the cards don't stay open behind.
      onBlur={(event) => {
        if (event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setOpen(false);
      }}
    >
      <button
        ref={trigger}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        aria-label={`Design der Startseite: ${current.label}`}
        onClick={() => setOpen((now) => !now)}
        className="glass flex h-9 items-center gap-2 rounded-full pr-3 pl-3.5 text-[12.5px] font-medium text-fg-muted transition-colors hover:text-fg aria-expanded:text-fg"
      >
        <LayoutTemplate size={14} className="text-accent-text" aria-hidden />
        Design
        {/* As wide as the longest name: the button keeps its size, too. */}
        <span className="min-w-[58px] text-left text-fg">{current.label}</span>
        <ChevronDown size={14} className={cn("transition-transform duration-200", open && "rotate-180")} aria-hidden />
      </button>
      <AnimatePresence>
        {open && (
          <motion.div
            id={panelId}
            role="dialog"
            aria-label="Design der Startseite"
            initial={{ opacity: 0, y: -6, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -6, scale: 0.98 }}
            transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
            className="glass-strong absolute top-full right-0 z-40 mt-2 w-[580px] max-w-[calc(100vw-110px)] origin-top-right rounded-[24px] p-3 shadow-[0_30px_80px_-24px_rgb(0_0_0/0.8)]"
          >
            <p className="px-1.5 pt-0.5 pb-2.5 text-[13px] font-semibold text-fg">Wie soll deine Startseite aussehen?</p>
            <DesignChoices label="Design der Startseite" autoFocus onPick={close} />
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
