import { createContext, type ReactNode, useContext, useEffect, useRef } from "react";
import { cn } from "@/lib/cn";

export const SETUP_TITLE_ID = "nova-setup-title";

/** What the card's main button does on a step, where it is more than going on. */
export interface StepAction {
  label?: string;
  /** Going on is fine, but something else on the step is the main thing. */
  quiet?: boolean;
  /** Instead of going on. */
  run?: () => void;
  /** A second, quieter way on beside it. */
  skip?: string;
  /** What that way does before it goes on. */
  onSkip?: () => void;
}

export const StepActionContext = createContext<(action: StepAction | null) => void>(() => {});

/** Says what the card's main button is on this step, as long as the step is there. */
export function useStepAction({ label, quiet, skip, run, onSkip }: StepAction): void {
  const tell = useContext(StepActionContext);
  const latest = useRef({ run, onSkip });
  useEffect(() => {
    latest.current = { run, onSkip };
  });
  const own = run !== undefined;
  useEffect(() => {
    tell({ label, quiet, skip, run: own ? () => latest.current.run?.() : undefined, onSkip: () => latest.current.onSkip?.() });
  }, [tell, label, quiet, skip, own]);
  useEffect(() => () => tell(null), [tell]);
}

/** A step's few big words. */
export function StepTitle({ title, children, centered = false }: { title: ReactNode; children?: ReactNode; centered?: boolean }) {
  return (
    <div className={cn("mb-6", centered && "text-center")}>
      <h2 id={SETUP_TITLE_ID} className="text-[32px] leading-[1.12] font-semibold tracking-[-0.025em] text-balance text-fg">
        {title}
      </h2>
      {children && <p className={cn("mt-2 text-[14.5px] leading-relaxed text-pretty text-fg-muted", centered ? "mx-auto max-w-[62ch]" : "max-w-[80ch]")}>{children}</p>}
    </div>
  );
}
