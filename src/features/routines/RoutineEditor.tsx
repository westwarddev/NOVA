import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, CalendarClock, CircleAlert, CircleCheck, FlaskConical, ListOrdered, Plus, Power, Trash2, X, Zap } from "lucide-react";
import { motion } from "motion/react";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { SegmentedControl, SettingCard, SortableList } from "@/components/settings-kit";
import { Button, IconButton } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Switch } from "@/components/ui/Switch";
import { useApps } from "@/features/apps/api";
import { useGames } from "@/features/home/start/api";
import { useMixer, useOutputs } from "@/features/media/api";
import { notify, notifyError } from "@/features/notifications/store";
import { useProcesses } from "@/features/system/api";
import { cn } from "@/lib/cn";
import { callNative } from "@/lib/native";
import { AUTOMATION_KEY, deleteRoutine, type EventDraft, type Routine, type RoutineDraft, saveRoutine, type Step, type TestedStep, testRoutine, type Watcher } from "./api";
import { careText, COMMON_STEPS, conditionText, EVENT_KINDS, eventText, type Field, missingField, STEP_KINDS, stepText, type Suggest, tidyInput } from "./words";

/** Monday first, the way German calendars count; 0 is Sunday. */
const DAYS: readonly (readonly [number, string, string])[] = [
  [1, "Mo", "Montag"],
  [2, "Di", "Dienstag"],
  [3, "Mi", "Mittwoch"],
  [4, "Do", "Donnerstag"],
  [5, "Fr", "Freitag"],
  [6, "Sa", "Samstag"],
  [0, "So", "Sonntag"],
];

const DELAYS = [
  { value: 30, label: "30 Sek." },
  { value: 60, label: "1 Min." },
  { value: 120, label: "2 Min." },
  { value: 300, label: "5 Min." },
];

const LONGEST_NAME = 60;
const MOST_STEPS = 20;
const MOST_EVENTS = 5;

const INPUT = "h-9 rounded-[10px] border border-line bg-white/[0.04] px-3 text-[13px] text-fg [color-scheme:dark] placeholder:text-fg-subtle hover:border-line-strong";

interface EditedStep extends Step {
  id: string;
  input: Record<string, unknown>;
}

interface Form {
  name: string;
  steps: EditedStep[];
  prompt: string;
  byClock: boolean;
  time: string;
  days: number[];
  onStart: boolean;
  delaySeconds: number;
  events: { draft: EventDraft; text: string }[];
}

let steps = 0;
const withId = (step: Step): EditedStep => ({ id: `step-${++steps}`, tool: step.tool, input: { ...step.input } });

function formOf(routine: Routine | null, watchers: readonly Watcher[]): Form {
  return {
    name: routine?.name ?? "",
    steps: (routine?.steps ?? []).map(withId),
    prompt: routine?.prompt ?? "",
    byClock: !!routine?.time,
    time: routine?.time ?? "08:00",
    days: routine?.days ?? [],
    onStart: routine?.onStart ?? false,
    delaySeconds: routine?.delaySeconds ?? 30,
    events: watchers.filter((watcher) => routine && watcher.routine === routine.name).map((watcher) => ({ draft: { id: watcher.id }, text: conditionText(watcher.condition) })),
  };
}

function draftOf(form: Form, routine: Routine | null): RoutineDraft {
  return {
    ...(routine && { id: routine.id }),
    name: form.name.trim(),
    steps: form.steps.map((step) => ({ tool: step.tool, input: tidyInput(step.tool, step.input) })),
    prompt: form.prompt.trim() || null,
    time: form.byClock ? form.time : null,
    days: form.byClock && form.days.length < 7 ? form.days : [],
    enabled: routine?.enabled ?? true,
    onStart: form.onStart,
    delaySeconds: form.delaySeconds,
    events: form.events.map((event) => event.draft),
  };
}

