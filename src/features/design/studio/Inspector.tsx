import { ChevronDown, ExternalLink, Eye, ImageIcon, type LucideIcon, MonitorUp } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type KeyboardEvent, type ReactNode, useEffect, useState } from "react";
import { DesktopIcon, DockIcon, IslandIcon, StyleIcon, WindowIcon } from "@/components/icons";
import { type Choice, ChoiceCards, ColorPicker, SegmentedControl, SettingLine, SliderRow } from "@/components/settings-kit";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Switch } from "@/components/ui/Switch";
import { type BackdropGradient, gradientCss, GRADIENT_PRESETS, presetGradient, UI_FONTS, type UiFont } from "@/design/backdrop";
import { accentFollowsWallpaper, accentOf, DESIGN_PRESETS, cornersOf, type Material, materialOf, type Motion, motionOf, type NovaDesign, withAccent, withCorners, withMaterial, withMotion, withWallpaperAccent } from "@/design/design";
import type { DockHide, DockWidget } from "@/features/dock/types";
import type { IslandTheme } from "@/features/island/types";
import { cn } from "@/lib/cn";
import { useUi } from "@/stores/ui";
import { DesktopPanel } from "../desktop/DesktopPanel";
import { BarPanel } from "../windows/BarPanel";
import { WindowsOf } from "../windows/WindowsOf";
import { SURFACE_LABEL, type Surface } from "./DesignStage";
import { DockWorkshop } from "./DockWorkshop";
import "./studio.css";

/** "desktop" is what lies on the desktop itself (icons, widgets); it has no spot on the stage. */
export type InspectorTab = "style" | "desktop" | Surface;

const TABS: readonly { id: InspectorTab; label: string; icon: LucideIcon }[] = [
  { id: "style", label: "Stil", icon: StyleIcon },
  { id: "island", label: SURFACE_LABEL.island, icon: IslandIcon },
  { id: "dock", label: SURFACE_LABEL.dock, icon: DockIcon },
  { id: "desktop", label: "Desktop", icon: DesktopIcon },
  { id: "window", label: SURFACE_LABEL.window, icon: WindowIcon },
];

/** Accents that read on dark glass, by name. */
const ACCENTS: readonly { color: string; name: string }[] = [
  { color: "#8fb6ff", name: "Gletscherblau" },
  { color: "#c9a2ff", name: "Flieder" },
  { color: "#7ef0d4", name: "Polarlicht" },
  { color: "#ffb86b", name: "Glut" },
  { color: "#ff7eb3", name: "Neonrosa" },
  { color: "#9cf06a", name: "Limette" },
  { color: "#6ad7ff", name: "Eis" },
  { color: "#f5f5f7", name: "Weiß" },
];

const percent = (value: number) => `${value} %`;
const pixels = (value: number) => `${value} px`;

interface PanelProps {
  design: NovaDesign;
  apply: (change: (now: NovaDesign) => NovaDesign, tag?: string) => void;
}

/** The real dock on the desktop, from the Dock tab. */
export interface DockControls {
  enabled: boolean;
  hide: DockHide;
  onHide: (hide: DockHide) => void;
  /** The user arranged the dock's apps (else they follow the taskbar's pins). */
  arranged: boolean;
  onResetApps: () => void;
  /** In the NOVA app (not the browser preview). */
  desktop: boolean;
  onEnabled: (enabled: boolean) => void;
  onPreview: () => void;
  /** The widgets in the bar. */
  widgets?: readonly DockWidget[];
  onWidgets?: (widgets: DockWidget[]) => void;
  /** The dock's own edit mode (shown for a while if it is off). */
  onEditOnDock?: () => void;
}

interface InspectorProps extends PanelProps {
  tab: InspectorTab;
  onTab: (tab: InspectorTab) => void;
  dock: DockControls;
  /** Another number: somebody asked for one of the two bars, and the Dock tab opens on it. */
  barAsked?: number;
}

/**
 * The Design Studio's inspector: "Stil" changes everything at once, the other tabs one
 * surface each. Few controls at first; the fine ones wait under "Mehr".
 */
