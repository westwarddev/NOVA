import { motion } from "motion/react";
import { type KeyboardEvent, useId, useRef } from "react";
import { cn } from "@/lib/cn";

interface Option<T extends string | number> {
  value: T;
  label: string;
  /** Shown, but not to choose: clicks and arrow keys pass it by. */
  disabled?: boolean;
  /** Choosing it asks something first: arrow keys only go to it, Enter or Space (or a click) choose it. */
  asks?: boolean;
}

interface SegmentedControlProps<T extends string | number> {
  value: T;
  options: readonly Option<T>[];
  onChange: (value: T) => void;
  label: string;
}

/** Which option a key leads to from `at`: arrows go round, Home and End to the ends, disabled ones are skipped. */
function optionByKey(key: string, at: number, options: readonly { disabled?: boolean }[]): number | null {
  const open = options.flatMap((option, index) => (option.disabled ? [] : [index]));
  if (open.length === 0) return null;
  if (key === "Home") return open[0]!;
  if (key === "End") return open.at(-1)!;
  if (key === "ArrowRight" || key === "ArrowDown") return open.find((index) => index > at) ?? open[0]!;
  if (key === "ArrowLeft" || key === "ArrowUp") return open.findLast((index) => index < at) ?? open.at(-1)!;
  return null;
}

/** A few short options side by side, one of them chosen. One tab stop; arrow keys move the choice, as in any radio group. */
export function SegmentedControl<T extends string | number>({ value, options, onChange, label }: SegmentedControlProps<T>) {
  const indicatorId = useId();
  const group = useRef<HTMLDivElement>(null);
  // Tab leads to the chosen option, or to the first one to choose while none is.
  const chosen = options.findIndex((option) => option.value === value && !option.disabled);
  const tabStop = chosen === -1 ? options.findIndex((option) => !option.disabled) : chosen;

  const onKeyDown = (event: KeyboardEvent, at: number) => {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    const next = optionByKey(event.key, at, options);
    if (next === null) return;
    event.preventDefault();
    if (next === at) return;
    if (!options[next]!.asks) onChange(options[next]!.value);
    group.current?.querySelectorAll<HTMLElement>("[role=radio]")[next]?.focus();
  };

  return (
    <div ref={group} role="radiogroup" aria-label={label} className="inline-flex rounded-full border border-white/[0.08] bg-black/25 p-1 shadow-[inset_0_1px_2px_rgb(0_0_0/0.25)]">
      {options.map((option, index) => {
        const selected = option.value === value;
        return (
          <button
            key={String(option.value)}
            type="button"
            role="radio"
            aria-checked={selected}
            aria-haspopup={option.asks ? "dialog" : undefined}
            disabled={option.disabled}
            tabIndex={index === tabStop ? 0 : -1}
            onClick={() => onChange(option.value)}
            onKeyDown={(event) => onKeyDown(event, index)}
            className={cn(
              "relative h-7 rounded-full px-3 text-[13px] font-medium transition-colors duration-200",
              selected ? "text-fg" : "text-fg-muted",
              option.disabled ? "opacity-45" : !selected && "hover:text-fg",
            )}
          >
            {selected && (
              <motion.span
                layoutId={indicatorId}
                className="glass-pill absolute inset-0 rounded-full"
                transition={{ type: "spring", stiffness: 500, damping: 38 }}
              />
            )}
            <span className="relative">{option.label}</span>
          </button>
        );
      })}
    </div>
  );
}