/** What still has to be filled in, as a sentence; null when the routine is complete. */
function problemOf(form: Form, forTest: boolean): string | null {
  if (!forTest && !form.name.trim()) return "Gib der Routine noch einen Namen.";
  if (form.steps.length === 0 && !form.prompt.trim()) return "Füg mindestens einen Schritt hinzu oder sag NOVA, was es tun soll.";
  const step = form.steps.find((one) => missingField(one));
  return step ? `Bei „${STEP_KINDS[step.tool]?.title ?? step.tool}“ fehlt noch etwas.` : null;
}

/** One routine: its name, when it runs, and its steps. Everything is checked again in agent/auto.rs. */
export function RoutineEditor({ routine, watchers, onClose }: { routine: Routine | null; watchers: readonly Watcher[]; onClose: () => void }) {
  const client = useQueryClient();
  const [form, setForm] = useState(() => formOf(routine, watchers));
  const [before] = useState(() => JSON.stringify(draftOf(form, routine)));
  const [tried, setTried] = useState(false);
  const [asking, setAsking] = useState<"test" | "delete" | "leave" | null>(null);
  const [tested, setTested] = useState<TestedStep[] | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const nameId = useId();
  const promptId = useId();

  useEffect(() => {
    heading.current?.closest("main")?.scrollTo?.({ top: 0 });
    heading.current?.focus({ preventScroll: true });
  }, []);

  const change = (part: Partial<Form>) => setForm((now) => ({ ...now, ...part }));
  const changeStep = (id: string, input: Record<string, unknown>) => {
    setTested(null);
    setForm((now) => ({ ...now, steps: now.steps.map((step) => (step.id === id ? { ...step, input } : step)) }));
  };
  const problem = problemOf(form, false);
  const changed = JSON.stringify(draftOf(form, routine)) !== before;

  const save = useMutation({
    mutationFn: () => saveRoutine(draftOf(form, routine)),
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: AUTOMATION_KEY });
      notify(`„${form.name.trim()}“ gespeichert`, { kind: "success" });
      onClose();
    },
    onError: (error) => notifyError("Die Routine ließ sich nicht speichern", error),
  });
  const test = useMutation({
    // The name doesn't matter for a test, but the Rust side wants one.
    mutationFn: () => testRoutine({ ...draftOf(form, routine), name: form.name.trim() || "Test", events: [] }),
    onSuccess: setTested,
    onError: (error) => notifyError("Der Test hat nicht geklappt", error),
  });
  const remove = useMutation({
    mutationFn: () => deleteRoutine(routine!.id),
    onSuccess: async () => {
      await client.invalidateQueries({ queryKey: AUTOMATION_KEY });
      notify(`„${routine!.name}“ gelöscht`);
      onClose();
    },
    onError: (error) => notifyError("Die Routine ließ sich nicht löschen", error),
  });

  const trySave = () => {
    setTried(true);
    if (!problem) save.mutate();
  };
  const tryTest = () => {
    if (problemOf(form, true)) setTried(true);
    else setAsking("test");
  };
  const leave = () => (changed ? setAsking("leave") : onClose());
  const testWords = [...form.steps.filter((step) => step.tool !== "wait").map(stepText), ...(form.prompt.trim() ? ["NOVA bekommt deine Bitte"] : [])].join(" · ");

  return (
    <motion.div initial={{ opacity: 0, x: 14 }} animate={{ opacity: 1, x: 0 }} transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }}>
      <Button size="sm" variant="ghost" icon={<ArrowLeft size={14} aria-hidden />} onClick={leave} className="-ml-3 mb-2">
        Routinen
      </Button>
      <h1 ref={heading} tabIndex={-1} className="mb-5 text-[26px] leading-tight font-semibold tracking-[-0.015em] text-fg outline-none">
        {routine ? "Routine bearbeiten" : "Neue Routine"}
      </h1>

      <div className="mb-4">
        <label htmlFor={nameId} className="sr-only">
          Name der Routine
        </label>
        <input
          id={nameId}
          value={form.name}
          maxLength={LONGEST_NAME}
          placeholder="Wie soll sie heißen? Zum Beispiel: Gaming-Modus"
          aria-invalid={tried && !form.name.trim()}
          onChange={(event) => change({ name: event.target.value })}
          className={cn("glass h-14 w-full rounded-widget px-5 text-[17px] font-medium text-fg placeholder:font-normal placeholder:text-fg-subtle", tried && !form.name.trim() && "!border-danger/60")}
        />
      </div>

      <div className="grid grid-cols-1 items-start gap-4 min-[1100px]:grid-cols-[minmax(0,5fr)_minmax(0,6fr)]">
        <When form={form} onChange={change} />

        <SettingCard title="Was passiert?" icon={ListOrdered} description="Von oben nach unten, einer nach dem anderen.">
          <div className="pb-4">
            {form.steps.length > 0 && (
              <div className="mb-3">
                <SortableList
                  label="Schritte"
                  items={form.steps}
                  itemLabel={stepText}
                  onReorder={(next) => {
                    setTested(null);
                    change({ steps: next });
                  }}
                  renderItem={(step) => <StepRow step={step} tried={tried} onChange={(input) => changeStep(step.id, input)} onRemove={() => change({ steps: form.steps.filter((other) => other.id !== step.id) })} />}
                />
              </div>
            )}
            <AddStep full={form.steps.length >= MOST_STEPS} first={form.steps.length === 0} onAdd={(tool) => change({ steps: [...form.steps, withId({ tool, input: STEP_KINDS[tool]!.fresh })] })} />
          </div>
          <div className="pt-4">
            <label htmlFor={promptId} className="text-[13px] font-medium text-fg">
              Und NOVA bitten
            </label>
            <p className="mt-0.5 mb-2 text-[12px] leading-relaxed text-fg-muted">Für alles, wobei NOVA mitdenken soll. Läuft die Routine von allein, spricht NOVA die Antwort.</p>
            <textarea id={promptId} value={form.prompt} maxLength={2000} rows={2} placeholder="Sag mir das Wetter und meine Aufgaben für heute." onChange={(event) => change({ prompt: event.target.value })} className={cn(INPUT, "!h-auto w-full resize-y py-2 leading-relaxed")} />
          </div>
        </SettingCard>
      </div>

      {tested && <TestResult steps={form.steps} tested={tested} onClose={() => setTested(null)} />}

      <div className="glass-strong sticky bottom-5 z-10 mt-5 flex items-center gap-2 rounded-full py-2.5 pr-2.5 pl-3">
        {routine && (
          <Button size="sm" variant="ghost" icon={<Trash2 size={14} aria-hidden />} onClick={() => setAsking("delete")}>
            Löschen
          </Button>
        )}
        <p role="status" className="min-w-0 flex-1 truncate px-2 text-[12.5px] text-danger">
          {tried && problem}
        </p>
        <Button size="md" variant="secondary" icon={<FlaskConical size={15} aria-hidden />} disabled={test.isPending} onClick={tryTest}>
          {test.isPending ? "Läuft …" : "Testen"}
        </Button>
        <Button size="md" variant="primary" disabled={save.isPending} onClick={trySave}>
          Speichern
        </Button>
      </div>

      <ConfirmDialog
        open={asking === "test"}
        title="Jetzt einmal laufen lassen?"
        description={`NOVA macht das wirklich: ${testWords}.${careText(form.steps) ? ` ${careText(form.steps)}` : ""}`}
        confirmLabel="Testen"
        cancelLabel="Abbrechen"
        danger={careText(form.steps) !== null}
        onConfirm={() => test.mutate()}
        onClose={() => setAsking(null)}
      />
      <ConfirmDialog
        open={asking === "delete"}
        title={`„${routine?.name ?? ""}“ löschen?`}
        description="Die Routine und ihre Auslöser sind dann weg. Ausschalten kannst du sie auch, dann bleibt sie in der Liste."
        confirmLabel="Löschen"
        cancelLabel="Abbrechen"
        danger
        onConfirm={() => remove.mutate()}
        onClose={() => setAsking(null)}
      />
      <ConfirmDialog
        open={asking === "leave"}
        title="Änderungen verwerfen?"
        description="Du hast noch nicht gespeichert."
        confirmLabel="Verwerfen"
        cancelLabel="Weiter bearbeiten"
        danger
        onConfirm={onClose}
        onClose={() => setAsking(null)}
      />
    </motion.div>
  );
}