export function Inspector({ tab, onTab, design, apply, dock, barAsked }: InspectorProps) {
  // The arrow keys (and Home, End) go from tab to tab; the row is one tab stop.
  const onTabKey = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    const at = TABS.findIndex((item) => item.id === tab);
    const to = event.key === "ArrowRight" ? at + 1 : event.key === "ArrowLeft" ? at - 1 : event.key === "Home" ? 0 : event.key === "End" ? TABS.length - 1 : null;
    if (to === null) return;
    event.preventDefault();
    const next = (to + TABS.length) % TABS.length;
    onTab(TABS[next]!.id);
    event.currentTarget.querySelectorAll<HTMLElement>("[role=tab]")[next]?.focus();
  };
  return (
    <div className="glass flex min-h-0 flex-col overflow-hidden rounded-widget">
      <div role="tablist" aria-label="Was du gestaltest" onKeyDown={onTabKey} className="grid grid-cols-5 gap-0.5 border-b border-line p-1.5">
        {TABS.map(({ id, label, icon: Icon }) => {
          const active = tab === id;
          return (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={active}
              tabIndex={active ? 0 : -1}
              onClick={() => onTab(id)}
              className={cn("relative flex flex-col items-center gap-1 rounded-[12px] px-1 py-2 text-[12px] font-medium transition-colors", active ? "text-fg" : "text-fg-muted hover:bg-white/[0.04] hover:text-fg")}
            >
              {active && <motion.span layoutId="design-tab" className="absolute inset-0 rounded-[12px] bg-white/[0.08] ring-1 ring-white/10" transition={{ type: "spring", stiffness: 520, damping: 40 }} />}
              <Icon size={20} className={cn("relative", active && "icon-on text-accent-text")} aria-hidden />
              <span className="relative">{label}</span>
            </button>
          );
        })}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-4 py-2">
        <AnimatePresence mode="wait" initial={false}>
          <motion.div key={tab} role="tabpanel" initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -4 }} transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}>
            {tab === "style" && <StylePanel design={design} apply={apply} />}
            {tab === "island" && <IslandPanel design={design} apply={apply} />}
            {tab === "dock" && <BarPanel key={barAsked} dock={<DockPanel design={design} apply={apply} controls={dock} />} />}
            {tab === "desktop" && <DesktopPanel />}
            {tab === "window" && <WindowsOf nova={<WindowPanel design={design} apply={apply} />} design={design} />}
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
  );
}

/** Fine controls, folded away until asked for. */
function More({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="py-2">
      <button type="button" aria-expanded={open} onClick={() => setOpen((o) => !o)} className="flex items-center gap-1.5 rounded-full px-1 py-1 text-[12.5px] font-medium text-fg-muted transition-colors hover:text-fg">
        <ChevronDown size={14} className={cn("transition-transform duration-300 ease-nova", open && "rotate-180")} aria-hidden />
        {open ? "Weniger" : "Mehr einstellen"}
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }} className="overflow-hidden">
            {children}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** A small swatch of a material, for its card. */
function MaterialSwatch({ material }: { material: Material }) {
  const fill = material === "glass" ? "linear-gradient(180deg, rgb(40 46 56 / 0.75), rgb(12 14 18 / 0.85))" : material === "frost" ? "linear-gradient(180deg, rgb(255 255 255 / 0.32), rgb(255 255 255 / 0.14))" : "#000";
  return (
    <span className="relative block h-full w-full" style={{ background: "linear-gradient(135deg, #2c4a6e, #4b2f7a 60%, #101726)" }}>
      <span className="absolute inset-x-3 bottom-2.5 h-6 rounded-[8px] border border-white/20" style={{ background: fill, backdropFilter: material === "black" ? undefined : "blur(8px)" }} />
    </span>
  );
}

const MATERIALS: readonly Choice<Material>[] = [
  { value: "glass", label: "Glas", preview: <MaterialSwatch material="glass" /> },
  { value: "frost", label: "Matt", preview: <MaterialSwatch material="frost" /> },
  { value: "black", label: "Schwarz", preview: <MaterialSwatch material="black" /> },
];

/** A dot that moves the way the style moves (it runs while the card is pointed at or chosen). */
function MotionSwatch({ style }: { style: Motion }) {
  return (
    <span className="nova-motion-track">
      <span className="nova-motion-dot" data-style={style} />
    </span>
  );
}

const MOTIONS: readonly Choice<Motion>[] = [
  { value: "springy", label: "Federnd", preview: <MotionSwatch style="springy" /> },
  { value: "soft", label: "Weich", preview: <MotionSwatch style="soft" /> },
  { value: "minimal", label: "Ruhig", preview: <MotionSwatch style="minimal" /> },
];

