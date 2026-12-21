import { useQueryClient } from "@tanstack/react-query";
import { ArrowRight, ChevronRight, FolderOpen, HardDrive, RefreshCw } from "lucide-react";
import { Fragment, type ReactNode, useState } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import { MeterBar } from "@/components/ui/Meter";
import { Skeleton } from "@/components/ui/Skeleton";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { cancelSpace, count, showInExplorer, size, SPACE_KEY, type SpaceAction, type SpaceEntry, startSpace, useSpace, useSpaceFolder, useTidyPlaces } from "./api";
import { treemap } from "./model";
import { Detail, HEADING, KindIcon, pill, Problem, Progress, type View } from "./parts";

/** What NOVA can do about a folder, and where on the page that happens. */
const ACTIONS: Record<SpaceAction, { label: string; view: View }> = {
  temp: { label: "Aufräumen", view: "leftovers" },
  windows_temp: { label: "Aufräumen", view: "leftovers" },
  crash_dumps: { label: "Aufräumen", view: "leftovers" },
  recycle_bin: { label: "Leeren", view: "leftovers" },
  desktop: { label: "Einsortieren", view: "desktop" },
  downloads: { label: "Ansehen", view: "downloads" },
  duplicates: { label: "Doppelte suchen", view: "duplicates" },
};

/** Explorer's German names for Windows' own folders, and words for files nobody knows by name. */
const KNOWN: Record<string, string> = {
  "$Recycle.Bin": "Papierkorb",
  Users: "Benutzer",
  "Program Files": "Programme",
  "Program Files (x86)": "Programme (x86)",
  ProgramData: "Programmdaten",
  "pagefile.sys": "Auslagerungsdatei (pagefile.sys)",
  "hiberfil.sys": "Ruhezustand (hiberfil.sys)",
  "swapfile.sys": "Auslagerungsdatei (swapfile.sys)",
};
const known = (name: string) => KNOWN[name] ?? name;

/** Tiles in the map; everything after that is one tile. */
const TILES = 14;

/** What takes the space: pick a drive or folder, then walk down. This view never changes anything. */
export function Space({ onBack, onOpen }: { onBack: () => void; onOpen: (view: View) => void }) {
  const queryClient = useQueryClient();
  const query = useSpace();
  const status = query.data;
  const [choosing, setChoosing] = useState(false);
  const [at, setAt] = useState<string | null>(null);

  const start = async (id: string) => {
    try {
      await startSpace(id);
      queryClient.removeQueries({ queryKey: [...SPACE_KEY, "folder"] });
      setAt(null);
      setChoosing(false);
      await queryClient.invalidateQueries({ queryKey: SPACE_KEY });
    } catch (error) {
      notifyError("NOVA konnte nicht nachschauen", error);
    }
  };

  const done = status?.phase === "done" && !choosing;
  return (
    <Detail
      title="Speicher"
      description="Welche Ordner und Dateien am meisten Platz brauchen. Hier wird nur geschaut, nichts verändert."
      onBack={onBack}
      actions={
        done && (
          <>
            <Button size="sm" icon={<RefreshCw size={14} aria-hidden />} onClick={() => status.root && void start(status.root)}>
              Neu prüfen
            </Button>
            <Button size="sm" icon={<HardDrive size={14} aria-hidden />} onClick={() => setChoosing(true)}>
              Anderer Ort
            </Button>
          </>
        )
      }
    >
      {query.isError ? (
        <Problem error={query.error} onRetry={() => void query.refetch()} />
      ) : !status ? (
        <Skeleton className="h-[260px] rounded-widget" />
      ) : status.phase === "looking" ? (
        <Progress
          title={`NOVA schaut sich „${status.rootName ?? "den Ordner"}“ an`}
          text={`${size(status.bytes)} in ${count(status.files, "Datei", "Dateien")} gefunden`}
          percent={status.usedBytes ? Math.min(99, (status.bytes / status.usedBytes) * 100) : null}
          paused={status.paused}
          onCancel={() => void cancelSpace().then(() => queryClient.invalidateQueries({ queryKey: SPACE_KEY }))}
        />
      ) : done ? (
        <Folder id={at} onGo={setAt} onOpen={onOpen} />
      ) : (
        <Choose onStart={(id) => void start(id)} />
      )}
    </Detail>
  );
}

