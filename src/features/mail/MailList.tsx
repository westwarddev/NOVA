import { Paperclip, Reply, Star } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useRef } from "react";
import { Button } from "@/components/ui/Button";
import { Skeleton } from "@/components/ui/Skeleton";
import { cn } from "@/lib/cn";
import type { Draft, Place, Row } from "./api";
import { Face } from "./parts";
import { called, shortDate } from "./words";

/** Up and down go through the rows, Enter opens: the list is one tab stop. */
function onArrows(event: KeyboardEvent<HTMLUListElement>) {
  const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
  if (step === 0 && event.key !== "Home" && event.key !== "End") return;
  const rows = [...event.currentTarget.querySelectorAll<HTMLElement>("[data-row]")];
  const at = rows.indexOf(document.activeElement as HTMLElement);
  if (at === -1) return;
  event.preventDefault();
  const next = event.key === "Home" ? 0 : event.key === "End" ? rows.length - 1 : Math.min(rows.length - 1, Math.max(0, at + step));
  rows[next]?.focus();
}

interface MailListProps {
  rows: Row[];
  place: Place;
  selected: string | null;
  /** Says which mailbox a mail is in, when there are several. */
  boxName: ((account: string) => string) | null;
  onOpen: (row: Row) => void;
  onStar: (row: Row) => void;
  footer: ReactNode;
}

export function MailList({ rows, place, selected, boxName, onOpen, onStar, footer }: MailListProps) {
  const focusable = useRef<string | null>(null);
  const stop = rows.some((row) => row.id === (selected ?? focusable.current)) ? (selected ?? focusable.current) : rows[0]?.id;
  return (
    <ul aria-label="Mails" onKeyDown={onArrows} className="space-y-0.5 p-2">
      {rows.map((row) => (
        <li key={row.id} className="group relative">
          <button
            type="button"
            data-row
            tabIndex={row.id === stop ? 0 : -1}
            aria-current={row.id === selected || undefined}
            aria-label={`${row.unread ? "Ungelesen: " : ""}${place === "sent" ? `An ${row.to.join(", ")}` : called(row.from)}, ${row.subject || "kein Betreff"}, ${shortDate(row.date)}`}
            onFocus={() => {
              focusable.current = row.id;
            }}
            onClick={() => onOpen(row)}
            className={cn(
              "flex w-full gap-3 rounded-[16px] border px-3 py-3 text-left transition-[background-color,border-color] duration-150",
              row.id === selected ? "border-accent/35 bg-accent/[0.13]" : "border-transparent hover:bg-white/[0.045]",
            )}
          >
            <span className="relative mt-0.5 shrink-0">
              <Face person={place === "sent" ? { name: row.to[0] ?? "", address: row.to[0] ?? "" } : row.from} quiet={!row.unread && row.id !== selected} />
              {row.unread && <span aria-hidden className="absolute -top-px -right-px size-[10px] rounded-full bg-accent ring-[2.5px] ring-canvas-raised" />}
            </span>
            <span className="min-w-0 flex-1">
              <span className="flex items-baseline gap-2">
                <span className={cn("min-w-0 flex-1 truncate text-[13.5px]", row.unread ? "font-semibold text-fg" : "font-medium text-fg/85")}>{place === "sent" ? `An ${row.to.join(", ") || "niemanden"}` : called(row.from)}</span>
                <span className={cn("shrink-0 text-[11.5px] tabular-nums", row.unread ? "font-medium text-accent-text" : "text-fg-subtle")}>{shortDate(row.date)}</span>
              </span>
              <span className="mt-0.5 flex items-center gap-1.5">
                {row.answered && <Reply size={12} aria-label="Beantwortet" className="shrink-0 text-fg-subtle" />}
                <span className={cn("min-w-0 flex-1 truncate text-[13px]", row.unread ? "text-fg" : "text-fg-muted")}>{row.subject || "(kein Betreff)"}</span>
                {row.attachments && <Paperclip size={12} aria-label="Mit Anhang" className="shrink-0 text-fg-subtle" />}
                {/* Room for the star, which sits above the row as a button of its own. */}
                <span aria-hidden className={cn("w-4 shrink-0", !row.starred && "hidden group-focus-within:block group-hover:block")} />
              </span>
              <span className="mt-0.5 block truncate text-[12.5px] text-fg-subtle">{row.snippet || " "}</span>
              {boxName && <span className="mt-1 block truncate text-[11px] text-fg-subtle/80">{boxName(row.account)}</span>}
            </span>
          </button>
          <button
            type="button"
            tabIndex={-1}
            aria-label={row.starred ? "Stern wegnehmen" : "Mit Stern markieren"}
            aria-pressed={row.starred}
            onClick={() => onStar(row)}
            className={cn(
              "absolute top-[31px] right-[9px] grid size-6 place-items-center rounded-full transition-opacity duration-150 hover:bg-white/[0.08]",
              row.starred ? "text-warning" : "text-fg-subtle opacity-0 group-focus-within:opacity-100 group-hover:opacity-100",
            )}
          >
            <Star size={13} aria-hidden fill={row.starred ? "currentColor" : "none"} />
          </button>
        </li>
      ))}
      {footer}
    </ul>
  );
}

