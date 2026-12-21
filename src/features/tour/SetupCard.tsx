import { AnimatePresence, motion } from "motion/react";
import { type ComponentType, type KeyboardEvent, type MouseEvent, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Button } from "@/components/ui/Button";
import { FOCUSABLE } from "@/components/ui/Dialog";
import { useDesign } from "@/features/design/studio/useDesign";
import { stopSpeaking } from "@/features/nova-assistant/voice";
import { cn } from "@/lib/cn";
import { skipSetup } from "./finish";
import { SETUP_STEPS, type SetupStepId, useTour } from "./store";
import { AiStep } from "./steps/AiStep";
import { DoneStep } from "./steps/DoneStep";
import { SETUP_TITLE_ID, type StepAction, StepActionContext } from "./steps/frame";
import { HelloStep, NewStep } from "./steps/HelloStep";
import { LookStep } from "./steps/LookStep";
import { PcStep } from "./steps/PcStep";
import { usePictures } from "./steps/pictures";
import { SpeakStep } from "./steps/SpeakStep";
import { UsesStep } from "./steps/UsesStep";

const STEPS: Record<SetupStepId, { label: string; body: ComponentType }> = {
  hello: { label: "Hallo", body: HelloStep },
  new: { label: "NOVA 2.0", body: NewStep },
  uses: { label: "Wofür", body: UsesStep },
  look: { label: "Dein Look", body: LookStep },
  pc: { label: "Dein PC", body: PcStep },
  speak: { label: "Sprechen", body: SpeakStep },
  ai: { label: "KI", body: AiStep },
  done: { label: "Fertig", body: DoneStep },
};

const EASE = [0.22, 1, 0.36, 1] as const;

/**
 * The setup: one card of a steady size over a dimmed NOVA, so nothing jumps from step to step
 * and a look that is tried shows around it and on it.
 */
export function SetupCard() {
  const { variant, at, forwards, goTo, next, back } = useTour();
  const card = useRef<HTMLDivElement>(null);
  const [action, setAction] = useState<StepAction | null>(null);
  const steps = SETUP_STEPS[variant];
  const index = steps.indexOf(at);
  const last = index === steps.length - 1;
  const { label, body: Body } = STEPS[at];
  const side = forwards ? 1 : -1;

  useEffect(() => stopSpeaking, [at]);

  // Where the keyboard was before gets it back.
  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    return () => previous?.focus();
  }, []);

  /** A new step is there: the keyboard stays in the card, at the step's own field or the main button. */
  const arrived = () => {
    const field = card.current?.querySelector<HTMLElement>("[data-autofocus]");
    if (field) field.focus();
    else if (!card.current?.contains(document.activeElement)) card.current?.querySelector<HTMLElement>("[data-setup-next]")?.focus();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      skipSetup();
      return;
    }
    if (event.key !== "Tab" || !card.current) return;
    const focusable = [...card.current.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((element) => element.tabIndex >= 0 && !element.closest("[inert]"));
    const first = focusable[0];
    const end = focusable.at(-1);
    if (event.shiftKey ? document.activeElement === first : document.activeElement === end) {
      event.preventDefault();
      (event.shiftKey ? end : first)?.focus();
    }
  };

  // The second click of a double click would act on the step that comes next.
  const once = (act: () => void) => (event: MouseEvent) => {
    if (event.detail < 2) act();
  };

  return createPortal(
    <motion.div className="fixed inset-0 z-[56] flex items-center justify-center bg-black/50 p-5" initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ duration: 0.35 }}>
      <motion.div
        ref={card}
        role="dialog"
        aria-modal="true"
        aria-labelledby={SETUP_TITLE_ID}
        onKeyDown={onKeyDown}
        initial={{ opacity: 0, y: 18, scale: 0.975 }}
        animate={{ opacity: 1, y: 0, scale: 1 }}
        transition={{ duration: 0.55, ease: EASE }}
        className="glass-strong flex h-[min(680px,100%)] w-full max-w-[984px] flex-col overflow-hidden rounded-[32px] outline-none"
      >
        <Ahead />
        <header className="flex shrink-0 items-center justify-between gap-6 px-11 pt-7 pb-5">
          <nav aria-label="Schritte">
            <ol className="flex gap-1.5">
              {steps.map((step, i) => (
                <li key={step}>
                  <button type="button" title={STEPS[step].label} aria-label={`Schritt ${i + 1} von ${steps.length}: ${STEPS[step].label}`} aria-current={step === at ? "step" : undefined} onClick={() => goTo(step)} className="group flex h-5 items-center rounded-full">
                    <span className={cn("h-[5px] rounded-full transition-[width,background-color] duration-500 ease-nova", step === at ? "w-9 bg-accent" : cn("w-[18px] group-hover:bg-white/50", i < index ? "bg-white/35" : "bg-white/[0.13]"))} />
                  </button>
                </li>
              ))}
            </ol>
          </nav>
          <p aria-live="polite" className="sr-only">{`Schritt ${index + 1} von ${steps.length}: ${label}`}</p>
          {!last && (
            <button type="button" onClick={skipSetup} className="-mr-2 rounded-full px-2 py-0.5 text-[13px] text-fg-muted transition-colors hover:text-fg">
              Alles überspringen
            </button>
          )}
        </header>

        <div className="relative min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-11 pb-2">
          <StepActionContext.Provider value={setAction}>
            <AnimatePresence mode="wait" initial={false}>
              <motion.div
                key={at}
                initial={{ opacity: 0, x: 28 * side }}
                animate={{ opacity: 1, x: 0, transition: { duration: 0.42, ease: EASE } }}
                exit={{ opacity: 0, x: -18 * side, transition: { duration: 0.16, ease: "easeIn" } }}
                className="h-full"
              >
                <Arrival onArrived={arrived} />
                <Body />
              </motion.div>
            </AnimatePresence>
          </StepActionContext.Provider>
        </div>

        <footer className="flex shrink-0 items-center gap-2 px-11 pt-4 pb-7">
          <Button variant="ghost" className={cn("-ml-4 mr-auto", index === 0 && "invisible")} onClick={back}>
            Zurück
          </Button>
          {action?.skip && (
            <Button
              variant="ghost"
              onClick={once(() => {
                action.onSkip?.();
                next();
              })}
            >
              {action.skip}
            </Button>
          )}
          <Button data-setup-next variant={action?.quiet ? "secondary" : "primary"} className="min-w-32 px-6" onClick={once(action?.run ?? next)}>
            {action?.label ?? "Weiter"}
          </Button>
        </footer>
      </motion.div>
    </motion.div>,
    document.body,
  );
}

/** Asks on the first step for what the next ones show, so they come in whole. */
function Ahead() {
  usePictures();
  useDesign();
  return null;
}

/** Tells the card once its step has come in. */
function Arrival({ onArrived }: { onArrived: () => void }) {
  const tell = useRef(onArrived);
  useEffect(() => tell.current(), []);
  return null;
}
