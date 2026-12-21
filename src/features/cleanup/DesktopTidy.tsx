import { useQueryClient } from "@tanstack/react-query";
import { ArrowRight, Check, FolderInput, FolderOpen, Undo2 } from "lucide-react";
import { useState } from "react";
import { TidyIcon } from "@/components/icons";
import { Button, IconButton } from "@/components/ui/Button";
import { SegmentedControl } from "@/components/ui/SegmentedControl";
import { Skeleton } from "@/components/ui/Skeleton";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { useSettings } from "@/stores/settings";
import { age, applyDesktop, count, DEFAULT_AGE, DESKTOP_AGES, DESKTOP_KEY, type DesktopItem, type DesktopPlan, momentWords, type Moved, showInExplorer, undoDesktop, useDesktopPlan } from "./api";
import { Calm, Detail, HEADING, KindIcon, Problem, Result, stayed, Thumb, TICK } from "./parts";

const AGE_LABELS: Record<(typeof DESKTOP_AGES)[number], string> = { 0: "Alle Dateien", 7: "Älter als 1 Woche", 30: "1 Monat", 90: "3 Monate" };

/** Icons a little desktop has room for; the last place says how many more there are. */
const ROOM = 24;

/**
 * The desktop before and after: where each file would go, by kind and year, into the user's own
 * libraries. Nothing moves before the button, nothing is overwritten, and every round can be
 * taken back, also after a restart.
 */
