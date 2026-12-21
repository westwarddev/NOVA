import { useMutation } from "@tanstack/react-query";
import { CalendarClock, Eye, Play } from "lucide-react";
import { RoutineIcon } from "@/components/icons";
import { Button } from "@/components/ui/Button";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { notify, notifyError } from "@/features/notifications/store";
import { relativeRun, type Routine, routineWhen, runRoutine, upcoming, useAutomation } from "@/features/routines/api";
import { useNow } from "@/lib/time";
import { useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { WidgetFrame } from "../WidgetFrame";

/** "1 Schritt", "3 Schritte"; a routine without steps hands NOVA a task. */
export function stepsText(routine: Pick<Routine, "steps" | "prompt">): string {
  if (routine.steps.length === 0) return routine.prompt ? "Auftrag an NOVA" : "Ohne Schritte";
  return routine.steps.length === 1 ? "1 Schritt" : `${routine.steps.length} Schritte`;
}

/**
 * Routinen: what NOVA does by itself or on a word, with the one that runs next on top and a
 * button to start any of them now. Only what the routines really are: no made-up runs.
 */
export function RoutinesWidget() {
  const automation = useAutomation();
  const navigate = useUi((s) => s.navigate);
  const use24Hour = useSettings((s) => s.use24HourClock);
  const now = useNow(60_000);
  const run = useMutation({
    mutationFn: (routine: Routine) => runRoutine(routine.id),
    onSuccess: (_, routine) => notify(`„${routine.name}“ läuft`, { kind: "success" }),
    onError: (error) => notifyError("Die Routine ist nicht gelaufen", error),
  });
  const routines = automation.data?.routines ?? [];
  const watchers = automation.data?.watchers ?? [];
  const next = upcoming(routines, now);

  return (
    <WidgetFrame
      title="Routinen"
      icon={RoutineIcon}
      actions={
        <button type="button" onClick={() => navigate("routines")} className="text-[12px] font-medium text-accent-text hover:underline">
          Alle Routinen
        </button>
      }
    >
      {automation.error ? (
        <StatusMessage error={automation.error} subject="deine Routinen" onRetry={() => void automation.refetch()} compact />
      ) : automation.isPending ? (
        <div className="space-y-2">
          <Skeleton className="h-11" />
          <Skeleton className="h-11" />
        </div>
      ) : routines.length === 0 ? (
        <div className="flex h-full flex-col items-start justify-center gap-2">
          <p className="text-[13px] font-medium text-fg">Noch keine Routinen.</p>
          <p className="max-w-[520px] text-[12.5px] leading-relaxed text-fg-muted">
            Sag NOVA zum Beispiel: „Mach mir einen Gaming-Modus: schließ Chrome und starte Fortnite“ oder „Sag mir jeden Morgen um 8 das Wetter“.
          </p>
        </div>
      ) : (
        <div className="@container flex h-full flex-col">
          {next && (
            <p className="mb-2.5 flex items-center gap-1.5 truncate text-[12px] text-fg-muted">
              <CalendarClock size={13} aria-hidden className="shrink-0 text-accent-text" />
              <span className="truncate">
                Als Nächstes: <span className="font-medium text-fg">{next.routine.name}</span>, {relativeRun(next.at, now, use24Hour)}
              </span>
            </p>
          )}
          <ul className="grid min-h-0 flex-1 auto-rows-min grid-cols-1 gap-2 overflow-y-auto @min-[600px]:grid-cols-2" aria-label="Deine Routinen">
            {routines.map((routine) => (
              <li key={routine.id} className="flex items-center gap-3 rounded-[12px] bg-white/[0.035] py-2 pr-2 pl-3">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-[13px] font-medium text-fg" title={routine.name}>
                    {routine.name}
                  </p>
                  <p className="truncate text-[11.5px] text-fg-subtle">
                    {routineWhen(routine, use24Hour)} · {stepsText(routine)}
                  </p>
                </div>
                <Button size="sm" variant="ghost" icon={<Play size={13} aria-hidden />} aria-label={`${routine.name} starten`} disabled={run.isPending} onClick={() => run.mutate(routine)}>
                  Starten
                </Button>
              </li>
            ))}
          </ul>
          {watchers.length > 0 && (
            <p className="mt-2 flex items-center gap-1.5 text-[11.5px] text-fg-subtle">
              <Eye size={12} aria-hidden />
              NOVA behält {watchers.length === 1 ? "eine Sache" : `${watchers.length} Sachen`} für dich im Auge
            </p>
          )}
        </div>
      )}
    </WidgetFrame>
  );
}
