import { motion } from "motion/react";
import { useState } from "react";
import { NovaMark } from "@/components/brand/NovaMark";
import { useProfile } from "@/features/profile/useProfile";
import { useSettings } from "@/stores/settings";
import { useTour } from "../store";
import { StepTitle, useStepAction } from "./frame";

/** The mark on a pane of its own glass, coming up once. */
export function Mark({ size = 60 }: { size?: number }) {
  return (
    <motion.div
      initial={{ opacity: 0, scale: 0.86, y: 10 }}
      animate={{ opacity: 1, scale: 1, y: 0 }}
      transition={{ duration: 0.7, ease: [0.22, 1, 0.36, 1] }}
      className="glass-pill mx-auto mb-8 grid place-items-center rounded-[30px]"
      style={{ width: size * 1.8, height: size * 1.8 }}
    >
      <NovaMark size={size} />
    </motion.div>
  );
}

export function HelloStep() {
  const profile = useProfile();
  const next = useTour((s) => s.next);
  const setDisplayName = useSettings((s) => s.setDisplayName);
  // Windows' name until something is typed; then exactly what is typed, also while it is empty.
  const [typed, setTyped] = useState<string | null>(null);
  useStepAction({ label: "Los geht's" });

  return (
    <div className="flex min-h-full flex-col justify-center pb-6 text-center">
      <Mark />
      <StepTitle title="Hallo, ich bin NOVA." centered>
        Zwei Minuten, dann sieht dein PC nach dir aus. Alles lässt sich überspringen und später ändern.
      </StepTitle>
      <form
        className="mx-auto mt-2 w-72 text-left"
        onSubmit={(event) => {
          event.preventDefault();
          next();
        }}
      >
        <label htmlFor="nova-setup-name" className="mb-2 block text-center text-[13px] text-fg-muted">
          Wie soll ich dich nennen?
        </label>
        <input
          id="nova-setup-name"
          data-autofocus
          autoComplete="off"
          spellCheck={false}
          value={typed ?? profile.fullName ?? ""}
          maxLength={40}
          onFocus={(event) => event.target.select()}
          onChange={(event) => {
            setTyped(event.target.value);
            setDisplayName(event.target.value.trim());
          }}
          placeholder="Dein Name"
          className="h-12 w-full rounded-[16px] border border-line bg-black/25 px-4 text-center text-[17px] font-medium text-fg outline-none select-text placeholder:font-normal placeholder:text-fg-subtle focus:border-accent"
        />
      </form>
    </div>
  );
}

/** For whoever knows NOVA from 1.x: nothing is lost, and what is new comes next. */
export function NewStep() {
  const profile = useProfile();
  useStepAction({ label: "Zeig's mir" });
  return (
    <div className="flex min-h-full flex-col justify-center pb-10 text-center">
      <Mark size={72} />
      <StepTitle title={<span className="text-[40px]">NOVA ist jetzt 2.0.</span>} centered>
        {profile.firstName ? `Schön, dass du da bist, ${profile.firstName}. ` : ""}Deine Farben, Einstellungen und Daten sind alle noch da. Neu sind ganze Looks, ein eigenes Dock und Widgets für den Desktop.
      </StepTitle>
    </div>
  );
}