export function DesktopTidy({ onBack }: { onBack: () => void }) {
  const queryClient = useQueryClient();
  const use24Hour = useSettings((s) => s.use24HourClock);
  const [days, setDays] = useState<number>(DEFAULT_AGE);
  const query = useDesktopPlan(days);
  const plan = query.data;
  const [off, setOff] = useState<ReadonlySet<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<(Moved & { back: boolean }) | null>(null);

  const items = plan?.targets.flatMap((target) => target.items) ?? [];
  const chosen = items.filter((item) => !off.has(item.id));
  const staying = plan?.staying.map((stay) => ({ id: null, name: stay.name, kind: stay.kind })) ?? [];

  const work = async (what: () => Promise<Moved>, back: boolean, failed: string) => {
    setBusy(true);
    try {
      setResult({ ...(await what()), back });
      setOff(new Set());
    } catch (error) {
      notifyError(failed, error);
    } finally {
      // Busy until the new plan is here: the old one still lists what has just moved.
      await queryClient.invalidateQueries({ queryKey: DESKTOP_KEY }).catch(() => undefined);
      setBusy(false);
    }
  };
  const undo = (round: string) => void work(() => undoDesktop(round), true, "Das ließ sich nicht zurücknehmen");

  const toggle = (ids: string[], on: boolean) =>
    setOff((before) => {
      const next = new Set(before);
      for (const id of ids) {
        if (on) next.delete(id);
        else next.add(id);
      }
      return next;
    });

  return (
    <Detail title="Desktop" description="NOVA sortiert Dateien vom Desktop in deine eigenen Ordner, nach Art und Jahr. Verknüpfungen, Programme und Ordner bleiben liegen." onBack={onBack}>
      {result && (
        <Result
          icon={result.back ? Undo2 : Check}
          title={result.back ? `${count(result.files, "Datei ist", "Dateien sind")} zurück auf dem Desktop` : `${count(result.files, "Datei", "Dateien")} einsortiert`}
          text={result.back || result.files === 0 ? undefined : "Nichts wurde überschrieben. Du kannst es auch später noch zurücknehmen."}
          action={
            !result.back &&
            result.files > 0 &&
            plan?.rounds[0] && (
              <Button size="sm" icon={<Undo2 size={14} aria-hidden />} disabled={busy} onClick={() => undo(plan.rounds[0]!.id)}>
                Rückgängig
              </Button>
            )
          }
          left={result.left}
          leftTitle={stayed}
        />
      )}
      {query.isError ? (
        <Problem error={query.error} onRetry={() => void query.refetch()} />
      ) : (
        <>
          <div className="mb-5">
            <SegmentedControl
              label="Welche Dateien einsortiert werden"
              value={days}
              options={DESKTOP_AGES.map((value) => ({ value, label: AGE_LABELS[value] }))}
              onChange={(value) => {
                setDays(value);
                setOff(new Set());
              }}
            />
          </div>
          {!plan ? (
            <Skeleton className="h-[320px] rounded-widget" />
          ) : items.length === 0 ? (
            <Calm icon={TidyIcon} title="Dein Desktop ist aufgeräumt">
              {days > 0 ? "Hier liegt nichts Älteres, das in einen Ordner gehört." : "Hier liegt keine Datei, die in einen Ordner gehört."}
            </Calm>
          ) : (
            <>
              <div className="mb-5 grid grid-cols-[1fr_auto_1fr] items-center gap-4">
                <Screen title="Jetzt" items={[...items.map((item) => ({ ...item, goes: !off.has(item.id) })), ...staying]} />
                <ArrowRight size={20} aria-hidden className="mt-6 text-fg-subtle" />
                <Screen title="Danach" items={[...items.filter((item) => off.has(item.id)), ...staying]} />
              </div>
              <Targets plan={plan} off={off} disabled={busy} onToggle={toggle} />
              <div className="glass-strong sticky bottom-5 z-10 mt-5 flex items-center justify-between gap-5 rounded-full py-2.5 pr-2.5 pl-6">
                <p aria-live="polite" className="text-[13px] text-fg-muted tabular-nums">
                  {chosen.length === items.length ? "Alles angehakt" : `${chosen.length} von ${count(items.length, "Datei", "Dateien")} angehakt`}
                </p>
                <Button variant="primary" icon={<FolderInput size={15} aria-hidden />} disabled={chosen.length === 0 || busy} onClick={() => void work(() => applyDesktop(chosen.map((item) => item.id)), false, "Der Desktop ließ sich nicht aufräumen")}>
                  {busy ? "Moment …" : `${count(chosen.length, "Datei", "Dateien")} einsortieren`}
                </Button>
              </div>
            </>
          )}
          {plan && plan.staying.length > 0 && <Staying staying={plan.staying} />}
          {plan && plan.rounds.length > 0 && (
            <section aria-labelledby="desktop-rounds" className="mt-8">
              <h2 id="desktop-rounds" className={cn(HEADING, "mb-3")}>
                Zurücknehmen
              </h2>
              <ul className="glass divide-y divide-line rounded-widget px-5 py-1">
                {plan.rounds.map((round) => {
                  const files = count(round.files, "Datei", "Dateien");
                  const when = momentWords(round.at, new Date(), use24Hour);
                  return (
                    <li key={round.id} className="flex items-center gap-4 py-2.5 text-[13px]">
                      <span className="min-w-0 flex-1 text-fg">{files} einsortiert</span>
                      <span className="shrink-0 text-[12.5px] text-fg-subtle tabular-nums">{when}</span>
                      <Button size="sm" variant="ghost" icon={<Undo2 size={14} aria-hidden />} disabled={busy} aria-label={`${files} zurückholen, einsortiert ${when}`} onClick={() => undo(round.id)}>
                        Zurückholen
                      </Button>
                    </li>
                  );
                })}
              </ul>
            </section>
          )}
        </>
      )}
    </Detail>
  );
}

/** A little desktop: what lies on it, and lit up what would go. The lists below say the same in words. */
function Screen({ title, items }: { title: string; items: { id: string | null; name: string; kind: string; goes?: boolean }[] }) {
  const shown = items.length > ROOM ? items.slice(0, ROOM - 1) : items;
  return (
    <figure className="min-w-0">
      <figcaption className="mb-2 flex items-baseline justify-between px-1 text-[12.5px]">
        <span className="font-medium text-fg">{title}</span>
        <span className="text-fg-subtle tabular-nums">{count(items.length, "Symbol", "Symbole")}</span>
      </figcaption>
      <div aria-hidden className="relative aspect-[16/8.4] overflow-hidden rounded-[18px] border border-line-strong bg-[radial-gradient(120%_130%_at_80%_0%,color-mix(in_srgb,var(--nova-accent)_38%,transparent),transparent_60%),linear-gradient(160deg,#1b2238,#0c101b)]">
        {/* Filled column by column from the left, the way Windows does it. */}
        <div className="grid h-[calc(100%-14px)] grid-flow-col grid-cols-8 grid-rows-3 gap-1 p-3">
          {shown.map((item, index) => (
            <span key={item.id ?? `${item.name}-${index}`} className="flex min-w-0 flex-col items-center justify-center gap-1">
              {item.id ? <Thumb part="desktop" id={item.id} kind={item.kind} className={cn("size-8 rounded-[7px]", item.goes && "border-transparent ring-[1.5px] ring-accent")} /> : <KindIcon kind={item.kind} size={22} className="my-[5px] text-fg-muted" />}
              <span className="w-full truncate text-center text-[8.5px] leading-tight text-fg-muted">{item.name}</span>
            </span>
          ))}
          {shown.length < items.length && <span className="flex items-center justify-center text-[12px] font-medium text-fg-muted">+{items.length - shown.length}</span>}
        </div>
        <span className="absolute inset-x-0 bottom-0 h-[14px] bg-black/35" />
      </div>
    </figure>
  );
}

