import { useQuery } from "@tanstack/react-query";
import { ChevronDown, ExternalLink, Eye, Info, RefreshCw, TriangleAlert } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { DockIcon } from "@/components/icons";
import { type Choice, ChoiceCards, ResetButton, SegmentedControl, SettingLine } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { Switch } from "@/components/ui/Switch";
import { useWallpaperBackdrop } from "@/design/wallpaper";
import { DOCK_APPS_KEY, dockApps, previewDock } from "@/features/dock/api";
import { SAMPLE_DOCK_APPS } from "@/features/dock/sampleApps";
import type { DockApp } from "@/features/dock/types";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import { type BarColour, colourOf, type Edge, type Labels, lookOf, looksFor, openTaskbarPage, type TaskbarId, type TaskbarLock, type TaskbarLook, type TaskbarState, type TaskbarValues, useWindowsTaskbar, withColour } from "./taskbar";
import { type Spot, TaskbarMini } from "./TaskbarMini";

const SEARCHES: readonly { value: TaskbarValues["search"]; label: string }[] = [
  { value: "hidden", label: "Aus" },
  { value: "icon", label: "Symbol" },
  { value: "label", label: "Mit Text" },
  { value: "box", label: "Suchfeld" },
];
const EDGES: readonly { value: Edge; label: string }[] = [
  { value: "bottom", label: "Unten" },
  { value: "top", label: "Oben" },
  { value: "left", label: "Links" },
  { value: "right", label: "Rechts" },
];
const LABELS: readonly { value: Labels; label: string }[] = [
  { value: "hide", label: "Nie" },
  { value: "full", label: "Wenn Platz ist" },
  { value: "show", label: "Immer" },
];
const SMALL_ICONS: readonly { value: TaskbarValues["smallIcons"]; label: string }[] = [
  { value: "never", label: "Nie" },
  { value: "full", label: "Wenn sie voll ist" },
  { value: "always", label: "Immer" },
];
const APPS_ON: readonly { value: TaskbarValues["appsOn"]; label: string }[] = [
  { value: "all", label: "Überall" },
  { value: "mainAndHere", label: "Haupt + eigene" },
  { value: "here", label: "Nur eigene" },
];
const COLOURS: readonly Choice<BarColour>[] = [
  { value: "dark", label: "Dunkel", preview: <Swatch background="rgb(32 32 34 / 0.85)" ink="#fff" /> },
  { value: "light", label: "Hell", preview: <Swatch background="rgb(243 243 246 / 0.92)" ink="#33343a" /> },
  { value: "accent", label: "Akzent", preview: <Swatch background="color-mix(in srgb, var(--wtb-accent, #0078d4) 74%, #000)" ink="#fff" /> },
];

/** What a setting is called where something went wrong with it. */
const NAMES: Partial<Record<TaskbarId, string>> = { align: "Ausrichtung", search: "Suche", autoHide: "Automatisch ausblenden", light: "Farbe", accent: "Farbe", position: "Position", size: "Größe", widgets: "Widgets", taskView: "Aktive Anwendungen" };

const WHY: Record<TaskbarLock, string> = {
  policy: "Das gibt dein Unternehmen oder deine Schule vor.",
  windows: "Windows lässt das nur in seinen eigenen Einstellungen ändern.",
  notYet: "Das kann dein Windows noch nicht. Microsoft schaltet es nach und nach frei.",
  dock: "Geht, sobald das NOVA-Dock aus ist.",
  failed: "Windows hat das abgelehnt.",
};

/** How long the dock shows for a look, and how long a pointer rests on a look before the picture shows it. */
const DOCK_SECONDS = 10;
const PEEK_AFTER = 120;