/** The drives with how full they are, and the user's folders as a shorter way. */
function Choose({ onStart }: { onStart: (id: string) => void }) {
  const query = useTidyPlaces();
  if (query.isError) return <Problem error={query.error} onRetry={() => void query.refetch()} />;
  if (!query.data) return <Skeleton className="h-[200px] rounded-widget" />;
  const { drives, folders } = query.data;
  return (
    <>
      <h2 className={cn(HEADING, "mb-3")}>Laufwerke</h2>
      <ul className="grid grid-cols-1 gap-3 min-[1000px]:grid-cols-2">
        {drives.map((drive) => (
          <li key={drive.id} className="glass flex items-center gap-5 rounded-widget p-5">
            <span className="flex size-12 shrink-0 items-center justify-center rounded-[15px] border border-line bg-white/[0.04] text-accent-text">
              <HardDrive size={20} strokeWidth={1.7} aria-hidden />
            </span>
            <div className="min-w-0 flex-1">
              <p className="truncate text-[14px] font-semibold text-fg">{drive.name}</p>
              <p className="mt-0.5 mb-2.5 text-[12.5px] text-fg-muted tabular-nums">
                {size(drive.freeBytes)} von {size(drive.totalBytes)} frei
              </p>
              <MeterBar percent={((drive.totalBytes - drive.freeBytes) / drive.totalBytes) * 100} label={`${drive.name} belegt`} />
            </div>
            <Button variant="primary" size="sm" aria-label={`${drive.name} anschauen`} onClick={() => onStart(drive.id)}>
              Anschauen
            </Button>
          </li>
        ))}
      </ul>
      {folders.length > 0 && (
        <>
          <h2 className={cn(HEADING, "mt-8 mb-3")}>Oder nur ein Ordner</h2>
          <div className="flex flex-wrap gap-2">
            {folders.map((folder) => (
              <button key={folder.id} type="button" className={pill(false)} onClick={() => onStart(folder.id)}>
                {folder.name}
              </button>
            ))}
          </div>
        </>
      )}
    </>
  );
}

function Folder({ id, onGo, onOpen }: { id: string | null; onGo: (id: string) => void; onOpen: (view: View) => void }) {
  const query = useSpaceFolder(id, true);
  const folder = query.data;
  if (query.isError) return <Problem error={query.error} onRetry={() => void query.refetch()} />;
  if (!folder) return <Skeleton className="h-[420px] rounded-widget" />;
  const biggest = folder.entries[0]?.bytes ?? 0;
  const biggestFile = folder.biggest[0]?.bytes ?? 0;
  const act = (action: SpaceAction | null, name: string) =>
    action && (
      <Button size="sm" variant="ghost" className="h-7 !text-accent-text" aria-label={`${name}: ${ACTIONS[action].label}`} icon={<ArrowRight size={13} aria-hidden />} onClick={() => onOpen(ACTIONS[action].view)}>
        {ACTIONS[action].label}
      </Button>
    );

  return (
    <>
      <nav aria-label="Ordnerweg" className="mb-4 flex flex-wrap items-center gap-1 text-[13px]">
        {folder.trail.map((crumb, index) => {
          const last = index === folder.trail.length - 1;
          return (
            <Fragment key={crumb.id}>
              {index > 0 && <ChevronRight size={13} aria-hidden className="text-fg-subtle" />}
              <button
                type="button"
                aria-current={last ? "page" : undefined}
                disabled={last}
                onClick={() => onGo(crumb.id)}
                className={cn("max-w-[260px] truncate rounded-full px-2.5 py-1", index === 0 && "-ml-2.5", last ? "font-semibold text-fg" : "text-fg-muted hover:bg-white/[0.06] hover:text-fg")}
              >
                {known(crumb.name)}
              </button>
            </Fragment>
          );
        })}
        <span className="ml-auto flex items-center gap-2 text-[12.5px] text-fg-muted tabular-nums">
          {act(folder.action, folder.name)}
          {size(folder.bytes)} · {count(folder.files, "Datei", "Dateien")}
        </span>
      </nav>

      {folder.entries.length === 0 ? (
        <p className="glass rounded-widget px-5 py-10 text-center text-[13px] text-fg-muted">Dieser Ordner ist leer.</p>
      ) : (
        <>
          <Shares entries={folder.entries} onGo={onGo} />
          <ul aria-label={`Inhalt von ${known(folder.name)}`} className="glass mt-3 divide-y divide-line rounded-widget px-3 py-1.5">
            {folder.entries.map((entry, index) => (
              <Row key={entry.id ?? `rest-${index}`} entry={entry} share={biggest > 0 ? entry.bytes / biggest : 0} onGo={onGo} action={act(entry.action, known(entry.name))} />
            ))}
          </ul>
        </>
      )}

      {folder.biggest.length > 0 && (
        <section aria-labelledby="space-biggest" className="mt-8">
          <h2 id="space-biggest" className={cn(HEADING, "mb-3")}>
            Die größten Dateien
          </h2>
          <ul className="glass divide-y divide-line rounded-widget px-3 py-1.5">
            {folder.biggest.map((entry) => (
              <Row key={entry.id} entry={entry} share={biggestFile > 0 ? entry.bytes / biggestFile : 0} onGo={onGo} />
            ))}
          </ul>
        </section>
      )}
      {(folder.closed > 0 || folder.cloud > 0) && (
        <p className="mt-4 text-[12.5px] leading-relaxed text-fg-subtle">
          {folder.closed > 0 && `In ${count(folder.closed, "Ordner", "Ordner")} lässt Windows nur Administratoren schauen, sie fehlen hier. `}
          {folder.cloud > 0 && `${count(folder.cloud, "Datei liegt", "Dateien liegen")} nur in der Cloud und ${folder.cloud === 1 ? "braucht" : "brauchen"} hier keinen Platz.`}
        </p>
      )}
    </>
  );
}

