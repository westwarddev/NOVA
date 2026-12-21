import { useMutation, useQueryClient } from "@tanstack/react-query";
import { CalendarClock, Eye, Pencil, Play, Plus, Power, Trash2, Zap } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { useSpot } from "@/app/spot";
import { MemoryIcon, RoutineIcon } from "@/components/icons";
import { Page, PageHeader } from "@/components/layout/PageHeader";
import { Button, IconButton } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { Switch } from "@/components/ui/Switch";
import { MemoryManager } from "@/features/memory/MemoryManager";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { useSettings } from "@/stores/settings";
import { type Automation, AUTOMATION_KEY, deleteWatcher, nextRun, relativeRun, type Routine, routineWhen, runRoutine, setRoutineEnabled, useAutomation, type Watcher } from "./api";
import { AutostartHint, RoutineEditor } from "./RoutineEditor";
import { careText, conditionText, stepText } from "./words";

function Section({ icon, title, hint, action, children }: { icon: ReactNode; title: string; hint: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="glass rounded-widget p-5">
      <header className="mb-4 flex items-start gap-3">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-[11px] accent-soft text-accent-text">{icon}</span>
        <div className="min-w-0 flex-1">
          <h2 className="text-[15px] font-semibold text-fg">{title}</h2>
          <p className="text-[12.5px] leading-snug text-fg-muted">{hint}</p>
        </div>
        {action}
      </header>
      {children}
    </section>
  );
}

/**
 * Routinen: what NOVA does on one word, by the clock, after the PC starts or when something
 * happens. The list can be switched, started and edited here; NOVA sets them up in a
 * conversation as well. Below: what NOVA keeps an eye on, and its memory.
 */
export default function RoutinesPage() {
  const automation = useAutomation();
  // The routine being edited, null for a new one; undefined: the list.
  const [editing, setEditing] = useState<Routine | null | undefined>(undefined);
  const from = useRef<string | null>(null);
  const routines = automation.data?.routines ?? [];
  const watchers = automation.data?.watchers ?? [];
  // The ones that only start a routine are shown with it.
  const speaking = watchers.filter((watcher) => watcher.say || !routines.some((routine) => routine.name === watcher.routine));

  const edit = (routine: Routine | null) => {
    from.current = routine?.id ?? "new";
    setEditing(routine);
  };
  // "Neue Routine" from elsewhere; one already open keeps what was typed.
  useSpot("routines", (part) => {
    if (part === "new" && editing === undefined) edit(null);
  });

  if (editing !== undefined) {
    return (
      <Page>
        <RoutineEditor routine={editing} watchers={watchers} onClose={() => setEditing(undefined)} />
      </Page>
    );
  }

  return (
    <Page>
      <PageHeader
        title="Routinen"
        description="Was NOVA auf ein Wort oder ganz von allein für dich erledigt."
        actions={
          automation.data && (
            <Button variant="primary" icon={<Plus size={15} aria-hidden />} data-routine="new" onClick={() => edit(null)}>
              Neue Routine
            </Button>
          )
        }
      />
      <div className="space-y-4">
        {automation.isError ? (
          <div className="glass rounded-widget py-6">
            <StatusMessage error={automation.error} subject="deine Routinen" onRetry={() => void automation.refetch()} />
          </div>
        ) : automation.isPending ? (
          <div role="status" aria-label="Routinen werden geladen" className="grid grid-cols-1 gap-3 min-[1100px]:grid-cols-2">
            {[0, 1, 2, 3].map((index) => (
              <Skeleton key={index} className="h-[136px] rounded-widget" />
            ))}
          </div>
        ) : routines.length === 0 ? (
          <Empty onNew={() => edit(null)} />
        ) : (
          <List routines={routines} watchers={watchers} from={from.current} onEdit={edit} />
        )}

        <Section icon={<Eye size={17} aria-hidden />} title="NOVA passt auf" hint="NOVA sagt Bescheid, sobald es passiert, auch im Spiel. Solange NOVA läuft.">
          <Watching watchers={speaking} />
        </Section>

        <Section icon={<MemoryIcon size={17} aria-hidden />} title="Gedächtnis" hint="Was NOVA sich aus euren Gesprächen merkt, nach Projekten getrennt. Bleibt auf diesem PC; an deinen KI-Anbieter geht nur, was gerade passt.">
          <MemoryManager />
        </Section>
      </div>
    </Page>
  );
}