/** Windows' own taskbar, for everyone who keeps it. */
export function WindowsTaskbarPanel({ onDock }: { onDock: () => void }) {
  const taskbar = useWindowsTaskbar();
  const wallpaper = useWallpaperBackdrop(isDesktop());
  const own = useQuery({ queryKey: DOCK_APPS_KEY, queryFn: dockApps, enabled: isDesktop(), staleTime: 30_000 });
  const apps: readonly DockApp[] = own.data?.length ? own.data : SAMPLE_DOCK_APPS;

  if (taskbar.error && !taskbar.state) return <StatusMessage error={taskbar.error} subject="deine Taskleiste" onRetry={taskbar.retry} />;
  if (!taskbar.state) {
    return (
      <div aria-busy="true" aria-label="Taskleiste wird geladen" className="space-y-4 py-2">
        <Skeleton className="h-[152px] rounded-[14px]" />
        <Skeleton className="h-10" />
        <Skeleton className="h-10" />
      </div>
    );
  }
  return <Panel taskbar={taskbar} state={taskbar.state} apps={apps} wallpaper={wallpaper} onDock={onDock} />;
}

function Panel({ taskbar, state, apps, wallpaper, onDock }: { taskbar: ReturnType<typeof useWindowsTaskbar>; state: TaskbarState; apps: readonly DockApp[]; wallpaper: string | null; onDock: () => void }) {
  const { values, locked, displays } = state;
  const { set } = taskbar;
  const [peek, setPeek] = useState<TaskbarLook | null>(null);
  const [spot, setSpot] = useState<Spot>(null);
  const look = lookOf(state);
  const upright = values.position === "left" || values.position === "right";
  const toggle = (id: "taskView" | "allDisplays" | "seconds" | "badges" | "flashing" | "endTask" | "autoHide" | "transparency") => ({ checked: values[id], disabled: Boolean(locked[id]), onChange: (on: boolean) => set({ [id]: on }) });
  /** Pointing at a row (or reaching it with the keyboard) plays its effect in the picture. */
  const play = (what: Spot) => ({ className: "[&>[data-setting]]:py-3.5!", onPointerEnter: () => setSpot(what), onPointerLeave: () => setSpot(null), onFocus: () => setSpot(what), onBlur: () => setSpot(null) });
  const shown = peek ? { ...values, ...peek.values } : values;

  return (
    <div style={{ "--wtb-accent": state.accent ?? undefined } as React.CSSProperties}>
      {/* Stays in view, so each choice further down still shows in it. */}
      <div className="sticky -top-4 z-10 pt-2 pb-2">
        <TaskbarMini values={shown} apps={apps} wallpaper={wallpaper} accent={state.accent} displays={displays} spot={spot} />
        <AnimatePresence>
          {peek && (
            <motion.span key="peek" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} className="pointer-events-none absolute inset-x-0 top-16 z-20 mx-auto w-fit rounded-full bg-black/60 px-2.5 py-1 text-[11px] font-medium text-white backdrop-blur-md">
              Vorschau: {peek.name}
            </motion.span>
          )}
        </AnimatePresence>
      </div>

      {state.dock && (
        <Note icon={Info} action={<SmallButton onClick={onDock}>Zum Dock</SmallButton>}>
          NOVAs Dock steht gerade an ihrem Platz. Änderungen siehst du, sobald es aus ist.
        </Note>
      )}
      <Pending state={state} taskbar={taskbar} />
      {taskbar.refused.length > 0 && (
        <Note icon={TriangleAlert} warn action={<SmallButton onClick={() => void openTaskbarPage("taskbar")}>In Windows öffnen</SmallButton>}>
          {taskbar.refused.map((refused) => (
            <span key={refused.id} className="block">
              <b className="font-medium text-fg">{NAMES[refused.id] ?? "Diese Einstellung"}:</b> {refused.detail ?? WHY[refused.why]}
            </span>
          ))}
        </Note>
      )}

      <Looks state={state} apps={apps} wallpaper={wallpaper} current={look} onPeek={setPeek} onPick={(next) => set(next.values)} />

      <div className="divide-y divide-line">
        <SettingLine label="Ausrichtung">
          <SegmentedControl
            label="Ausrichtung"
            value={values.align}
            options={[
              { value: "left", label: upright ? "Oben" : "Links" },
              { value: "center", label: "Mitte" },
            ]}
            onChange={(align) => set({ align })}
          />
        </SettingLine>
        <SettingLine label="Suche" description={locked.search ? WHY[locked.search] : upright ? "An der Seite zeigt Windows immer nur das Symbol." : undefined} disabled={Boolean(locked.search)} stacked>
          <SegmentedControl label="Suche" value={values.search} options={SEARCHES.map((option) => ({ ...option, disabled: Boolean(locked.search) }))} onChange={(search) => set({ search })} />
        </SettingLine>
        <div {...play("autoHide")}>
          <SettingLine label="Automatisch ausblenden" description={locked.autoHide ? WHY[locked.autoHide] : values.position === "bottom" ? "Sie kommt, wenn die Maus den unteren Rand berührt." : "Das kann Windows nur unten: Sie rückt dann dorthin."}>
            <Switch label="Automatisch ausblenden" {...toggle("autoHide")} />
          </SettingLine>
        </div>
        <SettingLine label="Farbe" description="Gilt auch für das Startmenü und die Schnelleinstellungen." stacked>
          <ChoiceCards label="Farbe der Taskleiste" value={colourOf(values)} options={COLOURS} onChange={(colour) => set(withColour(colour))} />
          {values.accent && !values.light && (
            <button type="button" onClick={() => void openTaskbarPage("colours")} className="mt-2.5 flex items-center gap-1.5 text-[12px] font-medium text-fg-muted transition-colors hover:text-fg">
              Akzentfarbe in Windows ändern
              <ExternalLink size={12} aria-hidden />
            </button>
          )}
        </SettingLine>
      </div>

      <More>
        <Group title="Form">
          <SettingLine label="Position" description={locked.position && WHY[locked.position]} disabled={Boolean(locked.position)} stacked>
            <SegmentedControl label="Position" value={values.position} options={EDGES.map((option) => ({ ...option, disabled: Boolean(locked.position) }))} onChange={(position) => set({ position })} />
          </SettingLine>
          <SettingLine label="Größe" description={locked.size && WHY[locked.size]} disabled={Boolean(locked.size)}>
            <SegmentedControl
              label="Größe"
              value={values.size}
              options={[
                { value: "normal", label: "Normal", disabled: Boolean(locked.size) },
                { value: "small", label: "Klein", disabled: Boolean(locked.size) },
              ]}
              onChange={(size) => set({ size })}
            />
          </SettingLine>
          <SettingLine label="Durchscheinend" description="Wie Milchglas. Gilt für alle Flächen von Windows, nicht nur hier.">
            <Switch label="Durchscheinend" {...toggle("transparency")} />
          </SettingLine>
        </Group>
        <Group title="Apps und Knöpfe">
          <SettingLine label="App-Namen neben den Symbolen" description="Bei offenen Apps. Ohne Namen gibt es ein Symbol je App." stacked>
            <SegmentedControl label="App-Namen neben den Symbolen" value={values.labels} options={LABELS} onChange={(labels) => set({ labels })} />
          </SettingLine>
          <SettingLine label="Kleinere Symbole" description={locked.smallIcons ? WHY[locked.smallIcons] : values.size === "small" ? "Bei einer kleinen Leiste sind sie immer klein." : undefined} disabled={Boolean(locked.smallIcons) || values.size === "small"} stacked>
            <SegmentedControl label="Kleinere Symbole" value={values.smallIcons} options={SMALL_ICONS.map((option) => ({ ...option, disabled: Boolean(locked.smallIcons) || values.size === "small" }))} onChange={(smallIcons) => set({ smallIcons })} />
          </SettingLine>
          <SettingLine label="Aktive Anwendungen" description={locked.taskView ? WHY[locked.taskView] : "Der Knopf für alle Fenster und Desktops. Windows-Taste + Tab geht immer."}>
            <Switch label="Aktive Anwendungen" {...toggle("taskView")} />
          </SettingLine>
          <SettingLine label="Widgets" description={locked.widgets ? WHY[locked.widgets] : "Wetter und Nachrichten von Windows."}>
            {locked.widgets === "windows" ? (
              <SmallButton onClick={() => void openTaskbarPage("taskbar")} external>
                {values.widgets ? "Ausschalten" : "Einschalten"}
              </SmallButton>
            ) : (
              <Switch label="Widgets" checked={values.widgets} disabled={Boolean(locked.widgets)} onChange={(widgets) => set({ widgets })} />
            )}
          </SettingLine>
          <SettingLine label="Zahlen an den Symbolen" description="Zum Beispiel ungelesene Nachrichten.">
            <Switch label="Zahlen an den Symbolen" {...toggle("badges")} />
          </SettingLine>
          <div {...play("flashing")}>
            <SettingLine label="Blinken, wenn eine App etwas will">
              <Switch label="Blinken, wenn eine App etwas will" {...toggle("flashing")} />
            </SettingLine>
          </div>
          <div {...play("endTask")}>
            <SettingLine label="„Task beenden“ im Rechtsklick" description="Beendet eine App, die hängt, ohne Task-Manager.">
              <Switch label="„Task beenden“ im Rechtsklick" {...toggle("endTask")} />
            </SettingLine>
          </div>
          <SettingLine label="Sekunden in der Uhr" description="Braucht etwas mehr Strom.">
            <Switch label="Sekunden in der Uhr" {...toggle("seconds")} />
          </SettingLine>
        </Group>
        {displays > 1 && (
          <Group title={`Deine ${displays} Bildschirme`}>
            <SettingLine label="Auf allen Bildschirmen" description={locked.allDisplays && WHY[locked.allDisplays]}>
              <Switch label="Auf allen Bildschirmen" {...toggle("allDisplays")} />
            </SettingLine>
            {values.allDisplays && (
              <>
                <SettingLine label="Offene Apps zeigen" description="„Eigene“ sind die, deren Fenster auf dem Bildschirm offen ist." stacked>
                  <SegmentedControl label="Offene Apps zeigen" value={values.appsOn} options={APPS_ON} onChange={(appsOn) => set({ appsOn })} />
                </SettingLine>
                <SettingLine label="App-Namen auf den anderen" stacked>
                  <SegmentedControl label="App-Namen auf den anderen Bildschirmen" value={values.labelsOther} options={LABELS} onChange={(labelsOther) => set({ labelsOther })} />
                </SettingLine>
              </>
            )}
          </Group>
        )}
        {!state.dock && (
          <div className="flex items-center justify-between gap-4 border-t border-line pt-3.5">
            <p className="text-[12px] leading-relaxed text-fg-muted">Etwas ist nicht zu sehen? Dann hilft ein Neustart der Leiste.</p>
            <RestartButton taskbar={taskbar} />
          </div>
        )}
      </More>

      <MoreLook dock={state.dock} onDock={onDock} />

      {state.changed.length > 0 && (
        <div className="mt-3 mb-2 flex items-center justify-between gap-3 rounded-[14px] border border-line bg-white/[0.02] py-2 pr-2 pl-3.5">
          <p className="text-[12px] text-fg-muted">{state.changed.length === 1 ? "Eine Einstellung ist" : `${state.changed.length} Einstellungen sind`} anders als vor NOVA.</p>
          <ResetButton label="Zurück auf Original" confirmLabel="Wirklich zurück" disabled={taskbar.restoring} onReset={taskbar.restore} />
        </div>
      )}
    </div>
  );
}