/** When it runs by itself. All three may be on; on request it always runs. */
function When({ form, onChange }: { form: Form; onChange: (part: Partial<Form>) => void }) {
  const toggleDay = (day: number) => onChange({ days: form.days.includes(day) ? form.days.filter((other) => other !== day) : [...form.days, day] });
  const every = form.days.length === 0 || form.days.length === 7;

  return (
    <SettingCard title="Wann läuft sie?" icon={CalendarClock} description="Immer, wenn du sie startest oder NOVA darum bittest. Und von allein:">
      <Trigger icon={<CalendarClock size={15} aria-hidden />} label="Zu einer Uhrzeit" on={form.byClock} onSwitch={(byClock) => onChange({ byClock })}>
        <div className="flex flex-wrap items-center gap-2.5">
          <input type="time" aria-label="Uhrzeit" value={form.time} onChange={(event) => event.target.value && onChange({ time: event.target.value })} className={cn(INPUT, "tabular-nums")} />
          <div role="group" aria-label="Wochentage" className="flex gap-1">
            {DAYS.map(([day, short, long]) => {
              const on = every || form.days.includes(day);
              return (
                <button
                  key={day}
                  type="button"
                  aria-label={long}
                  aria-pressed={on}
                  // "Every day" is stored as none: the first click on a day picks it alone.
                  onClick={() => (every ? onChange({ days: [day] }) : toggleDay(day))}
                  className={cn("size-8 rounded-full text-[12px] font-medium transition-colors", on ? "bg-accent/20 text-fg" : "text-fg-subtle hover:bg-white/[0.06] hover:text-fg")}
                >
                  {short}
                </button>
              );
            })}
          </div>
          <span className="text-[12px] text-fg-subtle">{every ? "jeden Tag" : null}</span>
        </div>
      </Trigger>

      <Trigger icon={<Power size={15} aria-hidden />} label="Nach dem PC-Start" on={form.onStart} onSwitch={(onStart) => onChange({ onStart })}>
        <p className="mb-2 text-[12px] leading-relaxed text-fg-muted">Einmal, nachdem du dich angemeldet hast. So lange wartet NOVA, damit Windows in Ruhe hochfährt:</p>
        <SegmentedControl label="Wartezeit nach dem PC-Start" value={form.delaySeconds} options={DELAYS.some((delay) => delay.value === form.delaySeconds) ? DELAYS : [...DELAYS, { value: form.delaySeconds, label: `${form.delaySeconds} Sek.` }]} onChange={(delaySeconds) => onChange({ delaySeconds })} />
        <AutostartHint className="mt-3" />
      </Trigger>

      <Events events={form.events} onChange={(events) => onChange({ events })} />
    </SettingCard>
  );
}