function StylePanel({ design, apply }: PanelProps) {
  const accent = accentOf(design).toLowerCase();
  const fromWallpaper = accentFollowsWallpaper(design);
  return (
    <div>
      <p className="py-2 text-[12.5px] leading-relaxed text-fg-muted">Das gilt überall: Fenster, Island und Dock ändern sich zusammen.</p>
      <SettingLine label="Akzentfarbe" description={fromWallpaper ? "Folgt deinem Hintergrundbild: Wechselst du es, wechselt die Farbe mit." : undefined} stacked>
        <ColorPicker
          label="Akzentfarbe"
          value={fromWallpaper ? null : accent}
          swatches={ACCENTS.map((a) => a.color)}
          swatchName={(swatch) => ACCENTS.find((a) => a.color === swatch)?.name ?? swatch}
          autoLabel="Vom Hintergrundbild"
          onChange={(color) => apply((now) => (color ? withAccent(now, color) : withWallpaperAccent(now, accentOf(now))), "accent")}
        />
      </SettingLine>
      <div className="py-3.5">
        <ChoiceCards label="Material" value={materialOf(design)} options={MATERIALS} onChange={(material) => apply((now) => withMaterial(now, material), "material")} />
      </div>
      <SliderRow label="Ecken" description="Links kantig, rechts rund." value={cornersOf(design)} min={60} max={150} step={5} defaultValue={110} format={percent} onChange={(value) => apply((now) => withCorners(now, value), "corners")} />
      <div className="py-3.5">
        <ChoiceCards label="Bewegung" value={motionOf(design)} options={MOTIONS} onChange={(style) => apply((now) => withMotion(now, style), "motion")} />
      </div>
    </div>
  );
}

/** A small picture of a form: the bar on or off the screen's edge. */
function FormSwatch({ top, edge }: { top: boolean; edge: boolean }) {
  return (
    <span className="relative block h-full w-full bg-[linear-gradient(135deg,#2c4a6e,#4b2f7a_60%,#101726)]">
      <span
        className={cn("absolute left-1/2 h-3.5 w-16 -translate-x-1/2 bg-black", top ? (edge ? "top-0 rounded-b-[7px]" : "top-1.5 rounded-[7px]") : edge ? "bottom-0 rounded-t-[7px]" : "bottom-1.5 rounded-[7px]")}
      />
    </span>
  );
}

const ISLAND_FORMS: readonly Choice<"edge" | "floating">[] = [
  { value: "edge", label: "Am Rand", description: "Schwarz, oben", preview: <FormSwatch top edge /> },
  { value: "floating", label: "Schwebend", description: "Unter dem Rand", preview: <FormSwatch top edge={false} /> },
];

const ISLAND_THEMES: readonly { value: Extract<IslandTheme, "black" | "glass" | "white">; label: string }[] = [
  { value: "black", label: "Schwarz" },
  { value: "glass", label: "Glas" },
  { value: "white", label: "Weiß" },
];

function IslandPanel({ design, apply }: PanelProps) {
  const navigate = useUi((s) => s.navigate);
  const island = design.island;
  const theme = island.theme === "custom" ? "glass" : island.theme;
  return (
    <div>
      <div className="py-3.5">
        <ChoiceCards label="Form der Island" columns={2} value={island.edge ? "edge" : "floating"} options={ISLAND_FORMS} onChange={(form) => apply((now) => ({ ...now, island: { ...now.island, edge: form === "edge" } }), "island.edge")} />
      </div>
      {!island.edge && (
        <SettingLine label="Design" description="Am Rand ist die Island immer schwarz.">
          <SegmentedControl label="Design der Island" value={theme} options={ISLAND_THEMES} onChange={(value) => apply((now) => ({ ...now, island: { ...now.island, theme: value } }), "island.theme")} />
        </SettingLine>
      )}
      <SliderRow label="Größe" value={island.look.scale} min={80} max={130} step={5} defaultValue={100} format={percent} onChange={(scale) => apply((now) => ({ ...now, island: { ...now.island, look: { ...now.island.look, scale } } }), "island.scale")} />
      <More>
        <SliderRow label="Ecken" value={island.look.radius} min={6} max={30} defaultValue={22} format={pixels} onChange={(radius) => apply((now) => ({ ...now, island: { ...now.island, look: { ...now.island.look, radius } } }), "island.radius")} />
        <SliderRow label="Höhe" value={island.look.closedHeight} min={30} max={46} defaultValue={38} format={pixels} onChange={(closedHeight) => apply((now) => ({ ...now, island: { ...now.island, look: { ...now.island.look, closedHeight } } }), "island.height")} />
      </More>
      <button type="button" onClick={() => navigate("island")} className="mb-3 flex w-full items-center justify-between rounded-[14px] border border-line bg-white/[0.02] px-3.5 py-3 text-left transition-colors hover:border-line-strong hover:bg-white/[0.05]">
        <span>
          <span className="block text-[13px] font-medium text-fg">Island im Detail</span>
          <span className="block text-[12px] text-fg-muted">Was sie zeigt, Seitenslots, Vorlagen, Szenen</span>
        </span>
        <ExternalLink size={14} className="text-fg-subtle" aria-hidden />
      </button>
    </div>
  );
}