function Empty({ onNew }: { onNew: () => void }) {
  return (
    <div className="glass flex flex-col items-center gap-3 rounded-widget px-6 py-12 text-center">
      <span className="flex size-12 items-center justify-center rounded-full accent-soft text-accent-text">
        <RoutineIcon size={22} aria-hidden />
      </span>
      <div className="max-w-[460px]">
        <p className="text-[15px] font-semibold text-fg">Noch keine Routine</p>
        <p className="mt-1 text-[12.5px] leading-relaxed text-fg-muted">Mehrere Schritte auf einmal: Programme öffnen, Lautstärken stellen, ein Spiel starten. Bau dir eine, oder sag NOVA einfach: „Mach mir einen Gaming-Modus: schließ Chrome, stell Discord auf 30 Prozent und starte Minecraft.“</p>
      </div>
      <Button variant="primary" icon={<Plus size={15} aria-hidden />} onClick={onNew}>
        Erste Routine bauen
      </Button>
    </div>
  );
}

function List({ routines, watchers, from, onEdit }: { routines: Routine[]; watchers: Watcher[]; from: string | null; onEdit: (routine: Routine) => void }) {
  const list = useRef<HTMLUListElement>(null);
  // Back from the editor: the keyboard goes on where it left.
  useEffect(() => {
    if (from) (list.current?.querySelector<HTMLElement>(`[data-routine="${from}"]`) ?? document.querySelector<HTMLElement>('[data-routine="new"]'))?.focus();
  }, [from]);

  return (
    <>
      {routines.some((routine) => routine.onStart && routine.enabled !== false) && <AutostartHint />}
      <ul ref={list} aria-label="Deine Routinen" className="grid grid-cols-1 gap-3 min-[1100px]:grid-cols-2">
        {routines.map((routine) => (
          <RoutineCard key={routine.id} routine={routine} events={watchers.filter((watcher) => watcher.routine === routine.name)} onEdit={() => onEdit(routine)} />
        ))}
      </ul>
    </>
  );
}