export function ListLoading() {
  return (
    <div aria-busy="true" aria-label="Mails werden geladen" className="space-y-0.5 p-2">
      {["w-2/5", "w-3/5", "w-1/2", "w-2/5", "w-3/5", "w-1/2"].map((width, index) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: never changes
        <div key={index} className="flex gap-3 px-3 py-3.5">
          <Skeleton className="size-9 shrink-0 rounded-full" />
          <div className="min-w-0 flex-1 space-y-2">
            <Skeleton className={cn("h-3", width)} />
            <Skeleton className="h-3 w-4/5" />
            <Skeleton className="h-2.5 w-full" />
          </div>
        </div>
      ))}
    </div>
  );
}

export function DraftList({ drafts, selected, onOpen, onNew }: { drafts: Draft[]; selected: string | null; onOpen: (draft: Draft) => void; onNew: () => void }) {
  if (drafts.length === 0) {
    return (
      <Nothing title="Keine Entwürfe" text="Was du anfängst, hebt NOVA hier für dich auf.">
        <Button size="sm" onClick={onNew}>
          Neue Mail
        </Button>
      </Nothing>
    );
  }
  return (
    <ul aria-label="Entwürfe" onKeyDown={onArrows} className="space-y-0.5 p-2">
      {drafts.map((draft, index) => (
        <li key={draft.id}>
          <button
            type="button"
            data-row
            tabIndex={draft.id === selected || (!drafts.some((one) => one.id === selected) && index === 0) ? 0 : -1}
            aria-current={draft.id === selected || undefined}
            disabled={draft.state !== "draft"}
            onClick={() => onOpen(draft)}
            className={cn(
              "block w-full rounded-[16px] border px-4 py-3 text-left transition-[background-color,border-color] duration-150 disabled:opacity-60",
              draft.id === selected ? "border-accent/35 bg-accent/[0.13]" : "border-transparent hover:bg-white/[0.045]",
            )}
          >
            <span className="flex items-baseline gap-2">
              <span className="min-w-0 flex-1 truncate text-[13.5px] font-medium text-fg">{draft.to ? `An ${draft.to}` : "Noch ohne Empfänger"}</span>
              <span className="shrink-0 text-[11.5px] text-fg-subtle tabular-nums">{shortDate(draft.changed)}</span>
            </span>
            <span className="mt-0.5 block truncate text-[13px] text-fg-muted">{draft.subject || "(kein Betreff)"}</span>
            {draft.state !== "draft" ? (
              <span className="mt-0.5 block text-[12.5px] text-accent-text">Geht gerade raus …</span>
            ) : draft.problem ? (
              <span className="mt-0.5 line-clamp-2 block text-[12.5px] text-danger">{draft.problem}</span>
            ) : (
              <span className="mt-0.5 block truncate text-[12.5px] text-fg-subtle">{draft.text.trim() || "Noch leer"}</span>
            )}
          </button>
        </li>
      ))}
    </ul>
  );
}

/** A list with nothing in it, said kindly. */
export function Nothing({ title, text, children }: { title: string; text: string; children?: ReactNode }) {
  return (
    <div role="status" className="flex flex-col items-center px-8 py-16 text-center">
      <p className="text-[14px] font-medium text-fg">{title}</p>
      <p className="mt-1 max-w-[240px] text-[12.5px] leading-relaxed text-fg-muted">{text}</p>
      {children && <div className="mt-4">{children}</div>}
    </div>
  );
}
