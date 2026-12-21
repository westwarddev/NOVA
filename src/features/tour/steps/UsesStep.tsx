import { Check } from "lucide-react";
import { useProfile } from "@/features/profile/useProfile";
import { cn } from "@/lib/cn";
import { type PcUse, useSettings } from "@/stores/settings";
import { USES } from "../uses";
import { StepTitle } from "./frame";

export function UsesStep() {
  const uses = useSettings((s) => s.pcUses);
  const toggle = (id: PcUse) => {
    const { pcUses, setPcUses } = useSettings.getState();
    setPcUses(pcUses.includes(id) ? pcUses.filter((other) => other !== id) : [...pcUses, id]);
  };
  const profile = useProfile();
  return (
    <>
      <StepTitle title={`Wofür ist dein PC da${profile.firstName ? `, ${profile.firstName}` : ""}?`}>Nimm alles, was passt. Danach richten sich meine Vorschläge.</StepTitle>
      <ul className="grid grid-cols-3 gap-3.5" aria-label="Wofür dein PC da ist">
        {USES.map(({ id, label, hint, icon: Icon }) => {
          const on = uses.includes(id);
          return (
            <li key={id}>
              <button
                type="button"
                role="checkbox"
                aria-checked={on}
                aria-label={label}
                onClick={() => toggle(id)}
                className={cn(
                  "group relative flex h-[164px] w-full flex-col items-start justify-between rounded-[22px] border p-5 text-left transition-[background-color,border-color,transform] duration-300 ease-nova active:scale-[0.985]",
                  on ? "border-accent bg-accent/[0.12]" : "border-line bg-white/[0.03] hover:border-line-strong hover:bg-white/[0.06]",
                )}
              >
                <span className={cn("grid size-12 place-items-center rounded-[15px] transition-colors duration-300", on ? "bg-accent text-on-accent" : "bg-white/[0.07] text-fg")}>
                  <Icon size={23} strokeWidth={1.7} aria-hidden />
                </span>
                <span>
                  <span className="block text-[17px] font-semibold tracking-[-0.01em] text-fg">{label}</span>
                  <span className="mt-0.5 block text-[13px] text-fg-muted">{hint}</span>
                </span>
                <span aria-hidden className={cn("absolute top-5 right-5 grid size-6 place-items-center rounded-full border transition-[background-color,border-color,opacity] duration-300", on ? "border-transparent bg-accent text-on-accent" : "border-line-strong opacity-50 group-hover:opacity-100")}>
                  {on && <Check size={13} strokeWidth={3} />}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </>
  );
}