function RoutineCard({ routine, events, onEdit }: { routine: Routine; events: Watcher[]; onEdit: () => void }) {
  const client = useQueryClient();
  const use24Hour = useSettings((s) => s.use24HourClock);
  const [asking, setAsking] = useState(false);
  const on = routine.enabled !== false;
  const now = new Date();
  const next = nextRun(routine, now);
  const care = careText(routine.steps);

  const run = useMutation({
    mutationFn: () => runRoutine(routine.id),
    // Done or what went wrong: the Rust side says so itself, as for a routine that starts alone.
    onError: (error) => notifyError(`„${routine.name}“ lief nicht`, error),
  });
  const toggle = useMutation({
    mutationFn: (enabled: boolean) => setRoutineEnabled(routine.id, enabled),
    onMutate: (enabled) => client.setQueryData<Automation>(AUTOMATION_KEY, (all) => all && { ...all, routines: all.routines.map((known) => (known.id === routine.id ? { ...known, enabled } : known)) }),
    onError: (error) => notifyError("Das ließ sich nicht umschalten", error),
    onSettled: () => client.invalidateQueries({ queryKey: AUTOMATION_KEY }),
  });
  // By itself it runs on these; switched off none of them counts.
  const alone = on && (routine.time !== null || routine.onStart || events.length > 0);

  return (
    <li className="glass flex flex-col rounded-widget p-4 pl-5">
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <p className={cn("truncate text-[15px] font-semibold", on ? "text-fg" : "text-fg-muted")} title={routine.name}>
            {routine.name}
          </p>
          <ul className={cn("mt-1 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[12.5px]", alone ? "text-accent-text" : "text-fg-subtle")}>
            {(!on || routine.time || routine.onStart || events.length === 0) && (
              <li className="flex items-center gap-1.5">
                {on && routine.time ? <CalendarClock size={13} aria-hidden /> : on && routine.onStart ? <Power size={13} aria-hidden /> : null}
                {routineWhen(routine, use24Hour)}
                {next && <span className="text-fg-subtle">· {relativeRun(next, now, use24Hour)}</span>}
              </li>
            )}
            {on &&
              events.map((event) => (
                <li key={event.id} className="flex items-center gap-1.5">
                  <Zap size={13} aria-hidden /> {conditionText(event.condition)}
                </li>
              ))}
          </ul>
        </div>
        <Switch checked={on} label={`„${routine.name}“ von allein laufen lassen`} disabled={toggle.isPending} onChange={(enabled) => toggle.mutate(enabled)} />
      </div>
      <ul aria-label="Schritte" className={cn("mt-3 flex flex-1 flex-wrap content-start gap-1.5", !on && "opacity-60")}>
        {routine.steps.map((step, index) => (
          <li key={index} className="max-w-full truncate rounded-full bg-white/[0.055] px-2.5 py-1 text-[11.5px] text-fg-muted">
            {stepText(step)}
          </li>
        ))}
        {routine.prompt && (
          <li className="max-w-full truncate rounded-full px-1 py-1 text-[12px] text-fg-muted italic" title={routine.prompt}>
            „{routine.prompt}“
          </li>
        )}
      </ul>
      <div className="mt-3 flex justify-end gap-1.5">
        <Button size="sm" variant="ghost" data-routine={routine.id} icon={<Pencil size={13} aria-hidden />} aria-label={`„${routine.name}“ bearbeiten`} onClick={onEdit}>
          Bearbeiten
        </Button>
        <Button size="sm" icon={<Play size={13} aria-hidden />} aria-label={`„${routine.name}“ starten`} disabled={run.isPending} onClick={() => (care ? setAsking(true) : run.mutate())}>
          {run.isPending ? "Läuft …" : "Starten"}
        </Button>
      </div>
      <ConfirmDialog open={asking} danger title={`„${routine.name}“ starten?`} description={care ?? ""} confirmLabel="Starten" cancelLabel="Abbrechen" onConfirm={() => run.mutate()} onClose={() => setAsking(false)} />
    </li>
  );
}

/** What NOVA waits for to say something; set up by talking to it. */
function Watching({ watchers }: { watchers: Watcher[] }) {
  const client = useQueryClient();
  const stop = useMutation({
    mutationFn: deleteWatcher,
    onSuccess: () => client.invalidateQueries({ queryKey: AUTOMATION_KEY }),
    onError: (error) => notifyError("Das ließ sich nicht beenden", error),
  });
  if (watchers.length === 0) {
    return (
      <p className="rounded-[12px] border border-dashed border-line px-3.5 py-3 text-[12.5px] leading-relaxed text-fg-muted">Gerade nichts. Sag NOVA zum Beispiel: „Sag mir, wenn der Download von Minecraft fertig ist“ oder „wenn der Speicher voll wird“.</p>
    );
  }
  return (
    <ul className="grid grid-cols-1 gap-2 min-[1100px]:grid-cols-2">
      {watchers.map((watcher) => (
        <li key={watcher.id} className="flex items-center gap-3 rounded-[12px] border border-line bg-white/[0.025] py-2.5 pr-2 pl-3.5">
          <div className="min-w-0 flex-1">
            <p className="truncate text-[13px] font-medium text-fg" title={conditionText(watcher.condition)}>
              {conditionText(watcher.condition)}
            </p>
            <p className="truncate text-[12px] text-fg-muted" title={watcher.say}>
              {[watcher.say && `„${watcher.say}“`, watcher.repeat ? "jedes Mal" : "einmal", watcher.routine && `startet „${watcher.routine}“`].filter(Boolean).join(" · ")}
            </p>
          </div>
          <IconButton label={`Nicht mehr aufpassen: ${conditionText(watcher.condition)}`} size="sm" disabled={stop.isPending} onClick={() => stop.mutate(watcher.id)}>
            <Trash2 size={14} aria-hidden />
          </IconButton>
        </li>
      ))}
    </ul>
  );
}
