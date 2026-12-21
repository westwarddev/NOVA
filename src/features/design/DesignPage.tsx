import { useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { ChevronRight, Dices, Eye, type LucideIcon, Redo2, RotateCcw, Undo2, X } from "lucide-react";
import { motion } from "motion/react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { revealWhenThere } from "@/app/spot";
import { StartIcon, WidgetsIcon } from "@/components/icons";
import { Page, PageHeader } from "@/components/layout/PageHeader";
import { SegmentedControl } from "@/components/ui/SegmentedControl";
import { DESIGN_PRESETS, type NovaDesign, presetOf, sameDesign, surprise, withCorners, wearDesign } from "@/design/design";
import { useWallpaperBackdrop } from "@/design/wallpaper";
import { DOCK_APPS_KEY, DOCK_ARRANGED_KEY, dockApps, dockArranged, type PinnedApp, previewDock, resetDockApps, editDockWidgets } from "@/features/dock/api";
import { SAMPLE_DOCK_APPS } from "@/features/dock/sampleApps";
import type { DockApp } from "@/features/dock/types";
import type { SceneId } from "@/features/island/types";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { DeskOnStage } from "./desktop/DeskOnStage";
import { AskDesign } from "./studio/AskDesign";
import { DesignStage, type StageAdjust, type StageBackdrop } from "./studio/DesignStage";
import { Inspector, type InspectorTab } from "./studio/Inspector";
import { useMyDesigns } from "./studio/myDesigns";
import { PresetStrip } from "./studio/PresetStrip";
import { useDesign } from "./studio/useDesign";

const HEADING = "mb-3 text-[11px] font-semibold tracking-[0.16em] text-fg-subtle uppercase";

/** Kept in the window's own storage: the hint over the stage shows until the first surface is picked. */
export const HINT_KEY = "nova.studio.hinted";

const BACKDROPS: readonly { value: StageBackdrop; label: string }[] = [
  { value: "desktop", label: "Dein Desktop" },
  { value: "light", label: "Hell" },
  { value: "dark", label: "Dunkel" },
];

/** What the island can show on the stage, to see the design in every moment. */
const SCENES: readonly { value: SceneId; label: string }[] = [
  { value: "idle", label: "Ruhe" },
  { value: "music", label: "Musik" },
  { value: "aiReply", label: "NOVA spricht" },
  { value: "ringing", label: "Anruf" },
  { value: "notification", label: "Nachricht" },
];

/** While these change, the stage's dock shows its magnification as if the pointer rested on it. */
const DEMO_TAGS = new Set(["dock.magnify", "dock.iconSize", "dock.spacing", "dock.reach", "motion"]);
const DEMO_MS = 1400;

function greetingFor(hour: number, name: string): string {
  const time = hour < 11 ? "Guten Morgen" : hour < 18 ? "Guten Tag" : "Guten Abend";
  return name ? `${time}, ${name}` : time;
}

function hinted(): boolean {
  try {
    return localStorage.getItem(HINT_KEY) === "1";
  } catch {
    return true;
  }
}

/** What another part of NOVA can ask for ("Dock gestalten" in the dock, "Ordner färben" in the search). */
const PARTS: Record<string, { tab: InspectorTab; bar?: "nova" | "windows"; heading?: string }> = {
  style: { tab: "style" },
  island: { tab: "island" },
  dock: { tab: "dock", bar: "nova" },
  taskbar: { tab: "dock", bar: "windows" },
  desktop: { tab: "desktop" },
  icons: { tab: "desktop", heading: "desk-icons" },
  folders: { tab: "desktop", heading: "desk-folders" },
  window: { tab: "window" },
};

/** Which bar the Dock tab shows, where windows/BarPanel.tsx keeps it. */
function showBar(bar: "nova" | "windows"): void {
  try {
    localStorage.setItem("nova.studio.bar", bar);
  } catch {
    // Without storage the tab opens on the dock; the taskbar is one click away.
  }
}

/**
 * Gestalten (NOVA 2.0): the Design Studio. The stage is the user's desktop in miniature,
 * the island at the top, NOVA's window in the middle, the dock at the bottom; a click on
 * one opens it in the inspector, a grip on it can be dragged. Hovering a design shows it on
 * the stage, a click puts it on, everything can be taken back. What changes here changes at
 * once, everywhere.
 */
export default function DesignPage() {
  const studio = useDesign();
  const navigate = useUi((s) => s.navigate);
  const name = useSettings((s) => s.displayName);
  const mine = useMyDesigns((s) => s.designs);
  const [tab, setTab] = useState<InspectorTab>(() => PARTS[useUi.getState().designTab ?? ""]?.tab ?? "style");
  // Grows when a bar was asked for, so the Dock tab reads again which one to show.
  const [barAsked, setBarAsked] = useState(0);
  // "Dock gestalten" from the dock itself: straight to its tab.
  const designTab = useUi((s) => s.designTab);
  useEffect(() => {
    const asked = PARTS[designTab ?? ""];
    if (asked) setTab(asked.tab);
    if (asked?.bar) {
      showBar(asked.bar);
      setBarAsked((times) => times + 1);
    }
    if (asked?.heading) revealWhenThere(asked.heading);
    if (designTab) useUi.getState().clearDesignTab();
  }, [designTab]);
  const [peek, setPeek] = useState<{ design: NovaDesign; name: string } | null>(null);
  const [holding, setHolding] = useState(false);
  const [rolls, setRolls] = useState(0);
  const [backdrop, setBackdrop] = useState<StageBackdrop>("desktop");
  const [scene, setScene] = useState<SceneId>("music");
  const [demo, setDemo] = useState(false);
  const [hint, setHint] = useState(() => !hinted());
  // Fetched once here: every stage on the page shares the same picture of the desktop.
  const wallpaper = useWallpaperBackdrop(isDesktop());
  const client = useQueryClient();
  const pinned = useQuery({ queryKey: DOCK_APPS_KEY, queryFn: dockApps, enabled: isDesktop(), staleTime: 30_000 });
  // On the stage: the pinned apps and a few open ones (the stage is narrower than a screen).
  const apps: readonly DockApp[] = useMemo(() => (pinned.data?.length ? [...pinned.data.filter((app) => app.pinned), ...pinned.data.filter((app) => !app.pinned).slice(0, 3)] : SAMPLE_DOCK_APPS), [pinned.data]);
  const arranged = useQuery({ queryKey: DOCK_ARRANGED_KEY, queryFn: dockArranged, enabled: isDesktop() });
  // The dock on the desktop sends its apps whenever they change (dragged, pinned, opened).
  useEffect(() => {
    if (!isDesktop()) return;
    const stop = listen<PinnedApp[]>("dock://apps", ({ payload }) => {
      client.setQueryData(DOCK_APPS_KEY, payload);
      void client.invalidateQueries({ queryKey: DOCK_ARRANGED_KEY });
    });
    return () => void stop.then((unlisten) => unlisten());
  }, [client]);

  const { undo, redo, apply: put } = studio;
  const demoTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const apply = useCallback(
    (change: NovaDesign | ((now: NovaDesign) => NovaDesign), tag?: string) => {
      put(change, tag);
      if (tag && DEMO_TAGS.has(tag)) {
        setDemo(true);
        if (demoTimer.current) clearTimeout(demoTimer.current);
        demoTimer.current = setTimeout(() => setDemo(false), DEMO_MS);
      }
    },
    [put],
  );
  useEffect(() => () => void (demoTimer.current && clearTimeout(demoTimer.current)), []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey)) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest("input, textarea, [contenteditable=true]")) return;
      const key = event.key.toLowerCase();
      if (key === "z" && !event.shiftKey) {
        event.preventDefault();
        undo();
      } else if (key === "y" || (key === "z" && event.shiftKey)) {
        event.preventDefault();
        redo();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [undo, redo]);

  const pick = (next: InspectorTab) => {
    setTab(next);
    if (hint && next !== "style") dismissHint();
  };
  const dismissHint = () => {
    setHint(false);
    try {
      localStorage.setItem(HINT_KEY, "1");
    } catch {
      // Not kept: it shows once more next time.
    }
  };
  const adjust = (what: StageAdjust, value: number) => {
    if (what === "dockSize") apply((now) => ({ ...now, dock: { ...now.dock, iconSize: value } }), "dock.iconSize");
    else if (what === "islandScale") apply((now) => ({ ...now, island: { ...now.island, look: { ...now.island.look, scale: value } } }), "island.scale");
    else apply((now) => withCorners(now, value), "corners");
  };

  // Which design this is: a preset or an own one by name, else what it started from.
  const named = presetOf(studio.design) ?? mine.find((m) => sameDesign(wearDesign(studio.design, m.design), studio.design)) ?? null;
  const baseOf = (id: string | null) => DESIGN_PRESETS.find((p) => p.id === id) ?? mine.find((m) => m.id === id) ?? null;
  const base = named ? null : baseOf(studio.base);
  const description = named ? `Design: ${named.name}. Klick auf Island, Fenster oder Dock, um sie zu gestalten.` : base ? `${base.name}, von dir angepasst. Klick auf Island, Fenster oder Dock, um weiterzumachen.` : "Dein eigenes Design. Klick auf Island, Fenster oder Dock, um sie zu gestalten.";

  const shown = peek?.design ?? (holding && studio.before ? studio.before : studio.design);
  const badge = peek ? `Vorschau: ${peek.name}` : holding ? "Vorher" : null;

  return (
    <Page>
      <PageHeader
        title="Gestalten"
        description={description}
        actions={
          <div className="glass flex items-center gap-1 rounded-full p-1">
            {base && (
              <>
                <button
                  type="button"
                  onClick={() => apply((now) => wearDesign(now, base.design), "reset")}
                  className="flex h-8 items-center gap-1.5 rounded-full px-3 text-[12.5px] font-medium text-fg-muted transition-colors hover:bg-white/[0.07] hover:text-fg"
                >
                  <RotateCcw size={13} aria-hidden />
                  Zurück zu {base.name}
                </button>
                <span className="mx-1 h-5 w-px bg-line" aria-hidden />
              </>
            )}
            <ToolButton icon={Undo2} label="Rückgängig (Strg+Z)" disabled={!studio.canUndo} onClick={studio.undo} />
            <ToolButton icon={Redo2} label="Wiederholen (Strg+Y)" disabled={!studio.canRedo} onClick={studio.redo} />
            <span className="mx-1 h-5 w-px bg-line" aria-hidden />
            <button
              type="button"
              aria-pressed={holding}
              disabled={!studio.before}
              title="Gedrückt halten: So sah es vorher aus"
              onPointerDown={() => setHolding(true)}
              onPointerUp={() => setHolding(false)}
              onPointerLeave={() => setHolding(false)}
              onKeyDown={(event) => (event.key === " " || event.key === "Enter") && setHolding(true)}
              onKeyUp={() => setHolding(false)}
              className={cn("flex h-8 items-center gap-1.5 rounded-full px-3 text-[12.5px] font-medium transition-colors disabled:opacity-40", holding ? "bg-white/15 text-fg" : "text-fg-muted hover:bg-white/[0.07] hover:text-fg")}
            >
              <Eye size={14} aria-hidden />
              Vorher
            </button>
            <button
              type="button"
              onClick={() => {
                setRolls((r) => r + 1);
                apply((now) => surprise(now), "surprise");
              }}
              className="flex h-8 items-center gap-1.5 rounded-full bg-accent px-3.5 text-[12.5px] font-semibold text-on-accent shadow-[0_6px_18px_-8px_var(--color-accent)] transition-transform active:scale-[0.96]"
            >
              <motion.span key={rolls} initial={{ rotate: rolls ? -180 : 0, scale: rolls ? 0.6 : 1 }} animate={{ rotate: 0, scale: 1 }} transition={{ type: "spring", stiffness: 380, damping: 18 }} className="grid">
                <Dices size={14} aria-hidden />
              </motion.span>
              Überrasch mich
            </button>
          </div>
        }
      />

      <div className="grid items-start gap-5 min-[1120px]:grid-cols-[minmax(0,1fr)_380px]">
        <div className="flex min-w-0 flex-col gap-4">
          <div className="relative">
            <DesignStage
              design={shown}
              islandBase={studio.island}
              wallpaper={wallpaper}
              apps={apps}
              backdrop={backdrop}
              scene={scene}
              selected={tab === "style" || tab === "desktop" ? null : tab}
              onSelect={pick}
              onAdjust={peek || holding ? undefined : adjust}
              dockDemo={demo}
              widgets={studio.widgets}
              badge={badge}
              behind={<DeskOnStage ground={backdrop === "light" ? "#dfe5f1" : backdrop === "dark" ? "#0c0d11" : (wallpaper ?? "#1b2940")} design={shown} editing={tab === "desktop"} />}
              bare={tab === "desktop"}
              greeting={greetingFor(new Date().getHours(), name)}
              // The desktop's widgets may lie in every corner: there it stands below the stage.
              corner={tab === "desktop" ? undefined : <SegmentedControl label="Hintergrund der Bühne" value={backdrop} options={BACKDROPS} onChange={setBackdrop} />}
              className="shadow-[0_40px_80px_-40px_rgb(0_0_0/0.9)]"
            />
            {hint && (
              <div role="note" className="nova-studio-hint absolute top-[42%] left-1/2 z-20 flex max-w-[360px] -translate-x-1/2 items-start gap-3 rounded-[16px] border border-white/15 bg-[#0d101a]/90 px-4 py-3 text-[12.5px] leading-relaxed text-white shadow-[0_20px_50px_-10px_rgb(0_0_0/0.7)] backdrop-blur-xl">
                <span className="mt-1 size-2 shrink-0 animate-pulse rounded-full bg-accent shadow-[0_0_10px_var(--color-accent)]" aria-hidden />
                <span className="min-w-0 flex-1">
                  <b className="block text-[13px] font-semibold">So geht&apos;s</b>
                  Klick auf die Island, das Fenster oder das Dock. Rechts stellst du es ein, und am Griff kannst du direkt ziehen.
                </span>
                <button type="button" aria-label="Hinweis schließen" onClick={dismissHint} className="-mt-1 -mr-1 grid size-7 shrink-0 place-items-center rounded-full text-white/60 transition-colors hover:bg-white/10 hover:text-white">
                  <X size={14} aria-hidden />
                </button>
              </div>
            )}
          </div>
          {tab === "desktop" && (
            <div className="flex flex-wrap items-center gap-2.5">
              <span className="text-[12px] text-fg-subtle">Hintergrund der Bühne:</span>
              <SegmentedControl label="Hintergrund der Bühne" value={backdrop} options={BACKDROPS} onChange={setBackdrop} />
            </div>
          )}
          {tab === "island" && (
            <div className="flex flex-wrap items-center gap-2.5">
              <span className="text-[12px] text-fg-subtle">Die Island zeigt:</span>
              <SegmentedControl label="Was die Island auf der Bühne zeigt" value={scene} options={SCENES} onChange={setScene} />
            </div>
          )}
          <AskDesign
            ready={studio.ready}
            design={studio.design}
            widgets={studio.widgets}
            islandBase={studio.island}
            wallpaper={wallpaper}
            apps={apps}
            onApply={(design) => {
              // Someone who tells NOVA what they want needs no hint where to click.
              if (hint) dismissHint();
              apply(design);
            }}
            onWidgets={studio.setWidgets}
            onPeek={(design, label) => setPeek(design ? { design, name: label ?? "" } : null)}
          />
          <section aria-labelledby="design-presets">
            <h2 id="design-presets" className={HEADING}>
              Designs
            </h2>
            <PresetStrip
              design={studio.design}
              islandBase={studio.island}
              wallpaper={wallpaper}
              apps={apps}
              base={studio.base}
              onPeek={(design, label) => setPeek(design ? { design, name: label ?? "" } : null)}
              onApply={(design, id) => {
                studio.setBase(id);
                apply(design, "preset");
              }}
            />
          </section>
        </div>
        <div className="flex min-[1120px]:sticky min-[1120px]:top-3 min-[1120px]:max-h-[calc(100vh-150px)]">
          <Inspector
            tab={tab}
            barAsked={barAsked}
            onTab={pick}
            design={studio.design}
            apply={apply}
            dock={{
              enabled: studio.dock.enabled,
              desktop: studio.desktop,
              onEnabled: studio.setDockEnabled,
              hide: studio.dock.hide,
              onHide: studio.setDockHide,
              arranged: arranged.data ?? false,
              onResetApps: () => void resetDockApps().then(() => client.invalidateQueries({ queryKey: DOCK_ARRANGED_KEY }), (error: unknown) => notifyError("Die Apps ließen sich nicht zurücksetzen", error)),
              onPreview: () => void previewDock(10).catch((error: unknown) => notifyError("Das Dock ließ sich nicht zeigen", error)),
              widgets: studio.widgets,
              onWidgets: studio.setWidgets,
              onEditOnDock: () => void editDockWidgets().catch((error: unknown) => notifyError("Das Dock ließ sich nicht bearbeiten", error)),
            }}
          />
        </div>
      </div>

      <section aria-labelledby="design-more" className="mt-9">
        <h2 id="design-more" className={HEADING}>
          Mehr gestalten
        </h2>
        <div className="grid grid-cols-1 gap-3 min-[860px]:grid-cols-2">
          <PartCard icon={WidgetsIcon} title="Widgets" description="Alle Widgets ansehen, einstellen und zur Startseite hinzufügen" onOpen={() => navigate("studio")} />
          <PartCard icon={StartIcon} title="Startseite" description="Widgets anordnen, Größen ändern und Layouts wechseln" onOpen={() => navigate("home")} />
        </div>
      </section>
    </Page>
  );
}