/** The dock: on the desktop or not, then its areas (Form, Farbe, Symbole, Inhalt, Verhalten). */
function DockPanel({ design, apply, controls }: PanelProps & { controls: DockControls }) {
  return (
    <div>
      <DockOnDesktop {...controls} />
      <DockWorkshop design={design} apply={apply} controls={controls} />
    </div>
  );
}

/** The calm backgrounds of NOVA's own designs, once each. */
const CALM_BACKGROUNDS: readonly { name: string; gradient: BackdropGradient }[] = DESIGN_PRESETS.flatMap((preset) =>
  preset.design.window.backdropGradient ? [{ name: preset.name, gradient: preset.design.window.backdropGradient }] : [],
).filter((calm, index, all) => all.findIndex((other) => sameGradient(other.gradient, calm.gradient)) === index);

function sameGradient(a: BackdropGradient | null, b: BackdropGradient | null): boolean {
  return Boolean(a && b) && JSON.stringify(a!.colors) === JSON.stringify(b!.colors) && a!.style === b!.style;
}

/** One background to choose: a square of it, ringed in the accent when chosen. */
function BackgroundTile({ label, picked, background, onPick, children }: { label: string; picked: boolean; background: string; onPick: () => void; children?: ReactNode }) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={picked}
      aria-label={label}
      title={label}
      onClick={onPick}
      className={cn("grid aspect-square place-items-center rounded-[10px] ring-offset-2 ring-offset-[var(--color-canvas)] transition-[transform,box-shadow] duration-200 ease-nova hover:scale-105", picked ? "ring-2 ring-accent" : "ring-1 ring-white/10")}
      style={{ background }}
    >
      {children}
    </button>
  );
}

/** How long "auf dem Desktop zeigen" shows the dock. */
const PREVIEW_SECONDS = 10;

/** The dock on the real desktop: in the taskbar's place, or for a moment to see it there. */
export function DockOnDesktop({ enabled, desktop, onEnabled, onPreview }: DockControls) {
  const [asking, setAsking] = useState(false);
  const [showing, setShowing] = useState(false);
  useEffect(() => {
    if (!showing) return;
    const timer = setTimeout(() => setShowing(false), PREVIEW_SECONDS * 1000);
    return () => clearTimeout(timer);
  }, [showing]);
  return (
    <div className={cn("mb-2.5 rounded-[16px] border p-2.5 pr-3 transition-colors", enabled ? "border-accent/40 bg-accent/[0.06]" : "border-line bg-white/[0.02]")}>
      <div className="flex items-center gap-3">
        <span className={cn("grid size-9 shrink-0 place-items-center rounded-[11px] transition-colors", enabled ? "bg-accent text-on-accent" : "bg-white/[0.06] text-accent-text")}>
          <MonitorUp size={16} aria-hidden />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block text-[13px] font-medium text-fg">Dock statt Taskleiste</span>
          <span className="block text-[11.5px] leading-snug text-fg-muted">
            {desktop
              ? enabled
                ? "Ersetzt gerade die Taskleiste. Aus holt sie sofort zurück."
                : "Nimmt den Platz der Taskleiste ein."
              : "Das geht nur in der NOVA-App auf deinem PC."}
          </span>
        </span>
        <Switch label="Dock statt Taskleiste" checked={enabled} disabled={!desktop} onChange={(on) => (on ? setAsking(true) : onEnabled(false))} />
      </div>
      {desktop && !enabled && (
        <button
          type="button"
          disabled={showing}
          onClick={() => {
            setShowing(true);
            onPreview();
          }}
          className="mt-2 ml-12 flex h-7 items-center gap-1.5 rounded-full border border-line px-2.5 text-[12px] font-medium text-fg-muted transition-colors hover:border-line-strong hover:text-fg disabled:opacity-60"
        >
          <Eye size={12} aria-hidden />
          {showing ? `Auf dem Desktop, ${PREVIEW_SECONDS} Sekunden …` : `${PREVIEW_SECONDS} Sekunden auf dem Desktop zeigen`}
        </button>
      )}
      <ConfirmDialog
        open={asking}
        title="Dock statt Taskleiste?"
        description="NOVAs Dock nimmt den Platz der Taskleiste ein, und die Taskleiste wird ausgeblendet. Die Symbole unten rechts erreichst du über den Pfeil im Dock. Ausschalten holt die Taskleiste sofort zurück, ebenso wenn du NOVA beendest."
        confirmLabel="Dock einschalten"
        cancelLabel="Abbrechen"
        onConfirm={() => {
          setAsking(false);
          onEnabled(true);
        }}
        onClose={() => setAsking(false)}
      />
    </div>
  );
}