/** The shares as areas, one hue: the bigger, the stronger. The list below says the same and is what the keyboard uses. */
function Shares({ entries, onGo }: { entries: SpaceEntry[]; onGo: (id: string) => void }) {
  const named = entries.filter((entry) => entry.kind !== "rest").slice(0, TILES);
  const others = entries.filter((entry) => !named.includes(entry));
  const rest: SpaceEntry = {
    id: null,
    name: "Alles andere",
    kind: "rest",
    bytes: others.reduce((sum, entry) => sum + entry.bytes, 0),
    files: others.reduce((sum, entry) => sum + entry.files, 0),
    folder: null,
    action: null,
  };
  const total = entries.reduce((sum, entry) => sum + entry.bytes, 0);
  // The rest comes last even when it is big: it is nothing one can open.
  const tiles = treemap(rest.bytes > 0 ? [...named, rest] : named, 1000, 320);

  return (
    <div aria-hidden className="glass relative h-[320px] overflow-hidden rounded-widget">
      <div className="absolute inset-[7px]">
        {tiles.map(({ item, x, y, width, height }, index) => {
          const open = item.id !== null && item.kind === "folder";
          const strength = Math.max(14, 62 - index * 5);
          return (
            <button
              key={item.id ?? "rest"}
              type="button"
              tabIndex={-1}
              disabled={!open}
              title={`${known(item.name)}\n${size(item.bytes)} · ${count(item.files, "Datei", "Dateien")}`}
              onClick={() => open && onGo(item.id!)}
              className="absolute p-px text-left"
              style={{ left: `${x}%`, top: `${y}%`, width: `${width}%`, height: `${height}%` }}
            >
              <span
                className={cn("flex size-full flex-col justify-between overflow-hidden rounded-[6px] p-2.5 transition-[filter] duration-200", open && "hover:brightness-125")}
                style={{ background: item.kind === "rest" ? "rgb(255 255 255 / 0.05)" : `color-mix(in srgb, var(--nova-accent) ${strength}%, #141926)` }}
              >
                {width > 7 && height > 12 && <span className="truncate text-[12.5px] font-medium text-fg">{known(item.name)}</span>}
                {width > 7 && height > 24 && (
                  <span className="truncate text-[12px] text-fg/80 tabular-nums">
                    {size(item.bytes)}
                    {width > 14 && total > 0 && ` · ${Math.round((item.bytes / total) * 100)} %`}
                  </span>
                )}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

function Row({ entry, share, onGo, action }: { entry: SpaceEntry; share: number; onGo: (id: string) => void; action?: ReactNode }) {
  const open = entry.kind === "folder" && entry.id !== null;
  const inside = (
    <>
      <KindIcon kind={entry.kind} size={17} className={cn("shrink-0", open ? "text-accent-text" : "text-fg-subtle")} />
      <span className="min-w-0 flex-1">
        <span className="flex items-baseline gap-2 text-[13px]">
          <span className={cn("truncate", entry.kind === "rest" ? "text-fg-muted" : "text-fg")} title={entry.name}>
            {known(entry.name)}
          </span>
          {entry.folder && <span className="min-w-0 truncate text-[11.5px] text-fg-subtle">{entry.folder}</span>}
        </span>
        <span aria-hidden className="mt-1.5 block h-[3px] rounded-full bg-white/[0.05]">
          <span className={cn("block h-full rounded-full", entry.kind === "rest" ? "bg-white/25" : "bg-accent")} style={{ width: `${Math.max(0.5, share * 100)}%` }} />
        </span>
      </span>
      <span className="w-[76px] shrink-0 text-right text-[13px] text-fg tabular-nums">{size(entry.bytes)}</span>
    </>
  );
  return (
    <li className="flex items-center gap-2 py-1">
      {open ? (
        <button type="button" aria-label={`${known(entry.name)} öffnen, ${size(entry.bytes)}`} onClick={() => onGo(entry.id!)} className="flex min-w-0 flex-1 items-center gap-3.5 rounded-[12px] px-2.5 py-2 text-left hover:bg-white/[0.04]">
          {inside}
        </button>
      ) : (
        <div className="flex min-w-0 flex-1 items-center gap-3.5 px-2.5 py-2">{inside}</div>
      )}
      <span className="flex w-[168px] shrink-0 items-center justify-end gap-1">
        {action}
        {entry.id && (
          <IconButton label={`${known(entry.name)} im Explorer zeigen`} size="sm" onClick={() => void showInExplorer("space", entry.id!).catch((error) => notifyError("Der Ordner ließ sich nicht öffnen", error))}>
            <FolderOpen size={14} aria-hidden />
          </IconButton>
        )}
      </span>
    </li>
  );
}