function Trigger({ icon, label, on, onSwitch, children }: { icon: ReactNode; label: string; on: boolean; onSwitch: (on: boolean) => void; children: ReactNode }) {
  return (
    <div className="py-3.5 first:pt-0 last:pb-0">
      <div className="flex items-center gap-3">
        <span className={cn("shrink-0", on ? "text-accent-text" : "text-fg-subtle")}>{icon}</span>
        <p className="min-w-0 flex-1 text-[13px] font-medium text-fg">{label}</p>
        <Switch checked={on} label={label} onChange={onSwitch} />
      </div>
      {on && <div className="mt-3 pl-[27px]">{children}</div>}
    </div>
  );
}

const AUTOSTART_KEY = ["desktop", "autostart"] as const;

/** "PC-Start" needs NOVA to start with Windows: says so when it doesn't, with the switch right here. */
export function AutostartHint({ className }: { className?: string }) {
  const client = useQueryClient();
  const starts = useQuery({ queryKey: AUTOSTART_KEY, queryFn: () => callNative<boolean>("autostart_get"), retry: false }).data;
  const turnOn = useMutation({
    mutationFn: () => callNative<boolean>("autostart_set", { enabled: true }),
    onSuccess: (enabled) => client.setQueryData(AUTOSTART_KEY, enabled),
    onError: (error) => notifyError("Das ließ sich nicht einschalten", error),
  });
  if (starts !== false) return null;
  return (
    <div className={cn("flex flex-wrap items-center gap-3 rounded-[12px] border border-warning/25 bg-warning/[0.07] py-2 pr-2 pl-3.5", className)}>
      <p className="min-w-0 flex-1 text-[12.5px] leading-relaxed text-fg">Dafür muss NOVA mit Windows starten. Das ist gerade aus.</p>
      <Button size="sm" disabled={turnOn.isPending} onClick={() => turnOn.mutate()}>
        Einschalten
      </Button>
    </div>
  );
}

