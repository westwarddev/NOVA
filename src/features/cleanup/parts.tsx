import { AppWindow, ArrowLeft, CircleAlert, File, FileArchive, FileCode, FileImage, FileMusic, FileSpreadsheet, FileText, FileVideoCamera, Folder, Layers, type LucideIcon, MonitorOff, RotateCcw } from "lucide-react";
import { motion } from "motion/react";
import { type ReactNode, useEffect, useRef } from "react";
import { Button } from "@/components/ui/Button";
import { cn } from "@/lib/cn";
import { NativeUnavailableError } from "@/lib/native";
import { count, type LeftOver, type TidyPart, usePreview } from "./api";

export const HEADING = "text-[11px] font-semibold tracking-[0.16em] text-fg-subtle uppercase";

export const VIEWS = ["overview", "leftovers", "duplicates", "desktop", "space", "startup", "downloads", "regular"] as const;
export type View = (typeof VIEWS)[number];

/** One part of Aufräumen on its own: the way back, what it is, and its content. */
export function Detail({ title, description, actions, onBack, children }: { title: string; description: string; actions?: ReactNode; onBack: () => void; children: ReactNode }) {
  const heading = useRef<HTMLHeadingElement>(null);
  // The row that was clicked is gone: keyboard and screen reader go on at the new heading.
  useEffect(() => {
    heading.current?.closest("main")?.scrollTo?.({ top: 0 });
    heading.current?.focus({ preventScroll: true });
  }, []);
  return (
    <motion.div initial={{ opacity: 0, x: 14 }} animate={{ opacity: 1, x: 0 }} transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }}>
      <Button size="sm" variant="ghost" icon={<ArrowLeft size={14} aria-hidden />} onClick={onBack} className="-ml-3 mb-2">
        Aufräumen
      </Button>
      <div className="mb-6 flex items-end justify-between gap-6">
        <div className="min-w-0">
          <h1 ref={heading} tabIndex={-1} className="text-[26px] leading-tight font-semibold tracking-[-0.015em] text-fg outline-none">
            {title}
          </h1>
          <p className="mt-1 max-w-[720px] text-[13px] leading-relaxed text-fg-muted">{description}</p>
        </div>
        {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
      </div>
      {children}
    </motion.div>
  );
}

const KINDS: Record<string, LucideIcon> = {
  folder: Folder,
  rest: Layers,
  image: FileImage,
  video: FileVideoCamera,
  audio: FileMusic,
  archive: FileArchive,
  spreadsheet: FileSpreadsheet,
  code: FileCode,
  program: AppWindow,
  pdf: FileText,
  document: FileText,
  presentation: FileText,
};

export function KindIcon({ kind, size = 16, className }: { kind: string; size?: number; className?: string }) {
  const Icon = KINDS[kind] ?? File;
  return <Icon size={size} strokeWidth={1.7} aria-hidden className={className} />;
}

/** A file's picture, or the icon of its kind while there is none. */
export function Thumb({ part, id, kind, className }: { part: TidyPart; id: string | null; kind: string; className?: string }) {
  const preview = usePreview(part, id).data;
  return (
    <span className={cn("flex shrink-0 items-center justify-center overflow-hidden rounded-[10px] border border-line bg-white/[0.04] text-fg-subtle", className)}>
      {preview ? <img src={preview.src} alt="" draggable={false} className={preview.icon ? "size-[60%] object-contain" : "size-full object-cover"} /> : <KindIcon kind={kind} size={18} />}
    </span>
  );
}

/** A calm message in the middle of a card: nothing found, all done. */
export function Calm({ icon: Icon, title, children, action }: { icon: LucideIcon; title: string; children: ReactNode; action?: ReactNode }) {
  return (
    <div role="status" className="glass flex flex-col items-center gap-3 rounded-widget px-6 py-14 text-center">
      <span className="flex size-12 items-center justify-center rounded-full bg-success/10 text-success">
        <Icon size={22} strokeWidth={1.8} aria-hidden />
      </span>
      <div className="max-w-[440px]">
        <p className="text-[15px] font-semibold text-fg">{title}</p>
        <p className="mt-1 text-[12.5px] leading-relaxed text-fg-muted">{children}</p>
      </div>
      {action}
    </div>
  );
}

