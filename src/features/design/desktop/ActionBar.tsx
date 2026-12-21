import { CircleAlert, CircleCheck, RotateCcw } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { Button, IconButton } from "@/components/ui/Button";
import { icons, type Outcome, outcomeText, type PlanState, type Progress } from "./icons";

interface ActionBarProps {
  state: PlanState;
  /** The icons that take part, those of them without a tile, and those that wear one. */
  count: number;
  missing: number;
  dressed: number;
  working: "apply" | "restore" | null;
  progress: Progress | null;
  outcome: Outcome | null;
  error: string | null;
  onApply: () => void;
  onRestore: () => void;
}

/** What can be done now, how far it is, and how it went. Stays in view at the bottom while the rest scrolls. */
export function ActionBar({ state, count, missing, dressed, working, progress, outcome, error, onApply, onRestore }: ActionBarProps) {
  const share = progress && progress.total > 0 ? progress.done / progress.total : 0;
  const troubled = Boolean(error) || outcome?.asked === "failed" || outcome?.asked === "cancelled";
  return (
    <div className="sticky bottom-1 z-10 mt-2 rounded-[18px] border border-white/10 bg-canvas-raised p-2.5 shadow-[inset_0_1px_0_rgb(255_255_255/0.07),0_14px_30px_-14px_rgb(0_0_0/0.8)]">
      <AnimatePresence initial={false}>
        {(outcome || error) && !working && (
          <motion.div key="said" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }} className="overflow-hidden">
            <div className="flex gap-2 px-1 pb-2.5">
              {troubled ? <CircleAlert size={15} aria-hidden className="mt-px shrink-0 text-warning" /> : <CircleCheck size={15} aria-hidden className="mt-px shrink-0 text-success" />}
              <div className="min-w-0 flex-1 text-[12.5px] leading-snug text-fg">
                <p role="status">{error ?? (outcome && outcomeText(outcome))}</p>
                {outcome && outcome.left.length > 0 && (
                  <details className="mt-1 text-[12px] text-fg-muted">
                    <summary className="w-fit cursor-pointer select-none hover:text-fg">Welche und warum</summary>
                    <ul className="mt-1 max-h-32 space-y-0.5 overflow-y-auto">
                      {outcome.left.map((left) => (
                        <li key={left.name}>
                          <b className="font-medium text-fg">{left.name}:</b> {left.reason}
                        </li>
                      ))}
                    </ul>
                  </details>
                )}
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
      {working ? (
        <div role="progressbar" aria-label={working === "apply" ? "Icons werden angepasst" : "Icons kommen zurück"} aria-valuemin={0} aria-valuemax={progress?.total ?? 1} aria-valuenow={progress?.done ?? 0} className="relative h-8 overflow-hidden rounded-full bg-white/[0.07]">
          <motion.span className="absolute inset-0 origin-left bg-accent/55" initial={{ scaleX: 0 }} animate={{ scaleX: share }} transition={{ duration: 0.25, ease: "linear" }} />
          <span className="relative grid h-full place-items-center text-[12.5px] font-medium text-fg tabular-nums">{progress && progress.total > 0 ? (progress.done < progress.total ? `${progress.done} von ${progress.total}` : "Gleich fertig") : "Geht los"}</span>
        </div>
      ) : (
        <div className="flex items-center gap-2">
          {state === "done" ? (
            <p className="flex min-w-0 flex-1 items-center gap-1.5 pl-1 text-[12.5px] text-fg-muted">
              {!outcome && <CircleCheck size={14} aria-hidden className="shrink-0 text-success" />}
              {count === 0 ? "Alle Icons bleiben, wie sie sind." : outcome ? "So liegt es jetzt auf deinem Desktop." : `${icons(count)} aus Glas.`}
            </p>
          ) : (
            <Button size="sm" variant="primary" className="flex-1" disabled={state === "new" && count === 0} onClick={onApply}>
              {state === "new" ? `Auf ${icons(count)} anwenden` : state === "change" ? "Änderungen anwenden" : `${icons(missing)} noch anpassen`}
            </Button>
          )}
          {dressed > 0 &&
            (state === "done" ? (
              <Button size="sm" variant="ghost" aria-label="Zurück auf Original" icon={<RotateCcw size={13} aria-hidden />} aria-haspopup="dialog" onClick={onRestore}>
                Original
              </Button>
            ) : (
              <IconButton size="sm" label="Zurück auf Original" aria-haspopup="dialog" onClick={onRestore}>
                <RotateCcw size={14} aria-hidden />
              </IconButton>
            ))}
        </div>
      )}
    </div>
  );
}