function WindowPanel({ design, apply }: PanelProps) {
  const openSettings = useUi((s) => s.openSettings);
  const look = design.window;
  const set = <K extends keyof typeof look>(key: K, tag: string) => (value: (typeof look)[K]) => apply((now) => ({ ...now, window: { ...now.window, [key]: value } }), tag);
  const chosen = look.backdropGradient?.presetId ?? null;
  return (
    <div>
      <div className="py-3.5">
        <span className="mb-2.5 block text-[13px] font-medium text-fg">Hintergrund</span>
        <div role="radiogroup" aria-label="Hintergrund des Fensters" className="space-y-2.5">
          <span className="block text-[11px] font-medium tracking-[0.12em] text-fg-subtle uppercase">Ruhig</span>
          <div className="grid grid-cols-6 gap-2">
            <BackgroundTile
              label="Dein Desktop-Hintergrund"
              picked={look.wallpaperBackdrop && !look.backdropGradient && !look.backdropImage}
              background="linear-gradient(135deg, #3a4a63, #1d2433)"
              onPick={() => apply((now) => ({ ...now, window: { ...now.window, backdropGradient: null, backdropImage: null, wallpaperBackdrop: true, transparency: true } }), "window.background")}
            >
              <ImageIcon size={15} className="text-white/80" aria-hidden />
            </BackgroundTile>
            {CALM_BACKGROUNDS.map((calm) => (
              <BackgroundTile
                key={calm.name}
                label={calm.name}
                picked={sameGradient(look.backdropGradient, calm.gradient)}
                background={gradientCss(calm.gradient)}
                onPick={() => apply((now) => ({ ...now, window: { ...now.window, backdropGradient: calm.gradient, backdropImage: null, wallpaperBackdrop: false } }), "window.background")}
              />
            ))}
          </div>
          <span className="block pt-1 text-[11px] font-medium tracking-[0.12em] text-fg-subtle uppercase">Farbig</span>
          <div className="grid grid-cols-6 gap-2">
            {GRADIENT_PRESETS.map((preset) => (
              <BackgroundTile
                key={preset.id}
                label={preset.name}
                picked={chosen === preset.id}
                background={gradientCss(presetGradient(preset))}
                onPick={() => apply((now) => ({ ...now, window: { ...now.window, backdropGradient: presetGradient(preset), backdropImage: null, wallpaperBackdrop: false } }), "window.background")}
              />
            ))}
          </div>
        </div>
      </div>
      <SliderRow label="Glas" description="Wie dicht die Flächen sind." value={look.glassOpacity} min={20} max={90} defaultValue={50} format={percent} onChange={set("glassOpacity", "window.glass")} />
      <SliderRow label="Hintergrund abdunkeln" value={look.backdropDim} min={0} max={85} defaultValue={30} format={percent} onChange={set("backdropDim", "window.dim")} />
      <More>
        <SettingLine label="Schrift" stacked>
          <SegmentedControl label="Schrift" value={look.uiFont} options={(Object.keys(UI_FONTS) as UiFont[]).map((font) => ({ value: font, label: UI_FONTS[font].label }))} onChange={set("uiFont", "window.font")} />
        </SettingLine>
      </More>
      <button type="button" onClick={() => openSettings("appearance")} className="mb-3 flex w-full items-center justify-between rounded-[14px] border border-line bg-white/[0.02] px-3.5 py-3 text-left transition-colors hover:border-line-strong hover:bg-white/[0.05]">
        <span>
          <span className="block text-[13px] font-medium text-fg">Alles zur Darstellung</span>
          <span className="block text-[12px] text-fg-muted">Eigenes Bild, Farbverlauf, Weichzeichnen, Bewegung</span>
        </span>
        <ExternalLink size={14} className="text-fg-subtle" aria-hidden />
      </button>
    </div>
  );
}
