import { useMutation, useQueryClient } from "@tanstack/react-query";
import { MousePointerClick } from "lucide-react";
import { useCallback, useMemo, useState } from "react";
import { ChoiceCards, SegmentedControl, SettingLine, SliderRow } from "@/components/settings-kit";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { Switch } from "@/components/ui/Switch";
import { resolveAccentColor } from "@/design/accent";
import { useWallpaperPalette } from "@/design/wallpaper";
import { notifyError } from "@/features/notifications/store";
import { callNative, isDesktop } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { ActionBar } from "./ActionBar";
import { ArrowsRow } from "./ArrowsRow";
import { deskOf, type PlacedIcon } from "./cut";
import { DeskPreview } from "./DeskPreview";
import { useDeskWall } from "./deskWall";
import { Fold } from "./Fold";
import { FoldersPart } from "./FoldersPart";
import { IconPicker } from "./IconPicker";
import { DEFAULT_TILE, type DeskScan, type Draft, partOf, type Pictures, planState, SCAN_KEY, STATUS_KEY, tileable, type TileLook, useDeskScan, useDraft, useFolderPictures, usePictures, useSettled, useTiles, withColour } from "./icons";
import { LargeView } from "./LargeView";
import { STYLES, TINTS } from "./styles";

const percent = (value: number) => `${value} %`;
const NONE: Pictures = {};

/** Gestalten → Desktop: the icons as glass tiles, the arrows on them, folders in colour. */
export function IconsSection() {
  const scan = useDeskScan();
  if (scan.data) return <Icons scan={scan.data} />;
  return (
    <section aria-label="Desktop-Icons" className="border-t border-line pt-3.5 pb-3">
      {scan.error ? (
        <StatusMessage error={scan.error} subject="deine Desktop-Icons" onRetry={() => void scan.refetch()} />
      ) : (
        <div className="flex flex-col gap-3" aria-busy="true" aria-label="Desktop-Icons werden geladen">
          <Skeleton className="h-5 w-32" />
          <Skeleton className="h-[220px] w-full rounded-[18px]" />
          <Skeleton className="h-28 w-full" />
        </div>
      )}
    </section>
  );
}

