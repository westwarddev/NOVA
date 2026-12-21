import { useQuery } from "@tanstack/react-query";
import { ArrowRight, Gift, type LucideIcon, Search } from "lucide-react";
import { DesktopIcon, DockIcon, GamesIcon, RoutineIcon, StyleIcon, TalkIcon, TasksIcon, TidyIcon } from "@/components/icons";
import { assistantStatus, toggleAssistant } from "@/features/nova-assistant/api";
import { shortcutText } from "@/features/nova-assistant/shortcut";
import { notifyError } from "@/features/notifications/store";
import { useProfile } from "@/features/profile/useProfile";
import { showWhatsNew } from "@/features/updates/WhatsNew";
import { isDesktop } from "@/lib/native";
import { type PcUse, useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { finishSetup } from "../finish";
import { useTour } from "../store";
import { useDockSwitch, useIslandSwitch } from "../switches";
import { StepTitle, useStepAction } from "./frame";

interface Thing {
  id: string;
  title: string;
  line: string;
  icon: LucideIcon;
  /** Takes the user there, once the setup has closed. */
  go: () => void;
}

const open = () => useUi.getState();

const NEWS: Thing = { id: "news", title: "Alles Neue lesen", line: "Was 2.0 sonst noch mitbringt.", icon: Gift, go: showWhatsNew };
const ICONS: Thing = { id: "icons", title: "Symbole als Glas", line: "Erst ansehen, dann entscheiden.", icon: DesktopIcon, go: () => open().openDesign("desktop") };
const DOCK: Thing = { id: "dock", title: "Dock einrichten", line: "Deine Apps und Widgets, wo du sie willst.", icon: DockIcon, go: () => open().openDesign("dock") };
const DESIGN: Thing = { id: "design", title: "Selbst gestalten", line: "Farben, Glas und Ecken nach deinem Geschmack.", icon: StyleIcon, go: () => open().openDesign("style") };
const TIDY_UP: Thing = { id: "tidy", title: "Einmal aufräumen", line: "Sieh nach, was nur Platz frisst. Ich lösche nichts ohne dich.", icon: TidyIcon, go: () => open().navigate("cleanup") };
const FIND: Thing = { id: "find", title: "Alles finden", line: "Strg+K öffnet Seiten, Apps und Aufgaben.", icon: Search, go: () => open().setPaletteOpen(true) };

const FOR_USE: Record<PcUse, Thing> = {
  games: { id: "games", title: "Etwas spielen", line: "Deine Spiele warten auf der Startseite.", icon: GamesIcon, go: () => open().navigate("home") },
  study: { id: "task", title: "Erste Aufgabe anlegen", line: "Mit Erinnerung, damit nichts untergeht.", icon: TasksIcon, go: () => open().navigate("productivity") },
  work: { id: "routine", title: "Eine Routine bauen", line: "Morgens alles mit einem Klick öffnen.", icon: RoutineIcon, go: () => open().navigate("routines") },
  code: FIND,
  create: DESIGN,
  beauty: DESIGN,
};

/** Three things fitting what was chosen and switched on, the most fitting first. */
export function thingsToTry({ uses, update, icons, dock, talk }: { uses: readonly PcUse[]; update: boolean; icons: boolean; dock: boolean; talk: Thing | null }): readonly Thing[] {
  const all = [...(update ? [NEWS] : []), ...(icons ? [ICONS] : []), ...uses.slice(0, 1).map((use) => FOR_USE[use]), ...(dock ? [DOCK] : []), ...(talk ? [talk] : []), TIDY_UP, ...uses.slice(1).map((use) => FOR_USE[use]), DESIGN, FIND];
  return all.filter((thing, i) => all.findIndex((other) => other.id === thing.id) === i).slice(0, 3);
}

export function DoneStep() {
  const profile = useProfile();
  const uses = useSettings((s) => s.pcUses);
  const variant = useTour((s) => s.variant);
  const icons = useTour((s) => s.icons);
  const dock = useDockSwitch();
  const island = useIslandSwitch();
  const { data: assistant } = useQuery({ queryKey: ["tour", "assistant"], queryFn: assistantStatus, enabled: isDesktop() });
  const shortcut = assistant?.shortcut ? shortcutText(assistant.shortcut) : null;
  useStepAction({ label: "Fertig", run: () => finishSetup() });

  // Only where the answer can be seen.
  const talk: Thing | null = island.on
    ? { id: "talk", title: "Frag mich etwas", line: shortcut ? `Geht überall mit ${shortcut}.` : "Geht immer mit einem Klick auf die Island.", icon: TalkIcon, go: () => void toggleAssistant().catch((error: unknown) => notifyError("NOVA hat gerade nicht geantwortet", error)) }
    : null;
  const things = thingsToTry({ uses, update: variant === "update", icons, dock: dock.on, talk });

  return (
    <div className="flex min-h-full flex-col justify-center pb-8">
      <StepTitle title={<span className="text-[40px]">{`Fertig${profile.firstName ? `, ${profile.firstName}` : ""}.`}</span>} centered>
        Drei Kleinigkeiten, falls du gleich loslegen magst.
      </StepTitle>
      <ul className="grid grid-cols-3 gap-3.5">
        {things.map(({ id, title, line, icon: Icon, go }) => (
          <li key={id}>
            <button type="button" onClick={() => finishSetup(go)} className="group flex h-[188px] w-full flex-col items-start rounded-[22px] border border-line bg-white/[0.03] p-5 text-left transition-[background-color,border-color,transform] duration-300 ease-nova hover:border-line-strong hover:bg-white/[0.07] active:scale-[0.985]">
              <span className="grid size-12 place-items-center rounded-[15px] bg-white/[0.07] text-accent-text">
                <Icon size={22} strokeWidth={1.8} aria-hidden />
              </span>
              <span className="mt-auto flex w-full items-end justify-between gap-3">
                <span>
                  <span className="block text-[17px] font-semibold tracking-[-0.01em] text-fg">{title}</span>
                  <span className="mt-0.5 block text-[13px] leading-snug text-pretty text-fg-muted">{line}</span>
                </span>
                <ArrowRight size={17} className="mb-0.5 shrink-0 text-fg-muted transition-[transform,color] duration-300 ease-nova group-hover:translate-x-1 group-hover:text-fg" aria-hidden />
              </span>
            </button>
          </li>
        ))}
      </ul>
      <p className="mt-6 text-center text-[12.5px] text-fg-muted">Diese Einrichtung findest du jederzeit in den Einstellungen unter „Über NOVA“.</p>
    </div>
  );
}