/** Ready-made looks: pointing at one shows it in the picture above, a click puts it on. */
function Looks({ state, apps, wallpaper, current, onPeek, onPick }: { state: TaskbarState; apps: readonly DockApp[]; wallpaper: string | null; current: TaskbarLook | null; onPeek: (look: TaskbarLook | null) => void; onPick: (look: TaskbarLook) => void }) {
  const looks = looksFor(state.locked);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const peek = (look: TaskbarLook | null) => {
    if (timer.current) clearTimeout(timer.current);
    if (look) timer.current = setTimeout(() => onPeek(look), PEEK_AFTER);
    else onPeek(null);
  };
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  return (
    <div role="group" aria-label="Fertige Looks" onPointerLeave={() => peek(null)} className={cn("grid gap-2 pt-1 pb-4", looks.length === 4 ? "grid-cols-2" : "grid-cols-3")}>
      {looks.map((look) => {
        const worn = current?.id === look.id;
        return (
          <button
            key={look.id}
            type="button"
            aria-pressed={worn}
            onPointerEnter={() => peek(look)}
            onFocus={(event) => event.currentTarget.matches(":focus-visible") && peek(look)}
            onBlur={() => peek(null)}
            onClick={() => {
              peek(null);
              onPick(look);
            }}
            className={cn("group min-w-0 overflow-hidden rounded-[13px] border text-left transition-[border-color,transform,box-shadow] duration-200 ease-nova active:scale-[0.98]", worn ? "border-accent shadow-[0_0_0_1px_var(--color-accent)]" : "border-line hover:border-line-strong")}
          >
            <span aria-hidden className="block">
              <TaskbarMini values={{ ...state.values, ...look.values }} apps={apps} wallpaper={wallpaper} accent={state.accent} thumbnail />
            </span>
            <span className="block px-2 py-1.5">
              <span className="block truncate text-[12px] font-medium text-fg">{look.name}</span>
              <span className="block truncate text-[11px] text-fg-muted">{look.mood}</span>
            </span>
          </button>
        );
      })}
    </div>
  );
}

