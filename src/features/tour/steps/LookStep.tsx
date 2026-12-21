import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Check } from "lucide-react";
import { useEffect, useMemo } from "react";
import { DESIGN_PRESETS, type NovaDesign, sameDesign, wearDesign } from "@/design/design";
import { DesignStage } from "@/features/design/studio/DesignStage";
import { useDesign } from "@/features/design/studio/useDesign";
import { configureDock, DOCK_PREFS_KEY, dockStatus } from "@/features/dock/api";
import type { DockApp } from "@/features/dock/types";
import { configureIsland, ISLAND_STATUS_KEY, islandStatus } from "@/features/island/api";
import type { IslandPrefs } from "@/features/island/types";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { keepLook, tryLook, useTour } from "../store";
import { suggestedDesigns } from "../uses";
import { StepTitle, useStepAction } from "./frame";
import { usePictures } from "./pictures";

/** Where one came from; not one of the presets' ids. */
const BEFORE = "before";

interface Look {
  id: string;
  name: string;
  mood: string;
  design: NovaDesign;
}

const sameWindow = (a: NovaDesign, b: NovaDesign) => sameDesign({ ...a, island: b.island, dock: b.dock }, b);

/**
 * Whole designs to choose from. A click puts one on NOVA's own window at once, so one sees it
 * around the card; Island and dock follow with "Übernehmen". The first one is always how it was.
 */
export function LookStep() {
  const studio = useDesign();
  const uses = useSettings((s) => s.pcUses);
  const origin = useTour((s) => s.origin);
  const next = useTour((s) => s.next);
  const { wallpaper, apps } = usePictures();
  const { design, ready } = studio;

  useEffect(() => {
    if (!ready || useTour.getState().origin) return;
    // NOVA was closed while a look was only tried: how it was before that counts.
    const { setupLook } = useSettings.getState();
    useTour.setState({ origin: setupLook ? { ...design, window: setupLook } : design });
  }, [ready, design]);

  const start = origin ?? (ready ? design : null);
  const looks = useMemo<Look[]>(() => {
    if (!start) return [];
    const before = DESIGN_PRESETS.find((preset) => sameDesign(wearDesign(start, preset.design), start));
    return [
      { id: BEFORE, name: "Wie jetzt", mood: before?.name ?? "So, wie du es hast", design: start },
      // How it is now isn't offered a second time.
      ...suggestedDesigns(uses).map((preset) => ({ id: preset.id, name: preset.name, mood: preset.mood, design: wearDesign(start, preset.design) })).filter((look) => look.id !== before?.id),
    ];
  }, [start, uses]);
  const worn = looks.find((look) => sameWindow(look.design, design)) ?? null;
  const everywhere = !worn || sameDesign(worn.design, design);

  const client = useQueryClient();
  /** Only their look: whether they are there at all is the next step's question. */
  const dress = useMutation({
    mutationFn: async ({ design: { island, dock } }: Look) => {
      client.setQueryData(ISLAND_STATUS_KEY, await configureIsland({ ...(await islandStatus()).prefs, ...island }));
      client.setQueryData(DOCK_PREFS_KEY, await configureDock({ ...(await dockStatus()), look: dock }));
    },
  });

  const goOn = () => {
    keepLook();
    next();
  };
  useStepAction(
    everywhere
      ? { run: goOn }
      : {
          label: "Übernehmen",
          skip: "Nur dieses Fenster",
          run: () => {
            studio.setBase(worn.id === BEFORE ? null : worn.id);
            if (isDesktop()) {
              if (!dress.isPending) dress.mutate(worn, { onSuccess: goOn });
            } else {
              studio.apply(worn.design);
              goOn();
            }
          },
          onSkip: keepLook,
        },
  );

  return (
    <>
      <StepTitle title="Such dir einen Look aus.">
        {dress.isError ? (
          <span role="alert" className="text-warning">
            Bei Island und Dock hat das gerade nicht geklappt. Versuch es noch mal, oder geh einfach weiter.
          </span>
        ) : (
          "Ein Klick, und ich trage ihn sofort. Mit „Übernehmen“ ziehen Island und Dock mit."
        )}
      </StepTitle>
      <div className="flex gap-5">
        <div className="min-w-0 flex-1">
          <DesignStage design={worn?.design ?? design} islandBase={studio.island} wallpaper={wallpaper} apps={apps} className="rounded-[22px]" />
        </div>
        <div role="radiogroup" aria-label="Looks" className="flex w-[292px] shrink-0 flex-col gap-2">
          {looks.map((look) => (
            <LookRow key={look.id} look={look} chosen={look === worn} first={look === looks[0] && !worn} island={studio.island} wallpaper={wallpaper} apps={apps} onChoose={() => {
              dress.reset();
              tryLook(look.design.window);
            }} />
          ))}
        </div>
      </div>
    </>
  );
}

function LookRow({ look, chosen, first, island, wallpaper, apps, onChoose }: { look: Look; chosen: boolean; first: boolean; island: IslandPrefs; wallpaper: string | null; apps: readonly DockApp[]; onChoose: () => void }) {
  return (
    <div className={cn("relative flex items-center gap-3 rounded-[16px] border p-1.5 pr-3 transition-[background-color,border-color] duration-300 ease-nova has-[button:hover]:bg-white/[0.06]", chosen ? "border-accent bg-accent/[0.1]" : "border-line bg-white/[0.02]")}>
      <div className="w-[96px] shrink-0 overflow-hidden rounded-[11px]" aria-hidden>
        <DesignStage design={look.design} islandBase={island} wallpaper={wallpaper} apps={apps} thumbnail />
      </div>
      <span className="min-w-0 flex-1" aria-hidden>
        <span className="block truncate text-[14px] font-semibold text-fg">{look.name}</span>
        <span className="line-clamp-2 text-[12px] leading-snug text-fg-muted">{look.mood}</span>
      </span>
      {chosen && <Check size={16} strokeWidth={2.6} className="shrink-0 text-accent-text" aria-hidden />}
      {/* Laid over the row: the little desktop holds buttons of its own. */}
      <button type="button" role="radio" aria-checked={chosen} aria-label={`${look.name}: ${look.mood}`} tabIndex={chosen || first ? 0 : -1} onClick={onChoose} className="absolute inset-0 rounded-[16px]" />
    </div>
  );
}
