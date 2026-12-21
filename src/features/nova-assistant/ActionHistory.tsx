import { useQuery } from "@tanstack/react-query";
import { ChevronDown } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/Button";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { cn } from "@/lib/cn";
import { actionHistory } from "./api";
import type { ActionEntry } from "./types";

export const ACTIONS_KEY = ["assistant", "actions"] as const;

/** The latest few are enough for "what was that just now?"; the rest is one click away. */
const FIRST = 5;
const MOST = 200;

const OUTCOME: Record<ActionEntry["status"], { word: string; style: string }> = {
  done: { word: "erledigt", style: "text-success" },
  failed: { word: "ging nicht", style: "text-danger" },
  declined: { word: "abgelehnt", style: "text-fg-subtle" },
};

/** "Heute", "Gestern", otherwise the date. */
export function dayLabel(at: number, now = new Date()): string {
  const day = new Date(at);
  const days = Math.round((new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() - new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime()) / 86_400_000);
  if (days === 0) return "Heute";
  if (days === 1) return "Gestern";
  return day.toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long", ...(day.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }) });
}

/** The entries (newest first) by day. */
export function byDay(entries: readonly ActionEntry[], now = new Date()): { day: string; entries: ActionEntry[] }[] {
  const days: { day: string; entries: ActionEntry[] }[] = [];
  for (const entry of entries) {
    const day = dayLabel(entry.at, now);
    const last = days.at(-1);
    if (last?.day === day) last.entries.push(entry);
    else days.push({ day, entries: [entry] });
  }
  return days;
}

/** What NOVA did, or was not allowed to: what, when and how it went, newest first. */
export function ActionHistory() {
  const [all, setAll] = useState(false);
  const { data, error, isPending, refetch } = useQuery({ queryKey: ACTIONS_KEY, queryFn: () => actionHistory(MOST), refetchOnMount: "always", retry: false });

  if (error) return <StatusMessage error={error} subject="den Verlauf" onRetry={() => void refetch()} compact />;
  if (isPending) {
    return (
      <div role="status" aria-label="Der Verlauf wird geladen" className="space-y-3 py-1">
        {[72, 54, 63].map((width) => (
          <div key={width} className="flex items-center justify-between gap-6">
            <span className="block flex-1" style={{ maxWidth: `${width}%` }}>
              <Skeleton className="h-3.5" />
            </span>
            <Skeleton className="h-3 w-14" />
          </div>
        ))}
      </div>
    );
  }
  if (data.length === 0) return <p className="text-[12.5px] leading-relaxed text-fg-muted">Noch nichts. Hier steht bald, was NOVA für dich getan hat.</p>;

  const shown = all ? data : data.slice(0, FIRST);
  return (
    <div>
      {/* A long list scrolls in its own box, so "Löschen" below stays within reach. */}
      <div
        className={cn("-mx-2", all && "max-h-[22rem] overflow-y-auto overscroll-contain")}
        {...(all ? { tabIndex: 0, role: "region", "aria-label": "Alles, was NOVA getan hat" } : {})}
      >
        {byDay(shown).map(({ day, entries }) => (
          <section key={entries[0]!.id} aria-label={day} className="pb-2 last:pb-0">
            <h4 className="px-2 pb-1 text-[11px] font-medium text-fg-subtle">{day}</h4>
            <ul>
              {entries.map((entry) => (
                <li key={entry.id} className="flex items-baseline gap-3 rounded-[10px] px-2 py-1.5 transition-colors hover:bg-white/[0.03]">
                  <time dateTime={new Date(entry.at).toISOString()} className="w-9 shrink-0 text-[11.5px] text-fg-subtle tabular-nums">
                    {new Date(entry.at).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })}
                  </time>
                  <div className="min-w-0 flex-1">
                    <p className="text-[13px] leading-snug break-words text-fg">{entry.title}</p>
                    {entry.detail && (
                      <p className="mt-0.5 truncate text-[11.5px] text-fg-muted" title={entry.detail}>
                        {entry.detail}
                      </p>
                    )}
                  </div>
                  <span className={cn("shrink-0 text-[11.5px] font-medium", OUTCOME[entry.status]?.style)}>{OUTCOME[entry.status]?.word ?? entry.status}</span>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
      {data.length > FIRST && (
        <Button size="sm" variant="ghost" className="mt-2" aria-expanded={all} icon={<ChevronDown size={14} aria-hidden className={cn("transition-transform", all && "rotate-180")} />} onClick={() => setAll(!all)}>
          {all ? "Weniger zeigen" : "Alle zeigen"}
        </Button>
      )}
    </div>
  );
}