/** Something was written that the bar on the screen doesn't show yet. */
function Pending({ state, taskbar }: { state: TaskbarState; taskbar: ReturnType<typeof useWindowsTaskbar> }) {
  if (state.pending.length === 0) return null;
  return (
    <Note icon={RefreshCw} warn action={<RestartButton taskbar={taskbar} />}>
      Die neue Position zeigt sich erst, wenn die Leiste neu startet.
    </Note>
  );
}

/** Starts Explorer anew; always asks first. */
function RestartButton({ taskbar }: { taskbar: ReturnType<typeof useWindowsTaskbar> }) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <Button size="sm" disabled={taskbar.restarting} icon={<RefreshCw size={13} className={cn(taskbar.restarting && "animate-spin")} aria-hidden />} aria-haspopup="dialog" onClick={() => setAsking(true)}>
        {taskbar.restarting ? "Startet neu" : "Neu starten …"}
      </Button>
      <ConfirmDialog
        open={asking}
        title="Taskleiste neu starten?"
        description="Taskleiste und Desktop sind ein paar Sekunden weg und kommen von allein wieder. Offene Ordnerfenster schließen sich, und laufende Kopiervorgänge im Explorer brechen ab. Deine Programme bleiben offen."
        confirmLabel="Neu starten"
        cancelLabel="Abbrechen"
        onConfirm={taskbar.restart}
        onClose={() => setAsking(false)}
      />
    </>
  );
}