function ToolButton({ icon: Icon, label, disabled, onClick }: { icon: LucideIcon; label: string; disabled: boolean; onClick: () => void }) {
  return (
    <button type="button" aria-label={label} title={label} disabled={disabled} onClick={onClick} className="grid size-8 place-items-center rounded-full text-fg-muted transition-colors hover:bg-white/[0.07] hover:text-fg disabled:opacity-35 disabled:hover:bg-transparent">
      <Icon size={15} aria-hidden />
    </button>
  );
}

/** One part of NOVA that has its own designer; a click goes there. */
function PartCard({ icon: Icon, title, description, onOpen }: { icon: LucideIcon; title: string; description: string; onOpen: () => void }) {
  return (
    <button
      type="button"
      onClick={onOpen}
      className="glass group flex items-center gap-4 rounded-widget p-4 text-left transition-[background-color,transform] duration-200 ease-nova hover:bg-white/[0.04] active:scale-[0.992]"
    >
      <span className="flex size-11 shrink-0 items-center justify-center rounded-[14px] border border-line bg-white/[0.04] text-accent-text">
        <Icon size={19} strokeWidth={1.8} aria-hidden />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-[14px] font-semibold text-fg">{title}</span>
        <span className="block text-[12.5px] leading-snug text-fg-muted">{description}</span>
      </span>
      <ChevronRight size={17} aria-hidden className="shrink-0 text-fg-subtle transition-transform duration-200 group-hover:translate-x-0.5 group-hover:text-fg-muted" />
    </button>
  );
}
