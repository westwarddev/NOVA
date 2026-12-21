import { useQueryClient } from "@tanstack/react-query";
import { BrushCleaning, CalendarClock, ChevronRight, Copy, Download, HardDrive, type LucideIcon, RefreshCw, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useSpot } from "@/app/spot";
import { DesktopIcon, PowerIcon, TidyIcon, TrashIcon } from "@/components/icons";
import { Page, PageHeader } from "@/components/layout/PageHeader";
import { Button, IconButton } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Dialog } from "@/components/ui/Dialog";
import { Skeleton } from "@/components/ui/Skeleton";
import { notify, notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { NativeUnavailableError } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import {
  CANCELLED,
  clearGroup,
  clearWindowsTempAsAdmin,
  count,
  DEFAULT_AGE,
  dismissReport,
  momentWords,
  REGULAR_KEY,
  regularWords,
  type RegularView,
  size,
  TIDY_SCAN_KEY,
  type TidyGroup,
  type TidyGroupId,
  type TidyScan,
  useDesktopPlan,
  useDuplicates,
  useRegular,
  useTidyPlaces,
  useTidyScan,
} from "./api";
import { DesktopTidy } from "./DesktopTidy";
import { Downloads } from "./Downloads";
import { Duplicates, duplicatesWords } from "./Duplicates";
import { capital, GROUPS, Leftovers } from "./Leftovers";
import { HEADING, Problem, TICK, type View, VIEWS } from "./parts";
import { Regular } from "./Regular";
import { Space } from "./Space";
import { Startup, startupWords } from "./Startup";

/** Something the page asks before it does it. */
interface Question {
  title: string;
  description: string;
  confirmLabel: string;
  run: () => void;
}

/** One accent, four strengths: the bar and its legend share them. */
const TONES = ["bg-accent", "bg-accent/70", "bg-accent/45", "bg-accent/25"];

/**
 * Aufräumen (NOVA 2.0): one number, one button, and every part of it in one line; the rest
 * opens on a click. Looking changes nothing. Clearing asks first, every time, and can only take
 * the four groups the Rust side knows (`tidyup.rs`). Duplicates go to the Recycle Bin, files
 * from the desktop can be brought back, and the storage view only looks.
 */
export default function CleanupPage() {
  const scan = useTidyScan();
  const queryClient = useQueryClient();
  const [view, setView] = useState<View>("overview");
  const from = useRef<View>("overview");
  // The question stays while its dialog fades out; `asking` is whether it shows.
  const [question, setQuestion] = useState<Question | null>(null);
  const [asking, setAsking] = useState(false);
  const ask = (next: Question) => {
    setQuestion(next);
    setAsking(true);
  };
  const [clearing, setClearing] = useState<TidyGroupId | null>(null);

  const open = (next: View) => {
    from.current = view;
    setView(next);
  };
  const back = () => open("overview");
  // "Doppelte Dateien finden" in the command palette or the dock's search: straight to that part.
  useSpot("cleanup", (part) => {
    const asked = VIEWS.find((known) => known === part);
    if (asked) open(asked);
  });

  const clear = async (group: TidyGroup) => {
    const { label, verb, done } = GROUPS[group.id];
    setClearing(group.id);
    try {
      const freed = await clearGroup(group.id);
      notify(`${label} ${done}`, { kind: "success", body: freed > 0 ? `${size(freed)} freigegeben` : "Es ließ sich nichts löschen: Die Dateien werden gerade benutzt." });
    } catch (error) {
      notifyError(`${label} ${verb} hat nicht geklappt`, error);
    } finally {
      setClearing(null);
      await queryClient.invalidateQueries({ queryKey: TIDY_SCAN_KEY });
    }
  };

  /** Windows' own temporary folder: Windows asks for administrator rights, then a second NOVA clears it. */
  const clearAsAdmin = async () => {
    setClearing("windows_temp");
    try {
      const freed = await clearWindowsTempAsAdmin();
      notify("Windows-Reste gelöscht", { kind: "success", body: freed > 0 ? `Rund ${size(freed)} freigegeben` : "Dort lag nichts, das älter als ein Tag ist." });
    } catch (error) {
      if (error instanceof Error && error.message === CANCELLED) notify("Abgebrochen", { body: "Du hast Windows' Frage mit Nein beantwortet. Nichts wurde gelöscht." });
      else notifyError("Windows-Reste löschen hat nicht geklappt", error);
    } finally {
      setClearing(null);
      await queryClient.invalidateQueries({ queryKey: TIDY_SCAN_KEY });
    }
  };

  const askToClear = (group: TidyGroup) => {
    const { label, verb, unit, warning } = GROUPS[group.id];
    ask({ title: `${label} ${verb}?`, description: warning(count(group.items, ...unit), size(group.bytes)), confirmLabel: capital(verb), run: () => void clear(group) });
  };

  const askToClearAsAdmin = () =>
    ask({
      title: "Windows-Reste als Administrator löschen?",
      description:
        "Windows fragt dich gleich, ob NOVA das darf. Danach löscht NOVA in Windows' eigenem Temp-Ordner alles, was älter als ein Tag ist und nicht benutzt wird. Das lässt sich nicht rückgängig machen.",
      confirmLabel: "Weiter",
      run: () => void clearAsAdmin(),
    });

  // Only what this page can name: a group a newer backend adds stays out until it has words here.
  const groups = scan.data?.groups.filter((group) => group.id in GROUPS) ?? [];

  return (
    <Page>
      {view === "overview" || !scan.data ? (
        <Overview scan={scan} groups={groups} from={from.current} onOpen={open} />
      ) : view === "leftovers" ? (
        <Leftovers groups={groups} clearing={clearing} onAsk={askToClear} onAskAdmin={askToClearAsAdmin} onBack={back} />
      ) : view === "duplicates" ? (
        <Duplicates onBack={back} />
      ) : view === "desktop" ? (
        <DesktopTidy onBack={back} />
      ) : view === "space" ? (
        <Space onBack={back} onOpen={open} />
      ) : view === "startup" ? (
        <Startup apps={scan.data.startup} onBack={back} />
      ) : view === "downloads" ? (
        <Downloads scan={scan.data} onBack={back} />
      ) : (
        <Regular onBack={back} />
      )}

      <ConfirmDialog
        open={asking}
        danger
        title={question?.title ?? ""}
        description={question?.description ?? ""}
        confirmLabel={question?.confirmLabel ?? ""}
        cancelLabel="Abbrechen"
        onConfirm={() => question?.run()}
        onClose={() => setAsking(false)}
      />
    </Page>
  );
}

function Overview({ scan, groups, from, onOpen }: { scan: ReturnType<typeof useTidyScan>; groups: TidyGroup[]; from: View; onOpen: (view: View) => void }) {
  const unavailable = scan.error instanceof NativeUnavailableError;
  const regular = useRegular().data;

  return (
    <>
      <PageHeader
        title="Aufräumen"
        description="Platz schaffen und Ordnung halten. An deine Dateien geht NOVA nie, ohne dich vorher zu fragen."
        actions={
          !unavailable && (
            <Button size="sm" icon={<RefreshCw size={14} aria-hidden className={cn(scan.isFetching && "animate-spin motion-reduce:animate-none")} />} disabled={scan.isFetching} onClick={() => void scan.refetch()}>
              {scan.isFetching ? "Prüfe …" : "Neu prüfen"}
            </Button>
          )
        }
      />
      {scan.data ? (
        <>
          {regular?.report && <Report report={regular.report} onOpen={onOpen} />}
          <Summary scan={scan.data} groups={groups} />
          <Parts scan={scan.data} groups={groups} regular={regular} from={from} onOpen={onOpen} />
        </>
      ) : scan.isError ? (
        <Problem error={scan.error} onRetry={() => void scan.refetch()} />
      ) : (
        <Loading />
      )}
    </>
  );
}

/** What the weekly round found, until the user has seen it. */
function Report({ report, onOpen }: { report: NonNullable<RegularView["report"]>; onOpen: (view: View) => void }) {
  const queryClient = useQueryClient();
  const use24Hour = useSettings((s) => s.use24HourClock);
  const found: { text: string; view: View }[] = [
    ...(report.duplicateFiles > 0 ? [{ text: `${count(report.duplicateFiles, "doppelte Datei", "doppelte Dateien")} (${size(report.duplicateBytes)})`, view: "duplicates" as const }] : []),
    ...(report.desktopFiles > 0 ? [{ text: `${count(report.desktopFiles, "Datei", "Dateien")} auf dem Desktop`, view: "desktop" as const }] : []),
    ...(report.leftoverBytes > 0 ? [{ text: `${size(report.leftoverBytes)} in Papierkorb und Downloads`, view: "leftovers" as const }] : []),
  ];
  const dismiss = async () => {
    queryClient.setQueryData<RegularView>(REGULAR_KEY, (view) => view && { ...view, report: null });
    await dismissReport().catch((error) => notifyError("Das ließ sich nicht schließen", error));
  };

  return (
    <section aria-label="Letzte Runde" className="glass mb-4 flex items-center gap-4 rounded-widget py-3.5 pr-3 pl-5">
      <TidyIcon size={18} aria-hidden className="shrink-0 text-accent-text" />
      <div className="min-w-0 flex-1 text-[13px]">
        <p className="text-fg">
          Letzte Runde: {momentWords(report.at, new Date(), use24Hour)}
          {report.freedBytes > 0 && ` · ${size(report.freedBytes)} freigegeben`}
        </p>
        {found.length > 0 && (
          <p className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-[12.5px] text-fg-muted">
            Aufgefallen:
            {found.map((part) => (
              <button key={part.view} type="button" onClick={() => onOpen(part.view)} className="rounded-full border border-line bg-white/[0.04] px-2.5 py-0.5 text-fg hover:border-line-strong hover:bg-white/[0.08]">
                {part.text}
              </button>
            ))}
          </p>
        )}
      </div>
      <IconButton label="Verstanden" size="sm" onClick={() => void dismiss()}>
        <X size={15} aria-hidden />
      </IconButton>
    </section>
  );
}

/** The one number that matters, what it is made of, and the one button. */
function Summary({ scan, groups }: { scan: TidyScan; groups: TidyGroup[] }) {
  const [choosing, setChoosing] = useState(false);
  const total = groups.reduce((sum, group) => sum + group.bytes, 0);
  const filled = groups.filter((group) => group.bytes > 0);

  return (
    <section aria-label="Überblick" className="glass-strong mb-4 flex flex-col gap-7 rounded-widget p-6 min-[940px]:flex-row min-[940px]:items-center min-[940px]:gap-10">
      <div className="min-w-0 flex-1">
        <p className={HEADING}>Sofort frei</p>
        <p className="mt-2 text-[58px] leading-none font-extralight tracking-[-0.035em] text-fg tabular-nums">{size(total)}</p>
        <p className="mt-3 text-[13px] leading-relaxed text-fg-muted">{total > 0 ? "So viel liegt herum, das niemand mehr braucht." : "Hier liegt nichts herum. Alles sauber."}</p>
        {total > 0 && (
          <Button variant="primary" className="mt-5" icon={<BrushCleaning size={16} aria-hidden />} onClick={() => setChoosing(true)}>
            Jetzt aufräumen
          </Button>
        )}
      </div>

      <div className="w-full min-[940px]:w-[48%]">
        <div
          role="img"
          aria-label={filled.length > 0 ? `Anteile: ${filled.map((group) => `${GROUPS[group.id].label} ${size(group.bytes)}`).join(", ")}` : "Nichts zu leeren"}
          className="flex h-2.5 gap-[3px] overflow-hidden rounded-full bg-white/[0.06]"
        >
          {groups.map((group, index) => group.bytes > 0 && <span key={group.id} className={cn("min-w-1.5 rounded-full", TONES[index % TONES.length])} style={{ flexGrow: group.bytes, flexBasis: 0 }} />)}
        </div>
        <ul className="mt-4 grid grid-cols-1 gap-x-6 gap-y-2 min-[1200px]:grid-cols-2">
          {groups.map((group, index) => (
            <li key={group.id} className="flex items-center gap-2 text-[12.5px]">
              <span aria-hidden className={cn("size-2 shrink-0 rounded-full", TONES[index % TONES.length])} />
              <span className="min-w-0 flex-1 truncate text-fg-muted">{GROUPS[group.id].label}</span>
              <span className="shrink-0 text-fg tabular-nums">{size(group.bytes)}</span>
            </li>
          ))}
        </ul>
        <p className="mt-4 border-t border-line pt-3 text-[12.5px] text-fg-subtle">
          Frei auf dem Windows-Laufwerk: <span className="text-fg-muted tabular-nums">{size(scan.freeBytes)}</span>
        </p>
      </div>
      <Choose open={choosing} groups={filled} onClose={() => setChoosing(false)} />
    </section>
  );
}

/** Which of the groups go now. The Recycle Bin isn't ticked: there the user may still look for something. */
function Choose({ open, groups, onClose }: { open: boolean; groups: TidyGroup[]; onClose: () => void }) {
  const queryClient = useQueryClient();
  const [ticks, setTicks] = useState<Partial<Record<TidyGroupId, boolean>>>({});
  const on = (id: TidyGroupId) => ticks[id] ?? id !== "recycle_bin";
  const chosen = groups.filter((group) => on(group.id));
  const bytes = chosen.reduce((sum, group) => sum + group.bytes, 0);

  const run = async () => {
    onClose();
    let freed = 0;
    for (const group of chosen) {
      try {
        freed += await clearGroup(group.id);
      } catch (error) {
        notifyError(`${GROUPS[group.id].label} ${GROUPS[group.id].verb} hat nicht geklappt`, error);
      }
    }
    if (freed > 0) notify("Aufgeräumt", { kind: "success", body: `${size(freed)} freigegeben` });
    else notify("Es ließ sich nichts löschen", { body: "Die Dateien werden gerade benutzt. Versuch es später noch einmal." });
    await queryClient.invalidateQueries({ queryKey: TIDY_SCAN_KEY });
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      title="Was soll weg?"
      description="NOVA löscht das endgültig. Was jünger als ein Tag ist oder gerade benutzt wird, bleibt liegen."
      footer={
        <>
          <Button size="sm" variant="ghost" onClick={onClose} data-autofocus>
            Abbrechen
          </Button>
          <Button size="sm" variant="danger" disabled={chosen.length === 0} onClick={() => void run()}>
            {chosen.length === 0 ? "Nichts ausgewählt" : `${size(bytes)} löschen`}
          </Button>
        </>
      }
    >
      <ul className="divide-y divide-line">
        {groups.map((group) => {
          const { label, unit, icon: Icon } = GROUPS[group.id];
          return (
            <li key={group.id}>
              <label className="flex cursor-pointer items-center gap-3.5 py-3">
                <input type="checkbox" className={TICK} checked={on(group.id)} aria-label={label} onChange={() => setTicks({ ...ticks, [group.id]: !on(group.id) })} />
                <Icon size={17} strokeWidth={1.8} aria-hidden className="shrink-0 text-accent-text" />
                <span className="min-w-0 flex-1">
                  <span className="block text-[13.5px] font-medium text-fg">{label}</span>
                  <span className="block text-[12px] text-fg-subtle">{group.id === "recycle_bin" ? `${count(group.items, ...unit)}, danach nicht mehr wiederherstellbar` : count(group.items, ...unit)}</span>
                </span>
                <span className="shrink-0 text-[13px] text-fg tabular-nums">{size(group.bytes)}</span>
              </label>
            </li>
          );
        })}
      </ul>
    </Dialog>
  );
}

interface PartInfo {
  view: View;
  icon: LucideIcon;
  title: string;
  /** How it stands, in one line; while nobody knows yet, what it is for. */
  state: string;
  /** Something here is worth a look. */
  lit?: boolean;
}

/** Everything else, one line each. */
function Parts({ scan, groups, regular, from, onOpen }: { scan: TidyScan; groups: TidyGroup[]; regular: RegularView | undefined; from: View; onOpen: (view: View) => void }) {
  const list = useRef<HTMLUListElement>(null);
  const duplicates = useDuplicates().data;
  const desktop = useDesktopPlan(DEFAULT_AGE).data;
  const drives = useTidyPlaces().data?.drives;
  const use24Hour = useSettings((s) => s.use24HourClock);
  // Back from a part: the keyboard goes on at the line it left.
  useEffect(() => {
    if (from !== "overview") list.current?.querySelector<HTMLElement>(`[data-part="${from}"]`)?.focus();
  }, [from]);

  const total = groups.reduce((sum, group) => sum + group.bytes, 0);
  const closed = groups.some((group) => !group.readable && group.items === 0);
  const drive = drives?.[0];
  const parts: PartInfo[] = [
    { view: "leftovers", icon: TrashIcon, title: "Reste und Papierkorb", state: total > 0 ? `${size(total)} können weg` : closed ? "Sauber, soweit NOVA schauen darf" : "Alles sauber", lit: total > 0 },
    { view: "duplicates", icon: Copy, title: "Doppelte Dateien", state: duplicates ? duplicatesWords(duplicates) : "Gleiche Dateien finden", lit: duplicates?.phase === "done" && duplicates.extraCount > 0 },
    { view: "desktop", icon: DesktopIcon, title: "Desktop", state: desktop ? (desktop.count > 0 ? `${count(desktop.count, "Datei lässt", "Dateien lassen")} sich einsortieren` : "Aufgeräumt") : "Dateien in deine Ordner einsortieren", lit: !!desktop && desktop.count > 0 },
    { view: "space", icon: HardDrive, title: "Speicher", state: drive ? `${size(drive.freeBytes)} von ${size(drive.totalBytes)} frei${drives.length > 1 ? ` · ${drives.length} Laufwerke` : ""}` : "Sehen, was den Platz braucht" },
    { view: "startup", icon: PowerIcon, title: "Startet mit Windows", state: scan.startup.length > 0 ? startupWords(scan.startup) : "Nichts startet von selbst" },
    { view: "downloads", icon: Download, title: "Downloads", state: downloadsWords(scan), lit: scan.installerBytes > 0 || scan.largeOld.length > 0 },
    { view: "regular", icon: CalendarClock, title: "Regelmäßig", state: regular ? (regular.running ? "NOVA räumt gerade auf" : regularWords(regular, use24Hour)) : "Einmal pro Woche von selbst" },
  ];

  return (
    <ul ref={list} className="grid grid-cols-1 gap-3 min-[900px]:grid-cols-2">
      {parts.map(({ view, icon: Icon, title, state, lit }) => (
        <li key={view} className="last:odd:min-[900px]:col-span-2">
          <button
            type="button"
            data-part={view}
            onClick={() => onOpen(view)}
            className="glass group flex w-full items-center gap-4 rounded-widget p-4 text-left transition-[background-color,transform] duration-200 ease-nova hover:bg-white/[0.06] active:scale-[0.99]"
          >
            <span className={cn("flex size-11 shrink-0 items-center justify-center rounded-[14px] border", lit ? "border-accent/30 bg-accent/15 text-accent-text" : "border-line bg-white/[0.04] text-fg-muted")}>
              <Icon size={19} strokeWidth={1.8} aria-hidden />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-[14px] font-semibold text-fg">{title}</span>
              <span className="block truncate text-[12.5px] text-fg-muted tabular-nums">{state}</span>
            </span>
            <ChevronRight size={17} aria-hidden className="shrink-0 text-fg-subtle transition-transform duration-200 ease-nova group-hover:translate-x-0.5 group-hover:text-fg-muted" />
          </button>
        </li>
      ))}
    </ul>
  );
}

function downloadsWords(scan: TidyScan): string {
  const parts = [scan.installerBytes > 0 && `${size(scan.installerBytes)} Installationsdateien`, scan.largeOld.length > 0 && count(scan.largeOld.length, "große alte Datei", "große alte Dateien")].filter(Boolean);
  return parts.length > 0 ? parts.join(" · ") : "Nichts fällt auf";
}

function Loading() {
  return (
    <div role="status" aria-label="NOVA schaut nach, was herumliegt">
      <Skeleton className="mb-4 h-[222px] rounded-widget" />
      <div className="grid grid-cols-1 gap-3 min-[900px]:grid-cols-2">
        {[0, 1, 2, 3, 4, 5].map((index) => (
          <Skeleton key={index} className="h-[78px] rounded-widget" />
        ))}
      </div>
    </div>
  );
}