/** What Windows can't do, said plainly: who can, at what price, and NOVA's own way there. */
function MoreLook({ dock, onDock }: { dock: boolean; onDock: () => void }) {
  const [showing, setShowing] = useState(false);
  useEffect(() => {
    if (!showing) return;
    const timer = setTimeout(() => setShowing(false), DOCK_SECONDS * 1000);
    return () => clearTimeout(timer);
  }, [showing]);
  const show = () => {
    setShowing(true);
    previewDock(DOCK_SECONDS).catch((error: unknown) => {
      setShowing(false);
      notifyError("Das Dock ließ sich nicht zeigen", error);
    });
  };
  return (
    <section aria-labelledby="taskbar-more-look" className="mt-2 rounded-[16px] border border-line bg-white/[0.02] p-3.5">
      <h3 id="taskbar-more-look" className="text-[13px] font-medium text-fg">
        Mehr Look: klar, rund, schwebend
      </h3>
      <p className="mt-1 text-[12px] leading-relaxed text-fg-muted">Das braucht ein Programm, das sich direkt in Windows' Taskleiste einklinkt. Nach einem Windows-Update kann es jederzeit ausfallen.</p>
      <div className="mt-3 rounded-[13px] border border-accent/30 bg-accent/[0.07] p-3">
        <p className="text-[12.5px] leading-relaxed text-fg">{dock ? "Dein NOVA-Dock kann das schon, ganz ohne Eingriff in Windows." : "NOVAs Dock kann das auch, ganz ohne Eingriff in Windows."}</p>
        <div className="mt-2.5 flex flex-wrap gap-2">
          {!dock && (
            <Button size="sm" variant="primary" disabled={showing} icon={<Eye size={13} aria-hidden />} onClick={show}>
              {showing ? `Unten zu sehen, ${DOCK_SECONDS} Sekunden` : "So sieht es mit dem NOVA-Dock aus"}
            </Button>
          )}
          <Button size="sm" variant={dock ? "primary" : "ghost"} icon={<DockIcon size={14} aria-hidden />} onClick={onDock}>
            Dock gestalten
          </Button>
        </div>
      </div>
      <p className="mt-3 text-[11.5px] text-fg-subtle">Programme dafür, nicht von NOVA:</p>
      <div className="mt-1 flex flex-wrap gap-x-4 gap-y-1">
        <Outside onOpen={() => void openTaskbarPage("windhawk")} name="Windhawk" what="Formen und Farben" />
        <Outside onOpen={() => void openTaskbarPage("translucenttb")} name="TranslucentTB" what="nur durchsichtig" />
      </div>
    </section>
  );
}

