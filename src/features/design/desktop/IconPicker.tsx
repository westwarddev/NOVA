import { Check, ShieldCheck } from "lucide-react";
import { Switch } from "@/components/ui/Switch";
import { cn } from "@/lib/cn";
import type { DeskIcon, Pictures } from "./icons";

interface IconPickerProps {
  items: readonly DeskIcon[];
  skipped: readonly string[];
  shared: boolean;
  before: Pictures;
  after: Pictures;
  onSkipped: (skipped: string[]) => void;
  onShared: (shared: boolean) => void;
}

/** Which icons get a tile: all of them, unless one is tapped. */
export function IconPicker({ items, skipped, shared, before, after, onSkipped, onShared }: IconPickerProps) {
  const off = new Set(skipped);
  const own = items.filter((item) => item.kind === "own" || item.kind === "system");
  const everybodys = items.filter((item) => item.kind === "shared");
  const toggle = (id: string) => onSkipped(off.has(id) ? skipped.filter((other) => other !== id) : [...skipped, id]);
  const all = own.every((item) => !off.has(item.id));
  const grid = (icons: readonly DeskIcon[], label: string, disabled = false) => (
    <ul aria-label={label} className="grid grid-cols-5 gap-x-1 gap-y-1.5">
      {icons.map((item) => {
        const on = !disabled && !off.has(item.id);
        const url = on ? (after[item.id] ?? before[item.id]) : before[item.id];
        return (
          <li key={item.id} className="min-w-0">
            <button
              type="button"
              aria-pressed={on}
              aria-label={item.name}
              title={item.name}
              disabled={disabled}
              onClick={() => toggle(item.id)}
              className={cn("group relative flex w-full flex-col items-center gap-1 rounded-[12px] px-0.5 pt-2 pb-1.5 transition-[background-color,opacity] hover:bg-white/[0.06]", !on && "opacity-50 hover:opacity-80", disabled && "pointer-events-none")}
            >
              <span className="relative size-9">
                {url ? <img src={url} alt="" draggable={false} className={cn("size-full transition-[filter] duration-200", !on && "grayscale-[0.4]")} /> : <span className="block size-full rounded-[9px] bg-white/10" />}
                {on && (
                  <span className="absolute -right-1.5 -bottom-1 grid size-3.5 place-items-center rounded-full bg-accent text-on-accent shadow-[0_0_0_2px_#151a28]">
                    <Check size={9} strokeWidth={3.5} aria-hidden />
                  </span>
                )}
              </span>
              <span aria-hidden className="w-full truncate text-center text-[10.5px] text-fg-muted">
                {item.name}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
  return (
    <div className="space-y-3">
      <div className="flex items-baseline justify-between gap-3">
        <p className="text-[12px] text-fg-muted">Tipp ein Icon an, das bleiben soll, wie es ist.</p>
        <button type="button" onClick={() => onSkipped(all ? [...new Set([...skipped, ...own.map((item) => item.id)])] : skipped.filter((id) => !own.some((item) => item.id === id)))} className="shrink-0 text-[12px] font-medium text-accent-text hover:underline">
          {all ? "Keins" : "Alle"}
        </button>
      </div>
      {own.length > 0 && grid(own, "Deine Icons")}
      {everybodys.length > 0 && (
        <div className="rounded-[14px] border border-line bg-white/[0.02] p-3">
          <div className="flex items-center gap-3">
            <ShieldCheck size={16} strokeWidth={1.9} aria-hidden className="shrink-0 text-fg-muted" />
            <div className="min-w-0 flex-1">
              <p className="text-[12.5px] font-medium text-fg">Icons für alle Konten</p>
              <p className="text-[11.5px] leading-snug text-fg-muted">{everybodys.length === 1 ? "Dieses braucht" : `Diese ${everybodys.length} brauchen`} Administratorrechte. Windows fragt dich einmal.</p>
            </div>
            <Switch label="Auch die Icons für alle Konten anpassen" checked={shared} onChange={onShared} />
          </div>
          <div className="mt-2.5">{grid(everybodys, "Icons für alle Konten", !shared)}</div>
        </div>
      )}
    </div>
  );
}
