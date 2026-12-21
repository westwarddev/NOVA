import { useQueryClient } from "@tanstack/react-query";
import { Check, FolderOpen, FolderPlus, Plus, Search, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { TidyIcon } from "@/components/icons";
import { Button, IconButton } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { SegmentedControl } from "@/components/ui/SegmentedControl";
import { Skeleton } from "@/components/ui/Skeleton";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import {
  addPlace,
  cancelDuplicates,
  count,
  type DuplicateGroup,
  DUPLICATES_KEY,
  type DuplicatesStatus,
  type LeftOver,
  openBin,
  PLACES_KEY,
  removeDuplicates,
  removePlace,
  showInExplorer,
  size,
  startDuplicates,
  TIDY_SCAN_KEY,
  useDuplicates,
  useTidyPlaces,
} from "./api";
import { suggestedTicks, tick } from "./model";
import { Calm, Detail, HEADING, pill, Problem, Progress, Result, stayed, Thumb, TICK } from "./parts";

const SIZES = [
  { value: 0, label: "Alle" },
  { value: 1, label: "Ab 1 MB" },
  { value: 100, label: "Ab 100 MB" },
] as const;

/** Groups shown at once. Only what the user can see is ever ticked or moved. */
const STEP = 30;

/** What the search is doing, in a few words; the overview uses them too. */
export function duplicatesWords(status: DuplicatesStatus): string {
  switch (status.phase) {
    case "idle":
      return "Noch nicht gesucht";
    case "looking":
    case "comparing":
      return status.paused ? "Pause, solange du spielst" : status.phase === "comparing" ? `Vergleicht: ${Math.round(percentOf(status))} %` : "Sucht gerade";
    case "removing":
      return "Legt Dateien in den Papierkorb";
    case "cancelled":
      return "Suche abgebrochen";
    case "done":
      return status.extraCount === 0 ? "Keine doppelten Dateien" : `${count(status.extraCount, "Datei", "Dateien")} zu viel · ${size(status.extraBytes)}`;
  }
}

const percentOf = (status: DuplicatesStatus) => (status.totalBytes > 0 ? (status.doneBytes / status.totalBytes) * 100 : 0);

/**
 * Identical files: NOVA looks (it never downloads anything and pauses for games), suggests which
 * one stays and says why, and the user decides. The others only ever go to the Recycle Bin.
 */
export function Duplicates({ onBack }: { onBack: () => void }) {
  const queryClient = useQueryClient();
  const query = useDuplicates();
  const status = query.data;
  const [again, setAgain] = useState(false);
  const [result, setResult] = useState<{ files: number; bytes: number; left: LeftOver[] } | null>(null);
  const refresh = () => queryClient.invalidateQueries({ queryKey: DUPLICATES_KEY });

  const start = async (places: string[], leastMb: number) => {
    try {
      await startDuplicates(places, leastMb);
      setResult(null);
      setAgain(false);
      await refresh();
    } catch (error) {
      notifyError("Die Suche ließ sich nicht starten", error);
    }
  };

  const remove = async (ids: string[]) => {
    try {
      setResult(await removeDuplicates(ids));
    } catch (error) {
      notifyError("Nichts wurde verschoben", error);
    }
    await refresh();
    void queryClient.invalidateQueries({ queryKey: TIDY_SCAN_KEY });
  };

  const running = status?.phase === "looking" || status?.phase === "comparing";
  const found = status?.phase === "done" || status?.phase === "removing";
  const asking = !!status && !running && (again || !found);

  return (
    <Detail
      title="Doppelte Dateien"
      description="Dateien, die Bit für Bit gleich sind und mehrfach auf deinem PC liegen. NOVA schaut nur; was weg soll, entscheidest du."
      onBack={onBack}
      actions={
        found &&
        !again && (
          <Button size="sm" icon={<Search size={14} aria-hidden />} onClick={() => setAgain(true)}>
            Neue Suche
          </Button>
        )
      }
    >
      {result && result.files + result.left.length > 0 && (
        <Result
          icon={Check}
          title={result.files > 0 ? `${count(result.files, "Datei liegt", "Dateien liegen")} im Papierkorb` : "Nichts wurde verschoben"}
          text={result.files > 0 ? `${size(result.bytes)} werden frei, sobald du ihn leerst. Bis dahin kannst du alles zurückholen.` : undefined}
          action={
            result.files > 0 && (
              <Button size="sm" onClick={() => void openBin().catch((error) => notifyError("Der Papierkorb ließ sich nicht öffnen", error))}>
                Im Papierkorb ansehen
              </Button>
            )
          }
          left={result.left}
          leftTitle={stayed}
        />
      )}
      {query.isError ? (
        <Problem error={query.error} onRetry={() => void query.refetch()} />
      ) : !status ? (
        <Skeleton className="h-[220px] rounded-widget" />
      ) : asking ? (
        <Setup cancelled={status.phase === "cancelled"} onStart={start} onCancel={again ? () => setAgain(false) : undefined} />
      ) : running ? (
        <Progress
          title={status.phase === "looking" ? "NOVA schaut sich um" : "NOVA vergleicht"}
          text={status.phase === "looking" ? `${count(status.files, "Datei", "Dateien")} angeschaut` : `${size(status.doneBytes)} von ${size(status.totalBytes)} verglichen`}
          percent={status.phase === "looking" ? null : percentOf(status)}
          paused={status.paused}
          onCancel={() => void cancelDuplicates().then(refresh)}
        />
      ) : status.groups.length === 0 ? (
        <Calm icon={TidyIcon} title="Alles sauber">
          {result ? "Mehr gleiche Dateien gibt es hier nicht." : `NOVA hat ${count(status.files, "Datei", "Dateien")} angeschaut. Keine davon liegt doppelt herum.`}
        </Calm>
      ) : (
        // A new result starts with fresh ticks: the ids are new, too.
        <Groups key={status.groups[0]!.id} status={status} onRemove={remove} />
      )}
      {found && !asking && status.cloud > 0 && (
        <p className="mt-4 text-[12.5px] text-fg-subtle">{count(status.cloud, "Datei liegt", "Dateien liegen")} nur in der Cloud. Die lässt NOVA aus, damit nichts heruntergeladen wird.</p>
      )}
    </Detail>
  );
}

/** Where to look and how small a file may be. */
function Setup({ cancelled, onStart, onCancel }: { cancelled: boolean; onStart: (places: string[], leastMb: number) => Promise<void>; onCancel?: () => void }) {
  const queryClient = useQueryClient();
  const query = useTidyPlaces();
  const places = query.data?.folders ?? [];
  const [without, setWithout] = useState<ReadonlySet<string>>(new Set());
  const [leastMb, setLeastMb] = useState<number>(1);
  const [starting, setStarting] = useState(false);
  const chosen = places.filter((place) => !without.has(place.id)).map((place) => place.id);

  const toggle = (id: string) =>
    setWithout((before) => {
      const next = new Set(before);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  const change = async (what: () => Promise<unknown>, failed: string) => {
    try {
      await what();
      await queryClient.invalidateQueries({ queryKey: PLACES_KEY });
    } catch (error) {
      notifyError(failed, error);
    }
  };

  return (
    <section aria-label="Suche einstellen" className="glass-strong rounded-widget p-6">
      {cancelled && <p className="mb-5 text-[13px] text-fg-muted">Die letzte Suche hast du abgebrochen. Nichts wurde verändert.</p>}
      <h2 className={HEADING}>Wo soll NOVA suchen?</h2>
      <div role="group" aria-label="Ordner" className="mt-3 flex flex-wrap gap-2">
        {query.isPending && [0, 1, 2, 3, 4, 5].map((index) => <Skeleton key={index} className="h-9 w-28 rounded-full" />)}
        {places.map((place) => {
          const on = !without.has(place.id);
          return (
            <span key={place.id} className="relative inline-flex">
              <button type="button" aria-pressed={on} onClick={() => toggle(place.id)} className={cn(pill(on), place.own && "pr-9")}>
                {on ? <Check size={13} strokeWidth={3} aria-hidden className="text-accent-text" /> : <Plus size={13} strokeWidth={2.5} aria-hidden className="text-fg-subtle" />}
                {place.name}
              </button>
              {place.own && (
                <IconButton label={`${place.name} aus der Auswahl nehmen`} size="sm" className="absolute top-1 right-1" onClick={() => void change(() => removePlace(place.id), "Der Ordner ließ sich nicht entfernen")}>
                  <X size={13} aria-hidden />
                </IconButton>
              )}
            </span>
          );
        })}
        <Button variant="ghost" icon={<FolderPlus size={15} aria-hidden />} className="h-9 text-[13px]" onClick={() => void change(addPlace, "Diesen Ordner kann NOVA nicht nehmen")}>
          Anderer Ordner
        </Button>
      </div>
      <h2 className={cn(HEADING, "mt-7 mb-3")}>Wie groß?</h2>
      <SegmentedControl label="Dateigröße" value={leastMb} options={SIZES} onChange={setLeastMb} />
      <div className="mt-7 flex flex-wrap items-center justify-between gap-5 border-t border-line pt-5">
        <p className="max-w-[560px] text-[12.5px] leading-relaxed text-fg-subtle">NOVA liest leise im Hintergrund und macht Pause, solange du spielst. Dateien, die nur in der Cloud liegen, lädt es nicht herunter.</p>
        <div className="flex gap-2">
          {onCancel && (
            <Button variant="ghost" onClick={onCancel}>
              Zurück zum Ergebnis
            </Button>
          )}
          <Button
            variant="primary"
            icon={<Search size={15} aria-hidden />}
            disabled={chosen.length === 0 || starting}
            onClick={() => {
              setStarting(true);
              void onStart(chosen, leastMb).finally(() => setStarting(false));
            }}
          >
            Suche starten
          </Button>
        </div>
      </div>
    </section>
  );
}

function Groups({ status, onRemove }: { status: DuplicatesStatus; onRemove: (ids: string[]) => Promise<void> }) {
  const [shown, setShown] = useState(STEP);
  const groups = status.groups.slice(0, shown);
  const [ticked, setTicked] = useState<ReadonlySet<string>>(() => suggestedTicks(status.groups));
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const chosen = groups.flatMap((group) => group.files.filter((file) => ticked.has(file.id)).map((file) => ({ id: file.id, bytes: group.bytes })));
  const bytes = chosen.reduce((sum, file) => sum + file.bytes, 0);
  const more = status.groups.length - groups.length;

  return (
    <>
      <p className="mb-4 text-[13px] text-fg-muted">
        <span className="text-fg tabular-nums">{count(status.groupCount, "Datei liegt", "Dateien liegen")}</span> mehrfach herum, die Kopien brauchen <span className="text-fg tabular-nums">{size(status.extraBytes)}</span>. Angehakt ist, was weg kann; eine bleibt immer.
      </p>
      <ul className="space-y-3">
        {groups.map((group) => (
          <GroupCard key={group.id} group={group} ticked={ticked} disabled={busy} onTick={(id) => setTicked((before) => tick(group, before, id))} />
        ))}
      </ul>
      {more > 0 && (
        <div className="mt-4 text-center">
          <Button size="sm" onClick={() => setShown(shown + STEP)}>
            Mehr zeigen ({more} weitere)
          </Button>
        </div>
      )}
      <div className="glass-strong sticky bottom-5 z-10 mt-5 flex items-center justify-between gap-5 rounded-full py-2.5 pr-2.5 pl-6">
        <p aria-live="polite" className="text-[13px] text-fg-muted tabular-nums">
          {chosen.length > 0 ? (
            <>
              <span className="font-medium text-fg">{count(chosen.length, "Datei", "Dateien")}</span> ausgewählt · {size(bytes)}
            </>
          ) : (
            "Nichts ausgewählt"
          )}
        </p>
        <Button variant="primary" icon={<Trash2 size={15} aria-hidden />} disabled={chosen.length === 0 || busy} onClick={() => setAsking(true)}>
          {busy ? "Moment …" : "In den Papierkorb"}
        </Button>
      </div>
      <ConfirmDialog
        open={asking}
        title={chosen.length === 1 ? "Eine Datei in den Papierkorb legen?" : `${count(chosen.length, "Datei", "Dateien")} in den Papierkorb legen?`}
        description={`Das sind ${size(bytes)}. Von jeder bleibt mindestens eine, und NOVA prüft direkt vorher noch einmal, dass sie wirklich gleich sind. Aus dem Papierkorb kannst du alles zurückholen.`}
        confirmLabel="In den Papierkorb"
        cancelLabel="Abbrechen"
        onConfirm={() => {
          setBusy(true);
          void onRemove(chosen.map((file) => file.id)).finally(() => setBusy(false));
        }}
        onClose={() => setAsking(false)}
      />
    </>
  );
}

function GroupCard({ group, ticked, disabled, onTick }: { group: DuplicateGroup; ticked: ReadonlySet<string>; disabled: boolean; onTick: (id: string) => void }) {
  const first = group.files.find((file) => file.keep) ?? group.files[0]!;
  const goes = group.files.filter((file) => ticked.has(file.id)).length;
  return (
    <li className="glass flex gap-5 rounded-widget p-4">
      <Thumb part="duplicates" id={first.id} kind={group.kind} className="size-[88px] rounded-[14px]" />
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline justify-between gap-4">
          <h3 className="truncate text-[14px] font-semibold text-fg" title={first.name}>
            {first.name}
          </h3>
          <span className="shrink-0 text-[12.5px] text-fg-muted tabular-nums">
            {group.files.length} × {size(group.bytes)}
            {goes > 0 && <span className="text-fg"> · {size(goes * group.bytes)} frei</span>}
          </span>
        </div>
        <ul className="mt-1.5 divide-y divide-line">
          {group.files.map((file) => {
            const going = ticked.has(file.id);
            const note = file.keep && !going ? group.reason : going ? null : file.hint;
            return (
              <li key={file.id} className="flex items-center gap-3 py-1.5">
                <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-3">
                  <input type="checkbox" className={TICK} checked={going} disabled={disabled} aria-label={`${file.name} in ${file.folder} in den Papierkorb legen`} onChange={() => onTick(file.id)} />
                  <span className="min-w-0 flex-1">
                    <span className={cn("block truncate text-[12.5px]", going ? "text-fg-muted" : "text-fg")} title={`${file.folder} › ${file.name}`}>
                      {file.folder} <span className="text-fg-subtle">› {file.name}</span>
                    </span>
                    {note && <span className="block truncate text-[11.5px] text-fg-subtle">{note}</span>}
                  </span>
                </label>
                {file.modifiedMs !== null && <span className="w-[92px] shrink-0 text-right text-[11.5px] text-fg-subtle tabular-nums">{new Date(file.modifiedMs).toLocaleDateString("de-DE", { day: "2-digit", month: "2-digit", year: "numeric" })}</span>}
                <span className={cn("w-[96px] shrink-0 text-right text-[11.5px] font-medium", going ? "text-fg-subtle" : "text-success")}>{going ? "Papierkorb" : "Bleibt"}</span>
                <IconButton label={`${file.name} in ${file.folder} im Explorer zeigen`} size="sm" onClick={() => void showInExplorer("duplicates", file.id).catch((error) => notifyError("Der Ordner ließ sich nicht öffnen", error))}>
                  <FolderOpen size={14} aria-hidden />
                </IconButton>
              </li>
            );
          })}
        </ul>
      </div>
    </li>
  );
}

/** Looks again as soon as a search that ran before ends, so the overview's line is right. */
export function useDuplicatesEnd(phase: DuplicatesStatus["phase"] | undefined, then: () => void) {
  useEffect(() => {
    if (phase === "done") then();
    // Only the phase matters; `then` is a fresh function each time.
  }, [phase]);
}