/** A link to a page in the browser. */
function Outside({ name, what, onOpen }: { name: string; what: string; onOpen: () => void }) {
  return (
    <button type="button" onClick={onOpen} className="group flex items-center gap-1.5 py-1 text-[12px] text-fg-muted transition-colors hover:text-fg">
      <span className="font-medium text-fg underline decoration-line-strong underline-offset-3 group-hover:decoration-current">{name}</span>
      <span>{what}</span>
      <ExternalLink size={11} aria-hidden />
      <span className="sr-only">(öffnet im Browser)</span>
    </button>
  );
}

function Note({ icon: Icon, warn = false, action, children }: { icon: typeof Info; warn?: boolean; action?: ReactNode; children: ReactNode }) {
  return (
    <div role={warn ? "alert" : "note"} className={cn("mb-2.5 flex items-center gap-3 rounded-[14px] border py-2.5 pr-2.5 pl-3 text-[12px] leading-relaxed text-fg-muted", warn ? "border-warning/30 bg-warning/[0.07]" : "border-line bg-white/[0.03]")}>
      <Icon size={15} className={cn("shrink-0", warn ? "text-warning" : "text-accent-text")} aria-hidden />
      <div className="min-w-0 flex-1">{children}</div>
      {action}
    </div>
  );
}

function SmallButton({ onClick, external = false, children }: { onClick: () => void; external?: boolean; children: ReactNode }) {
  return (
    <Button size="sm" onClick={onClick}>
      {children}
      {external && <ExternalLink size={12} aria-hidden />}
    </Button>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="pt-3 pb-3.5">
      <h3 className="mb-3 text-[11px] font-medium tracking-[0.12em] text-fg-subtle uppercase">{title}</h3>
      <div className="divide-y divide-line">{children}</div>
    </section>
  );
}

/** Fine controls, folded away until asked for. */
function More({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="py-2">
      <button type="button" aria-expanded={open} onClick={() => setOpen((o) => !o)} className="flex items-center gap-1.5 rounded-full px-1 py-1 text-[12.5px] font-medium text-fg-muted transition-colors hover:text-fg">
        <ChevronDown size={14} className={cn("transition-transform duration-300 ease-nova", open && "rotate-180")} aria-hidden />
        {open ? "Weniger" : "Mehr einstellen"}
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }} className="overflow-hidden">
            {children}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** A piece of the bar in its colour, for the colour cards. */
function Swatch({ background, ink }: { background: string; ink: string }) {
  return (
    <span className="wtb-swatch">
      <span style={{ background, color: ink }}>
        <i />
        <i />
        <i />
      </span>
    </span>
  );
}