function Targets({ plan, off, disabled, onToggle }: { plan: DesktopPlan; off: ReadonlySet<string>; disabled: boolean; onToggle: (ids: string[], on: boolean) => void }) {
  return (
    <ul aria-label="Wohin die Dateien kommen" className="grid grid-cols-1 gap-3 min-[1200px]:grid-cols-2">
      {plan.targets.map((target) => {
        const ids = target.items.map((item) => item.id);
        const on = ids.filter((id) => !off.has(id)).length;
        return (
          <li key={target.folder} className="glass self-start rounded-widget p-4">
            <label className="flex cursor-pointer items-center gap-3">
              <input
                type="checkbox"
                className={TICK}
                checked={on === ids.length}
                ref={(box) => {
                  if (box) box.indeterminate = on > 0 && on < ids.length;
                }}
                disabled={disabled}
                aria-label={`Alles nach ${target.folder}`}
                onChange={() => onToggle(ids, on < ids.length)}
              />
              <span className="min-w-0 flex-1 truncate text-[13.5px] font-semibold text-fg" title={target.folder}>
                {target.folder}
              </span>
              <span className="shrink-0 text-[12px] text-fg-subtle tabular-nums">{count(ids.length, "Datei", "Dateien")}</span>
            </label>
            <ul className="mt-2 max-h-[264px] divide-y divide-line overflow-y-auto">
              {target.items.map((item) => (
                <Item key={item.id} item={item} on={!off.has(item.id)} disabled={disabled} onToggle={() => onToggle([item.id], off.has(item.id))} />
              ))}
            </ul>
          </li>
        );
      })}
    </ul>
  );
}

function Item({ item, on, disabled, onToggle }: { item: DesktopItem; on: boolean; disabled: boolean; onToggle: () => void }) {
  return (
    <li className="flex items-center gap-2 py-1.5">
      <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 text-[12.5px]">
        <input type="checkbox" className={TICK} checked={on} disabled={disabled} aria-label={`${item.name} einsortieren`} onChange={onToggle} />
        <KindIcon kind={item.kind} size={15} className="shrink-0 text-fg-subtle" />
        <span className={cn("min-w-0 flex-1 truncate", on ? "text-fg" : "text-fg-subtle")} title={item.name}>
          {item.name}
        </span>
        <span className="shrink-0 text-[11.5px] text-fg-subtle">{age(item.days)}</span>
      </label>
      <IconButton label={`${item.name} im Explorer zeigen`} size="sm" onClick={() => void showInExplorer("desktop", item.id).catch((error) => notifyError("Der Ordner ließ sich nicht öffnen", error))}>
        <FolderOpen size={13} aria-hidden />
      </IconButton>
    </li>
  );
}

/** What stays on the desktop, and why. */
function Staying({ staying }: { staying: DesktopPlan["staying"] }) {
  const reasons = [...new Set(staying.map((stay) => stay.why))];
  return (
    <details className="glass mt-5 rounded-widget px-5 py-3.5 text-[12.5px]">
      <summary className="cursor-pointer text-[13px] text-fg-muted hover:text-fg">Bleibt liegen ({staying.length})</summary>
      <dl className="mt-3 space-y-2.5 pb-1">
        {reasons.map((why) => (
          <div key={why}>
            <dt className="text-fg-subtle">{why}</dt>
            <dd className="mt-0.5 leading-relaxed text-fg">
              {staying
                .filter((stay) => stay.why === why)
                .map((stay) => stay.name)
                .join(", ")}
            </dd>
          </div>
        ))}
      </dl>
    </details>
  );
}