function Icons({ scan }: { scan: DeskScan }) {
  const client = useQueryClient();
  const draft = useDraft();
  const tiles = useTiles();
  const [large, setLarge] = useState(false);
  const [asking, setAsking] = useState(false);

  const accent = resolveAccentColor(useSettings((s) => s.accent));
  const chosen = draft.look ?? scan.look;
  const palette = useWallpaperPalette(isDesktop() && chosen.tint === "wallpaper");
  const wallColour = palette.status === "ready" ? (palette.colors[0] ?? null) : null;
  const look = useMemo(() => withColour(chosen, accent, wallColour), [chosen, accent, wallColour]);
  const skipped = draft.skipped ?? scan.skipped;
  const shared = draft.shared ?? scan.shared;
  /** Something is set differently: what was said about the last run is old news. */
  const set = (next: Partial<Draft>) => {
    tiles.forget();
    useDraft.setState(next);
  };
  const change = (next: Partial<TileLook>) => set({ look: { ...chosen, ...next } });

  const able = useMemo(() => tileable(scan.items), [scan.items]);
  const part = useMemo(() => partOf(scan.items, skipped, shared), [scan.items, skipped, shared]);

  // Pictures exactly as large as the screen shows them: nothing is blurred by scaling.
  const size = Math.max(16, Math.min(256, Math.round(scan.screen ? scan.screen.icon : 48 * (window.devicePixelRatio || 1))));
  const drawn = useSettled(look);
  const before = usePictures(useMemo(() => scan.items.map((item) => item.id), [scan.items]), size, null) ?? NONE;
  const tiled = usePictures(useMemo(() => able.map((item) => item.id), [able]), size, drawn) ?? NONE;
  const folderPictures = useFolderPictures(useMemo(() => Object.values(scan.folders), [scan.folders]), size);
  const after = useMemo(() => {
    const pictures: Record<string, string> = {};
    for (const { id } of part) if (tiled[id]) pictures[id] = tiled[id];
    Object.keys(scan.folders).forEach((id, index) => {
      if (folderPictures?.[index]) pictures[id] = folderPictures[index];
    });
    return pictures;
  }, [part, tiled, scan.folders, folderPictures]);

  const desk = useMemo(() => deskOf(scan), [scan]);
  const wall = useDeskWall(desk.screen);
  // The piece of desktop stays where it is while single icons are switched on and off.
  const counts = useCallback((item: PlacedIcon) => item.kind === "own" || item.kind === "system" || item.kind === "shared", []);
  const arrows = { before: scan.arrows.state !== "other", after: scan.arrows.state === "shown" };
  // While NOVA works, the line runs along: the glass spreads over the desktop, or leaves it.
  const share = tiles.progress && tiles.progress.total > 0 ? tiles.progress.done / tiles.progress.total : 0;
  const sweep = tiles.working === "apply" ? 100 - share * 100 : tiles.working === "restore" ? share * 100 : tiles.done === "apply" ? 0 : tiles.done === "restore" ? 100 : null;
  const preview = { desk, wall, before, after, arrows, counts, turn: look.style };

  const auto = useMutation({
    mutationFn: (enabled: boolean) => callNative<void>("windows_icons_auto", { enabled }),
    onError: (error) => notifyError("Das ließ sich nicht umstellen", error),
    onSettled: () => Promise.all([client.invalidateQueries({ queryKey: SCAN_KEY }), client.invalidateQueries({ queryKey: STATUS_KEY })]),
  });

  return (
    <div>
      <section aria-labelledby="desk-icons" className="border-t border-line pt-3.5 pb-3">
        <h3 id="desk-icons" className="text-[13px] font-medium text-fg">
          Icons aus Glas
        </h3>
        <p className="mt-0.5 mb-3 text-[12px] leading-relaxed text-fg-muted">Jedes Logo bekommt dieselbe Kachel. Auf deinem Desktop ändert sich erst etwas, wenn du auf Anwenden klickst.</p>

        {able.length === 0 ? (
          <div className="flex items-center gap-3 rounded-[14px] border border-dashed border-line px-4 py-4">
            <MousePointerClick size={18} strokeWidth={1.8} aria-hidden className="shrink-0 text-fg-subtle" />
            <p className="text-[12.5px] leading-snug text-fg-muted">Auf deinem Desktop liegen gerade keine Verknüpfungen. Zieh eine App oder ein Spiel dorthin, dann geht es hier los.</p>
          </div>
        ) : (
          <>
            <DeskPreview {...preview} height={220} sweep={sweep} sticky onLarge={() => setLarge(true)} />
            <LargeView {...preview} open={large} onClose={() => setLarge(false)} />
            {!scan.screen && <p className="pt-1 text-[11.5px] leading-snug text-fg-subtle">Windows zeigt deine Desktop-Icons gerade nicht. Die Kacheln siehst du, sobald sie wieder eingeblendet sind.</p>}

            <div className="pt-2 pb-1.5">
              <ChoiceCards
                label="Glas der Icons"
                value={look.style}
                columns={3}
                options={STYLES.map((style) => ({ value: style.value, label: style.label, description: style.mood, preview: <Sample look={{ ...drawn, style: style.value }} size={size} id={(part[0] ?? able[0]!).id} wall={wall} /> }))}
                onChange={(style) => change({ style })}
              />
            </div>

            <Fold title="Mehr einstellen">
              <div className="divide-y divide-line">
                <SliderRow label="Rundung" value={look.corners} min={0} max={100} step={2} defaultValue={DEFAULT_TILE.corners} format={(value) => (value >= 100 ? "Kreis" : percent(value))} onChange={(corners) => change({ corners })} />
                <SliderRow label="Größe der Logos" value={look.logo} min={40} max={88} step={2} defaultValue={DEFAULT_TILE.logo} format={percent} onChange={(logo) => change({ logo })} />
                <SettingLine label="Farbe im Glas" description={look.tint === "accent" ? "NOVAs Akzentfarbe." : look.tint === "wallpaper" ? "Die Farbe, die dein Hintergrundbild prägt." : undefined} stacked>
                  <SegmentedControl label="Farbe im Glas" value={look.tint} options={TINTS} onChange={(tint) => change({ tint })} />
                </SettingLine>
                {look.tint !== "none" && <SliderRow label="Kraft der Farbe" value={look.strength} min={0} max={100} step={5} defaultValue={DEFAULT_TILE.strength} format={percent} onChange={(strength) => change({ strength })} />}
                <SettingLine label="Bilder füllen die Kachel" description="Für Spiele, deren Icon ein ganzes Bild ist.">
                  <Switch label="Bilder füllen die Kachel" checked={look.fill} onChange={(fill) => change({ fill })} />
                </SettingLine>
                <SettingLine label="Neue Icons automatisch anpassen" description={scan.applied ? "Was neu auf deinen Desktop kommt, bekommt gleich die Kachel." : "Geht los, sobald du die Kacheln einmal angewendet hast."}>
                  <Switch label="Neue Icons automatisch anpassen" checked={auto.isPending ? auto.variables : scan.auto} disabled={auto.isPending} onChange={(on) => auto.mutate(on)} />
                </SettingLine>
              </div>
            </Fold>
            <Fold title="Welche Icons" aside={`${part.length} von ${able.length}`}>
              <IconPicker items={able} skipped={skipped} shared={shared} before={before} after={tiled} onSkipped={(next) => set({ skipped: next })} onShared={(next) => set({ shared: next })} />
            </Fold>
            {scan.synced && <p className="pt-2 text-[11.5px] leading-snug text-fg-subtle">Dein Desktop liegt in OneDrive: Auf deinen anderen PCs fehlt den Icons ihr Bild, solange sie hier aus Glas sind.</p>}

            <ActionBar
              state={planState(scan, { look, skipped, shared })}
              count={part.length}
              missing={part.filter((item) => !item.dressed).length}
              dressed={able.filter((item) => item.dressed).length}
              working={tiles.working}
              progress={tiles.progress}
              outcome={tiles.outcome}
              error={tiles.error}
              onApply={() => tiles.apply({ look, skipped, shared })}
              onRestore={() => setAsking(true)}
            />
            <ConfirmDialog
              open={asking}
              title="Icons zurück auf Original?"
              description="Jede Verknüpfung bekommt genau die Datei zurück, die sie vorher war. Was du hier eingestellt hast, merkt sich NOVA."
              confirmLabel="Zurück auf Original"
              cancelLabel="Abbrechen"
              onConfirm={tiles.restore}
              onClose={() => setAsking(false)}
            />
          </>
        )}
      </section>
      <ArrowsRow arrows={scan.arrows} />
      <FoldersPart scan={scan} plain={before} size={size} accent={accent} />
    </div>
  );
}

/** One of the user's own icons in a style, on the user's own wallpaper. */
function Sample({ look, size, id, wall }: { look: TileLook; size: number; id: string; wall: string | null }) {
  const url = usePictures(
    useMemo(() => [id], [id]),
    size,
    look,
  )?.[id];
  return (
    <span className="grid size-full place-items-center bg-[#23406b] bg-cover bg-center" style={wall ? { backgroundImage: `url("${wall}")` } : undefined}>
      {url ? <img src={url} alt="" draggable={false} className="size-12" /> : <Skeleton className="size-11 rounded-[12px]" />}
    </span>
  );
}
