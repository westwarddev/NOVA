import type { ReactNode } from "react";
import { cn } from "@/lib/cn";
import type { Person } from "./api";
import { hueOf, initials } from "./words";

export const HEADING = "text-[11px] font-semibold tracking-[0.16em] text-fg-subtle uppercase";
export const FIELD =
  "h-10 w-full rounded-[12px] border border-line bg-white/[0.04] px-3.5 text-[13.5px] text-fg outline-none transition-colors select-text placeholder:text-fg-subtle hover:border-line-strong focus:border-accent/60 aria-invalid:border-danger/60";

/** Who it is, as two letters in a colour of their own. Pictures would have to be fetched from somewhere. */
export function Face({ person, size = 36, quiet }: { person: Person; size?: number; quiet?: boolean }) {
  const hue = hueOf(person);
  return (
    <span
      aria-hidden
      className={cn("grid shrink-0 place-items-center rounded-full font-semibold tracking-[0.01em] transition-opacity", quiet && "opacity-70")}
      style={{
        width: size,
        height: size,
        fontSize: size * 0.36,
        color: `oklch(0.9 0.06 ${hue})`,
        backgroundImage: `linear-gradient(160deg, oklch(0.52 0.1 ${hue} / 0.75), oklch(0.38 0.09 ${hue} / 0.75))`,
        boxShadow: "inset 0 1px 0 rgb(255 255 255 / 0.18)",
      }}
    >
      {initials(person)}
    </span>
  );
}

/** A label above its field. */
export function Labelled({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1.5 block text-[12.5px] font-medium text-fg">{label}</span>
      {children}
      {hint && <span className="mt-1.5 block text-[12px] leading-relaxed text-fg-subtle">{hint}</span>}
    </label>
  );
}