function Events({ events, onChange }: { events: Form["events"]; onChange: (events: Form["events"]) => void }) {
  const [adding, setAdding] = useState(false);
  const [what, setWhat] = useState(EVENT_KINDS[0]!.what);
  const [value, setValue] = useState("");
  const listId = useId();
  const kind = EVENT_KINDS.find((known) => known.what === what)!;
  const complete = !kind.field || value.trim() !== "";

  const choose = (next: typeof what) => {
    setWhat(next);
    const fresh = EVENT_KINDS.find((known) => known.what === next)?.field?.fresh;
    setValue(fresh ? String(fresh) : "");
  };
  const add = () => {
    const draft: EventDraft = { what, ...(kind.field?.key === "target" && { target: value.trim() }), ...(kind.field?.key === "value" && { value: Number(value) }) };
    onChange([...events, { draft, text: eventText(draft) }]);
    setAdding(false);
    setValue(kind.field?.fresh ? String(kind.field.fresh) : "");
  };

  return (
    <div className="py-3.5 last:pb-0">
      <div className="flex items-center gap-3">
        <span className={cn("shrink-0", events.length > 0 ? "text-accent-text" : "text-fg-subtle")}>
          <Zap size={15} aria-hidden />
        </span>
        <p className="min-w-0 flex-1 text-[13px] font-medium text-fg">Wenn etwas passiert</p>
        {!adding && events.length < MOST_EVENTS && (
          <Button size="sm" variant="ghost" icon={<Plus size={14} aria-hidden />} onClick={() => setAdding(true)}>
            Ereignis
          </Button>
        )}
      </div>
      {events.length > 0 && (
        <ul className="mt-2 space-y-1.5 pl-[27px]">
          {events.map((event, index) => (
            <li key={event.draft.id ?? `${event.text}-${index}`} className="flex items-center gap-2 rounded-[10px] border border-line bg-white/[0.025] py-1 pr-1 pl-3 text-[12.5px] text-fg">
              <span className="min-w-0 flex-1 truncate" title={event.text}>
                {event.text}
              </span>
              <IconButton label={`„${event.text}“ entfernen`} size="sm" onClick={() => onChange(events.filter((other) => other !== event))}>
                <X size={13} aria-hidden />
              </IconButton>
            </li>
          ))}
        </ul>
      )}
      {adding && (
        <div className="mt-3 space-y-2.5 pl-[27px]">
          <select aria-label="Ereignis" value={what} onChange={(event) => choose(event.target.value as typeof what)} className={cn(INPUT, "w-full")}>
            {EVENT_KINDS.map((known) => (
              <option key={known.what} value={known.what}>
                {known.label}
              </option>
            ))}
          </select>
          {kind.field && (
            <label className="flex items-center gap-3 text-[12.5px] text-fg-muted">
              <span className="shrink-0">{kind.field.label}</span>
              <input
                type={kind.field.key === "value" ? "number" : "text"}
                min={kind.field.min}
                max={kind.field.max}
                value={value}
                placeholder={kind.field.placeholder}
                list={kind.field.suggest && listId}
                onChange={(event) => setValue(event.target.value)}
                className={cn(INPUT, kind.field.key === "value" ? "w-24 tabular-nums" : "w-full min-w-0")}
              />
              {kind.field.unit && <span className="shrink-0">{kind.field.unit}</span>}
              {kind.field.suggest && <Suggestions id={listId} from={kind.field.suggest} />}
            </label>
          )}
          <div className="flex justify-end gap-2">
            <Button size="sm" variant="ghost" onClick={() => setAdding(false)}>
              Abbrechen
            </Button>
            <Button size="sm" disabled={!complete} onClick={add}>
              Hinzufügen
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

function StepRow({ step, tried, onChange, onRemove }: { step: EditedStep; tried: boolean; onChange: (input: Record<string, unknown>) => void; onRemove: () => void }) {
  const kind = STEP_KINDS[step.tool];
  const Icon = kind?.icon ?? Zap;
  const missing = tried ? missingField(step) : null;
  // A step NOVA itself saved may know more than the editor: its other details stay as they are.
  const special = !kind || (step.tool === "youtube" && step.input.action !== "play") || (step.tool === "youtube" && !!(step.input.channel || step.input.video));
  return (
    <div className="flex items-start gap-2.5">
      <Icon size={15} aria-hidden className="mt-[9px] shrink-0 text-accent-text" />
      <div className="min-w-0 flex-1">
        <p className="pt-1.5 text-[12.5px] font-medium text-fg">{special ? stepText(step) : kind.title}</p>
        {!special && (
          <div className="mt-1.5 flex flex-wrap items-center gap-2">
            {kind.fields
              .filter((field) => !field.when || field.when(step.input))
              .map((field) => (
                <StepField key={field.key} field={field} value={step.input[field.key]} invalid={missing?.key === field.key} onChange={(value) => onChange({ ...step.input, [field.key]: value })} />
              ))}
          </div>
        )}
      </div>
      <IconButton label={`${stepText(step)}: Schritt entfernen`} size="sm" onClick={onRemove}>
        <X size={14} aria-hidden />
      </IconButton>
    </div>
  );
}

function StepField({ field, value, invalid, onChange }: { field: Field; value: unknown; invalid: boolean; onChange: (value: unknown) => void }) {
  const listId = useId();
  const border = invalid && "!border-danger/60";
  if (field.kind === "choice") {
    return (
      <select aria-label={field.label} value={String(value ?? "")} onChange={(event) => onChange(event.target.value)} className={cn(INPUT, "max-w-full", border)}>
        {field.options!.map(([option, label]) => (
          <option key={option} value={option}>
            {label}
          </option>
        ))}
      </select>
    );
  }
  if (field.kind === "number") {
    const times = field.times ?? 1;
    const shown = value === undefined || value === null || value === "" ? "" : String(Math.round((Number(value) / times) * 10) / 10);
    return (
      <label className="flex items-center gap-2 text-[12.5px] text-fg-muted">
        {field.optional && <span>{field.label}</span>}
        <input
          type="number"
          aria-label={field.label}
          min={field.min}
          max={field.max}
          value={shown}
          onChange={(event) => onChange(event.target.value === "" ? "" : Math.round(Math.min(Number(event.target.value), field.max ?? Number.POSITIVE_INFINITY) * times))}
          className={cn(INPUT, "w-[76px] tabular-nums", border)}
        />
        {field.unit && <span>{field.unit}</span>}
      </label>
    );
  }
  return (
    <span className="min-w-[140px] flex-1">
      <input type="text" aria-label={field.label} value={String(value ?? "")} maxLength={300} placeholder={field.optional ? `${field.label} (wenn du magst)` : field.placeholder} list={field.suggest && listId} aria-invalid={invalid} onChange={(event) => onChange(event.target.value)} className={cn(INPUT, "w-full", border)} />
      {field.suggest && <Suggestions id={listId} from={field.suggest} />}
    </span>
  );
}

/** The names Windows knows, as suggestions while typing. Each list is read only when a field needs it. */
function Suggestions({ id, from }: { id: string; from: Suggest }) {
  switch (from) {
    case "apps":
      return <Apps id={id} />;
    case "games":
      return <Games id={id} />;
    case "outputs":
      return <Outputs id={id} />;
    case "mixer":
      return <Mixer id={id} />;
    case "running":
      return <Running id={id} />;
  }
}

const Names = ({ id, names }: { id: string; names: readonly string[] }) => (
  <datalist id={id}>
    {[...new Set(names)].sort((a, b) => a.localeCompare(b, "de")).map((name) => (
      <option key={name} value={name} />
    ))}
  </datalist>
);
const Apps = ({ id }: { id: string }) => <Names id={id} names={(useApps().data ?? []).map((app) => app.name)} />;
const Games = ({ id }: { id: string }) => <Names id={id} names={(useGames().data ?? []).map((game) => game.name)} />;
const Outputs = ({ id }: { id: string }) => <Names id={id} names={(useOutputs().data ?? []).map((output) => output.name)} />;
const Mixer = ({ id }: { id: string }) => <Names id={id} names={(useMixer().data ?? []).map((app) => app.name)} />;
/** By the name of the process: that is what NOVA looks for when a program starts or ends. */
const Running = ({ id }: { id: string }) => <Names id={id} names={(useProcesses(true).data?.processes ?? []).map((process) => process.name.replace(/\.exe$/i, ""))} />;

function AddStep({ full, first, onAdd }: { full: boolean; first: boolean; onAdd: (tool: string) => void }) {
  const [more, setMore] = useState(false);
  if (full) return <p className="text-[12.5px] text-fg-subtle">Mehr als {MOST_STEPS} Schritte gehen nicht.</p>;
  const shown = more ? Object.keys(STEP_KINDS) : COMMON_STEPS;
  return (
    <>
      <p className="mb-2 text-[12.5px] text-fg-muted">{first ? "Was soll als Erstes passieren?" : "Noch ein Schritt:"}</p>
      <div role="group" aria-label="Schritt hinzufügen" className="flex flex-wrap gap-1.5">
        {shown.map((tool) => {
          const { title, icon: Icon } = STEP_KINDS[tool]!;
          return (
            <button key={tool} type="button" onClick={() => onAdd(tool)} className="inline-flex h-8 items-center gap-2 rounded-full border border-line bg-white/[0.03] px-3 text-[12.5px] text-fg-muted transition-colors hover:border-line-strong hover:bg-white/[0.07] hover:text-fg">
              <Icon size={13} aria-hidden className="text-accent-text" />
              {title}
            </button>
          );
        })}
        {!more && (
          <button type="button" onClick={() => setMore(true)} className="inline-flex h-8 items-center rounded-full px-3 text-[12.5px] text-fg-subtle hover:text-fg">
            Mehr …
          </button>
        )}
      </div>
    </>
  );
}

/** How each step of the test went; waiting isn't reported. */
function TestResult({ steps: all, tested, onClose }: { steps: readonly EditedStep[]; tested: readonly TestedStep[]; onClose: () => void }) {
  const reported = all.filter((step) => step.tool !== "wait");
  const well = tested.filter((step) => step.ok).length;
  return (
    <section role="status" className="glass mt-4 rounded-widget p-5">
      <div className="flex items-center justify-between gap-4">
        <p className="text-[14px] font-semibold text-fg">{tested.length === 0 ? "NOVA hat deine Bitte bekommen" : well === tested.length ? "Alles hat geklappt" : `${well} von ${tested.length} Schritten haben geklappt`}</p>
        <IconButton label="Testergebnis schließen" size="sm" onClick={onClose}>
          <X size={14} aria-hidden />
        </IconButton>
      </div>
      {tested.length > 0 && (
        <ul className="mt-2 space-y-1.5">
          {tested.map((step, index) => (
            <li key={index} className="flex items-baseline gap-2.5 text-[12.5px]">
              <span className={cn("shrink-0 translate-y-[2px]", step.ok ? "text-success" : "text-danger")}>{step.ok ? <CircleCheck size={14} aria-label="Geklappt" /> : <CircleAlert size={14} aria-label="Nicht geklappt" />}</span>
              <span className="shrink-0 text-fg">{reported[index] ? stepText(reported[index]) : step.tool}</span>
              <span className="min-w-0 flex-1 truncate text-fg-subtle" title={step.text}>
                {step.text}
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