/** What a round did: one line, a button beside it, and everything that stayed, with the reason. */
export function Result({ icon: Icon, title, text, action, left, leftTitle }: { icon: LucideIcon; title: string; text?: string; action?: ReactNode; left: readonly LeftOver[]; leftTitle: (amount: number) => string }) {
  return (
    <section role="status" className="glass mb-5 rounded-widget p-5">
      <div className="flex items-center gap-4">
        <span className="flex size-10 shrink-0 items-center justify-center rounded-full bg-success/10 text-success">
          <Icon size={18} strokeWidth={2} aria-hidden />
        </span>
        <div className="min-w-0 flex-1">
          <p className="text-[14px] font-semibold text-fg">{title}</p>
          {text && <p className="mt-0.5 text-[12.5px] leading-relaxed text-fg-muted">{text}</p>}
        </div>
        {action}
      </div>
      {left.length > 0 && (
        <details className="mt-4 border-t border-line pt-3 text-[12.5px]">
          <summary className="cursor-pointer text-fg-muted hover:text-fg">{leftTitle(left.length)}</summary>
          <ul className="mt-2 space-y-1.5">
            {left.map((file, index) => (
              <li key={`${file.name}-${index}`} className="flex gap-3">
                <span className="max-w-[45%] shrink-0 truncate text-fg" title={file.name}>
                  {file.name}
                </span>
                <span className="min-w-0 flex-1 text-fg-subtle">{file.why}</span>
              </li>
            ))}
          </ul>
        </details>
      )}
    </section>
  );
}

export const stayed = (amount: number) => `${count(amount, "Datei ist", "Dateien sind")} liegen geblieben`;

/** Why there is nothing to show: no desktop app around it, or looking failed. */
export function Problem({ error, onRetry }: { error: unknown; onRetry: () => void }) {
  const unavailable = error instanceof NativeUnavailableError;
  const Icon = unavailable ? MonitorOff : CircleAlert;
  return (
    <div role="status" className="glass flex flex-col items-center gap-3 rounded-widget px-6 py-14 text-center">
      <span className={cn("flex size-11 items-center justify-center rounded-full", unavailable ? "bg-white/[0.06] text-fg-muted" : "bg-danger/10 text-danger")}>
        <Icon size={20} strokeWidth={1.8} aria-hidden />
      </span>
      <div className="max-w-[420px]">
        <p className="text-[14px] font-semibold text-fg">{unavailable ? "Aufräumen braucht die Desktop-App" : "NOVA konnte nicht nachschauen"}</p>
        <p className="mt-1 text-[12.5px] leading-relaxed text-fg-muted">
          {unavailable ? "Im Browser kann NOVA nicht auf deinen PC schauen. In der installierten App siehst du hier, was Platz frisst." : error instanceof Error ? error.message : String(error)}
        </p>
      </div>
      {!unavailable && (
        <Button size="sm" icon={<RotateCcw size={14} aria-hidden />} onClick={onRetry}>
          Nochmal versuchen
        </Button>
      )}
    </div>
  );
}

/** How far a search is. Without `percent` it only says that something happens. */
export function Progress({ title, text, percent, paused, onCancel }: { title: string; text: string; percent: number | null; paused: boolean; onCancel: () => void }) {
  return (
    <section aria-label={title} className="glass-strong rounded-widget p-6">
      <div className="flex items-start justify-between gap-6">
        <div className="min-w-0">
          <p className="text-[16px] font-semibold text-fg">{paused ? "Kurze Pause" : title}</p>
          <p role="status" className="mt-1 text-[13px] text-fg-muted tabular-nums">
            {paused ? "Du spielst gerade. NOVA macht danach von selbst weiter." : text}
          </p>
        </div>
        <Button size="sm" onClick={onCancel}>
          Abbrechen
        </Button>
      </div>
      <div role="progressbar" aria-label={title} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent === null ? undefined : Math.round(percent)} className="mt-6 h-2 overflow-hidden rounded-full bg-white/[0.07]">
        <span className={cn("block h-full rounded-full bg-accent transition-[width] duration-500 ease-nova", percent === null && !paused && "animate-pulse opacity-60 motion-reduce:animate-none")} style={{ width: percent === null ? "100%" : `${Math.max(2, percent)}%` }} />
      </div>
    </section>
  );
}

/** A choice of several, as a pill that can be on or off. */
export const pill = (on: boolean) =>
  cn(
    "inline-flex h-9 items-center gap-2 rounded-full border px-3.5 text-[13px] font-medium transition-colors duration-200 ease-nova",
    on ? "border-accent/45 bg-accent/15 text-fg" : "border-line bg-white/[0.03] text-fg-muted hover:border-line-strong hover:text-fg",
  );

export const TICK = "nova-tick size-[17px] cursor-pointer";
