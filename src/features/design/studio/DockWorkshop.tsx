import { CloudSun, Contrast, Download, FlipVertical2, Layers, type LucideIcon, MousePointer2, MousePointerClick, Music2, Plus, RotateCcw, Search, Trash2, Type, Wifi } from "lucide-react";
import { motion } from "motion/react";
import { type CSSProperties, type FormEvent, type KeyboardEvent, type ReactNode, useId, useRef, useState } from "react";
import { type Choice, ChoiceCards, ColorPicker, SegmentedControl, SettingLine, SliderRow } from "@/components/settings-kit";
import { Switch } from "@/components/ui/Switch";
import type { NovaDesign } from "@/design/design";
import { DEFAULT_DOCK_LOOK, DOCK_LIMITS, type DockAlign, type DockDate, type DockForm, type DockGlide, type DockHide, type DockIndicator, type DockLook, type DockMaterial, type DockPosition, type DockShadow, type DockStartIcon } from "@/features/dock/types";
import { cn } from "@/lib/cn";
import { useSettings } from "@/stores/settings";
import { DockWidgetsPanel } from "./DockWidgetsPanel";
import type { DockControls } from "./Inspector";
import { useMyDocks } from "./myDocks";

const percent = (value: number) => `${value} %`;
const pixels = (value: number) => `${value} px`;

type Apply = (change: (now: NovaDesign) => NovaDesign, tag?: string) => void;
/** Sets one key of the dock's look; the tag merges a dragged slider into one step of the history. */
type Setter = <K extends keyof DockLook>(key: K, tag: string) => (value: DockLook[K]) => void;

// ---------------------------------------------------------------------------
// The areas
// ---------------------------------------------------------------------------

/** The dock's areas, each a tab of its own. */
export type DockPart = "form" | "color" | "icons" | "content" | "behavior";

const DOCK_PARTS: readonly { value: DockPart; label: string }[] = [
  { value: "form", label: "Form" },
  { value: "color", label: "Farbe" },
  { value: "icons", label: "Symbole" },
  { value: "content", label: "Inhalt" },
  { value: "behavior", label: "Verhalten" },
];

/** The area last open: it is there again after a look at another tab. */
let lastDockPart: DockPart = "form";

/**
 * The dock in the Design Studio: five areas (Form, Farbe, Symbole, Inhalt, Verhalten), each
 * a few groups that are always open, with pictures wherever a picture says it faster.
 */
export function DockWorkshop({ design, apply, controls }: { design: NovaDesign; apply: Apply; controls?: DockControls }) {
  const dock = design.dock;
  const set: Setter = (key, tag) => (value) => apply((now) => ({ ...now, dock: { ...now.dock, [key]: value } }), tag);
  const [part, setPartState] = useState<DockPart>(() => lastDockPart);
  const setPart = (next: DockPart) => {
    lastDockPart = next;
    setPartState(next);
  };
  const pill = useId();
  const widgets = controls?.widgets?.length ?? 0;
  const label = DOCK_PARTS.find((item) => item.value === part)!.label;
  // The arrow keys (and Home, End) go from area to area, as in any row of tabs.
  const onTabKey = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    const at = DOCK_PARTS.findIndex((item) => item.value === part);
    const to = event.key === "ArrowRight" ? at + 1 : event.key === "ArrowLeft" ? at - 1 : event.key === "Home" ? 0 : event.key === "End" ? DOCK_PARTS.length - 1 : null;
    if (to === null) return;
    event.preventDefault();
    const next = (to + DOCK_PARTS.length) % DOCK_PARTS.length;
    setPart(DOCK_PARTS[next]!.value);
    event.currentTarget.querySelectorAll<HTMLElement>("[role=tab]")[next]?.focus();
  };

  return (
    <div>
      <div role="tablist" aria-label="Bereiche des Docks" onKeyDown={onTabKey} className="sticky top-0 z-10 -mx-1 mb-1 grid grid-cols-5 gap-0.5 rounded-[14px] bg-[rgb(18_21_28/0.92)] p-1 backdrop-blur">
        {DOCK_PARTS.map((item) => {
          const active = part === item.value;
          const count = item.value === "content" && widgets > 0 ? widgets : 0;
          return (
            <button
              key={item.value}
              type="button"
              role="tab"
              aria-selected={active}
              aria-label={count ? `${item.label}, ${count} ${count === 1 ? "Widget" : "Widgets"}` : item.label}
              tabIndex={active ? 0 : -1}
              onClick={() => setPart(item.value)}
              className={cn("relative flex h-8 min-w-0 items-center justify-center gap-1 rounded-[10px] px-1 text-[12px] font-medium transition-colors", active ? "text-fg" : "text-fg-muted hover:text-fg")}
            >
              {active && <motion.span layoutId={pill} className="absolute inset-0 rounded-[10px] bg-white/[0.1] ring-1 ring-white/[0.06]" transition={{ type: "spring", stiffness: 520, damping: 40 }} />}
              <span className="relative truncate">{item.label}</span>
              {count > 0 && <span className="relative rounded-full bg-accent/20 px-1.5 text-[10px] leading-4 text-accent-text tabular-nums">{count}</span>}
            </button>
          );
        })}
      </div>
      <motion.div key={part} role="tabpanel" aria-label={label} initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}>
        {part === "form" && <FormPart dock={dock} set={set} />}
        {part === "color" && <ColorPart dock={dock} set={set} apply={apply} />}
        {part === "icons" && <IconsPart dock={dock} set={set} />}
        {part === "content" && <ContentPart dock={dock} set={set} controls={controls} />}
        {part === "behavior" && <BehaviorPart dock={dock} set={set} controls={controls} />}
      </motion.div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Building blocks
// ---------------------------------------------------------------------------

/** One group of settings under a quiet heading; groups are never folded away. `aside` sits beside the heading. */
function Group({ title, note, aside, children }: { title: string; note?: ReactNode; aside?: ReactNode; children?: ReactNode }) {
  return (
    <section aria-label={title} className="border-t border-line py-4 first:border-t-0 first:pt-3">
      <div className={cn("flex min-h-6 items-center justify-between gap-3", children || note ? "mb-3" : undefined)}>
        <h3 className="text-[11px] font-semibold tracking-[0.12em] text-fg-subtle uppercase">{title}</h3>
        {aside}
      </div>
      {note && <p className={cn("text-[12px] leading-relaxed text-fg-muted", children ? "-mt-1.5 mb-3" : "-mt-1.5")}>{note}</p>}
      {children}
    </section>
  );
}

interface PickOption<T> {
  value: T;
  label: string;
  picture: ReactNode;
}

/** Small picture tiles to choose one of: a picture says what each does, the name sits under it. Arrow keys move the choice. */
function Picks<T extends string | number>({ label, value, options, onChange, columns = 4, tall = false }: { label: string; value: T; options: readonly PickOption<T>[]; onChange: (value: T) => void; columns?: 3 | 4; tall?: boolean }) {
  const group = useRef<HTMLDivElement>(null);
  const index = options.findIndex((option) => option.value === value);
  const onKeyDown = (event: KeyboardEvent, at: number) => {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    const step = event.key === "ArrowRight" || event.key === "ArrowDown" ? 1 : event.key === "ArrowLeft" || event.key === "ArrowUp" ? -1 : 0;
    if (step === 0) return;
    event.preventDefault();
    const next = (at + step + options.length) % options.length;
    onChange(options[next]!.value);
    group.current?.querySelectorAll<HTMLElement>("[role=radio]")[next]?.focus();
  };
  return (
    <div ref={group} role="radiogroup" aria-label={label} className={cn("grid gap-2", columns === 3 ? "grid-cols-3" : "grid-cols-4")}>
      {options.map((option, at) => {
        const on = at === index;
        return (
          <button
            key={String(option.value)}
            type="button"
            role="radio"
            aria-checked={on}
            aria-label={option.label}
            tabIndex={on || (index === -1 && at === 0) ? 0 : -1}
            onClick={() => onChange(option.value)}
            onKeyDown={(event) => onKeyDown(event, at)}
            className={cn(
              "flex min-w-0 flex-col gap-1.5 rounded-[14px] border p-1.5 pb-2 transition-[border-color,background-color,transform] duration-200 ease-nova active:scale-[0.97]",
              on ? "border-accent bg-accent/[0.09]" : "border-line bg-white/[0.02] hover:border-line-strong hover:bg-white/[0.05]",
            )}
          >
            <span className={cn("block overflow-hidden rounded-[9px] bg-black/30", tall ? "h-14" : "h-11")} aria-hidden>
              {option.picture}
            </span>
            <span className={cn("block truncate text-center text-[12px] font-medium transition-colors", on ? "text-fg" : "text-fg-muted")}>{option.label}</span>
          </button>
        );
      })}
    </div>
  );
}

/** A switch as a tile: an icon, a short name, and a small switch that says on or off. */
function ToggleTile({ icon: Icon, label, hint, name, title, checked, disabled = false, onChange }: { icon: LucideIcon; label: string; hint?: string; name?: string; title?: string; checked: boolean; disabled?: boolean; onChange: (on: boolean) => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={name ?? label}
      title={title}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn(
        "flex min-w-0 items-center gap-2 rounded-[14px] border py-1.5 pr-2.5 pl-1.5 text-left transition-[border-color,background-color] duration-200 ease-nova disabled:pointer-events-none disabled:opacity-45",
        checked ? "border-accent/50 bg-accent/[0.08]" : "border-line bg-white/[0.02] hover:border-line-strong hover:bg-white/[0.05]",
      )}
    >
      <span className={cn("grid size-7 shrink-0 place-items-center rounded-[9px] transition-colors duration-200", checked ? "bg-accent text-on-accent" : "bg-white/[0.06] text-fg-muted")}>
        <Icon size={14} aria-hidden />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[12.5px] font-medium text-fg">{label}</span>
        {hint && <span className="block truncate text-[11px] leading-tight text-fg-subtle">{hint}</span>}
      </span>
      <span aria-hidden className={cn("relative h-4 w-7 shrink-0 rounded-full transition-colors duration-200", checked ? "bg-accent" : "bg-white/[0.12]")}>
        <span className={cn("absolute top-0.5 left-0 size-3 rounded-full transition-transform duration-200 ease-nova", checked ? "translate-x-[14px] bg-on-accent" : "translate-x-0.5 bg-fg-muted")} />
      </span>
    </button>
  );
}

// ---------------------------------------------------------------------------
// Pictures
// ---------------------------------------------------------------------------

const WALL = "linear-gradient(135deg, #2c4a6e, #4b2f7a 60%, #101726)";
const MINI_FILL: Record<DockMaterial, string> = {
  glass: "linear-gradient(180deg, rgb(40 46 56 / 0.72), rgb(12 14 18 / 0.85))",
  frost: "linear-gradient(180deg, rgb(255 255 255 / 0.36), rgb(255 255 255 / 0.18))",
  black: "#000",
};
const MINI_APPS = ["#8fb6ff", "#c9a2ff", "#7ef0d4", "#ffb86b"];

/** A small desktop: the wallpaper, the island at the top, and what is drawn on it. */
function MiniScreen({ island = true, children }: { island?: boolean; children?: ReactNode }) {
  return (
    <span className="relative block h-full w-full overflow-hidden" style={{ background: WALL }}>
      {island && <span className="absolute top-[3px] left-1/2 h-[5px] w-6 -translate-x-1/2 rounded-full bg-black/85" />}
      {children}
    </span>
  );
}

/** The dock in miniature: its form, material, corners, edge and alignment, as the user has them. */
function MiniDock({ look, large = false }: { look: DockLook; large?: boolean }) {
  const vertical = look.position !== "bottom";
  const edge = look.form === "edge";
  const thick = large ? 16 : 12;
  const app = large ? 7 : 5;
  const real = look.iconSize + look.padding * 2;
  const r = Math.min((look.radius * thick) / real, edge ? thick : thick / 2);
  const offset = edge ? 0 : (large ? 4 : 3) + Math.round(look.gap / 8);
  const centered = look.align === "center";
  const radius = !edge ? `${r}px` : look.position === "bottom" ? `${r}px ${r}px 0 0` : look.position === "left" ? `0 ${r}px ${r}px 0` : `${r}px 0 0 ${r}px`;
  const style: CSSProperties = {
    position: "absolute",
    display: "flex",
    flexDirection: vertical ? "column" : "row",
    alignItems: "center",
    justifyContent: "center",
    gap: large ? 4 : 3,
    // The tint over the material, as the dock lays it (dock.css: .nova-dock-tint).
    background: look.tint ? `linear-gradient(color-mix(in srgb, ${look.tint === "accent" ? "var(--color-accent)" : look.tint} ${look.tintStrength}%, transparent), color-mix(in srgb, ${look.tint === "accent" ? "var(--color-accent)" : look.tint} ${look.tintStrength}%, transparent)), ${MINI_FILL[look.material]}` : MINI_FILL[look.material],
    border: `1px solid ${look.rim ? "color-mix(in srgb, var(--color-accent) 70%, transparent)" : "rgb(255 255 255 / 0.22)"}`,
    borderRadius: radius,
    backdropFilter: look.material === "black" ? undefined : "blur(6px)",
    ...(vertical
      ? { width: thick, padding: `${large ? 6 : 5}px 0`, [look.position]: offset, ...(centered ? { top: "50%", transform: "translateY(-50%)" } : { top: 12 }) }
      : { height: thick, padding: `0 ${large ? 7 : 5}px`, bottom: offset, ...(centered ? { left: "50%", transform: "translateX(-50%)" } : { left: 8 }) }),
  };
  if (edge) style[look.position === "bottom" ? "borderBottom" : look.position === "left" ? "borderLeft" : "borderRight"] = "none";
  return (
    <span style={style}>
      {(large ? [...MINI_APPS, "#ff7eb3"] : MINI_APPS).map((color) => (
        <span key={color} className="block shrink-0 rounded-[1.5px]" style={{ background: color, width: app, height: app }} />
      ))}
    </span>
  );
}

/** A corner shape: the bar with this radius, at the scale of the user's dock. */
function CornerPicture({ radius, look, on }: { radius: number; look: DockLook; on: boolean }) {
  const thick = 24;
  const edge = look.form === "edge";
  const r = Math.min((radius * thick) / (look.iconSize + look.padding * 2), edge ? thick : thick / 2);
  return (
    <span className={cn("flex h-full w-full justify-center", edge ? "items-end" : "items-center")}>
      <span className={cn("block w-[78%] transition-colors duration-200", on ? "bg-accent" : "bg-white/70")} style={{ height: thick, borderRadius: edge ? `${r}px ${r}px 0 0` : r }} />
    </span>
  );
}

/** An open app and a closed one beside it, the open one marked this way. */
function IndicatorPicture({ indicator }: { indicator: DockIndicator }) {
  return (
    <span className="flex h-full w-full items-center justify-center gap-2.5">
      <span className="relative block size-[18px]">
        {indicator === "glow" && <span className="absolute -inset-x-1 -bottom-1.5 h-3 rounded-full bg-accent opacity-80 blur-[5px]" />}
        <span className="relative block size-[18px] rounded-[5px] bg-[linear-gradient(140deg,#8fb6ff,#6a5cff)]" />
        {indicator === "dot" && <span className="absolute -bottom-[7px] left-1/2 size-[4px] -translate-x-1/2 rounded-full bg-white/90" />}
        {indicator === "line" && <span className="absolute -bottom-[7px] left-1/2 h-[2.5px] w-[11px] -translate-x-1/2 rounded-full bg-white/90" />}
      </span>
      <span className="block size-[18px] rounded-[5px] bg-[linear-gradient(140deg,#ffb86b,#ff6a8a)] opacity-80" />
    </span>
  );
}

// ---------------------------------------------------------------------------
// Form: on the edge or floating, corners, where it sits
// ---------------------------------------------------------------------------

const FORMS: readonly Omit<Choice<DockForm>, "preview">[] = [
  { value: "floating", label: "Schwebend", description: "Über dem Rand" },
  { value: "edge", label: "Am Rand", description: "Wie die Island" },
];

/** Corner presets: square, soft, round (the standard), a pill (as round as it goes). */
const CORNERS: readonly { value: number; label: string }[] = [
  { value: DOCK_LIMITS.radius.min, label: "Eckig" },
  { value: 12, label: "Weich" },
  { value: DEFAULT_DOCK_LOOK.radius, label: "Rund" },
  { value: DOCK_LIMITS.radius.max, label: "Pille" },
];

const POSITIONS: readonly { value: DockPosition; label: string }[] = [
  { value: "bottom", label: "Unten" },
  { value: "left", label: "Links" },
  { value: "right", label: "Rechts" },
];

function FormPart({ dock, set }: { dock: DockLook; set: Setter }) {
  const vertical = dock.position !== "bottom";
  const aligns: readonly { value: DockAlign; label: string }[] = [
    { value: "center", label: "Mitte" },
    { value: "start", label: vertical ? "Oben" : "Links" },
  ];
  return (
    <>
      <Group title="Form">
        <ChoiceCards
          label="Form des Docks"
          columns={2}
          value={dock.form}
          options={FORMS.map((form) => ({
            ...form,
            preview: (
              <MiniScreen>
                <MiniDock look={{ ...dock, form: form.value }} large />
              </MiniScreen>
            ),
          }))}
          onChange={set("form", "dock.form")}
        />
        {dock.form === "floating" && (
          <div className="pt-4">
            <SliderRow label="Abstand zum Rand" value={dock.gap} {...DOCK_LIMITS.gap} defaultValue={DEFAULT_DOCK_LOOK.gap} format={pixels} onChange={set("gap", "dock.gap")} />
          </div>
        )}
      </Group>
      <Group title="Ecken">
        <Picks label="Ecken des Docks" tall value={dock.radius} options={CORNERS.map((corner) => ({ ...corner, picture: <CornerPicture radius={corner.value} look={dock} on={dock.radius === corner.value} /> }))} onChange={set("radius", "dock.radius")} />
        <div className="pt-4">
          <SliderRow label="Rundung" value={dock.radius} {...DOCK_LIMITS.radius} defaultValue={DEFAULT_DOCK_LOOK.radius} format={pixels} onChange={set("radius", "dock.radius")} />
        </div>
      </Group>
      <Group title="Position">
        <Picks
          label="Kante des Docks"
          columns={3}
          tall
          value={dock.position}
          options={POSITIONS.map((position) => ({
            ...position,
            picture: (
              <MiniScreen>
                <MiniDock look={{ ...dock, position: position.value }} />
              </MiniScreen>
            ),
          }))}
          onChange={set("position", "dock.position")}
        />
        <div className="pt-4">
          <SettingLine label="Ausrichtung">
            <SegmentedControl label="Ausrichtung des Docks" value={dock.align} options={aligns} onChange={set("align", "dock.align")} />
          </SettingLine>
        </div>
      </Group>
    </>
  );
}

// ---------------------------------------------------------------------------
// Farbe: material, tint, light
// ---------------------------------------------------------------------------

const MATERIALS: readonly { value: DockMaterial; label: string }[] = [
  { value: "glass", label: "Glas" },
  { value: "frost", label: "Matt" },
  { value: "black", label: "Schwarz" },
];

const TINTS: readonly { color: string; name: string }[] = [
  { color: "#3a7bff", name: "Ozean" },
  { color: "#9b5cff", name: "Violett" },
  { color: "#ff5c8a", name: "Rosé" },
  { color: "#ff9a3c", name: "Bernstein" },
  { color: "#2ecc9a", name: "Mint" },
  { color: "#e8e8ee", name: "Perle" },
];

const TINT_KIND: readonly { value: "none" | "accent" | "color"; label: string }[] = [
  { value: "none", label: "Keine" },
  { value: "accent", label: "Akzent" },
  { value: "color", label: "Farbe" },
];

const SHADOWS: readonly { value: DockShadow; label: string }[] = [
  { value: "none", label: "Kein" },
  { value: "soft", label: "Weich" },
  { value: "strong", label: "Stark" },
];

function ColorPart({ dock, set, apply }: { dock: DockLook; set: Setter; apply: Apply }) {
  const tintKind = dock.tint === "" ? "none" : dock.tint === "accent" ? "accent" : "color";
  // The last own colour, so "Farbe" after "Akzent" brings it back instead of the first swatch.
  const lastTint = useRef<string | null>(null);
  if (tintKind === "color") lastTint.current = dock.tint;
  return (
    <>
      <Group title="Material">
        <ChoiceCards
          label="Material des Docks"
          columns={3}
          value={dock.material}
          options={MATERIALS.map((material) => ({
            ...material,
            preview: (
              <MiniScreen>
                <MiniDock look={{ ...dock, material: material.value }} large />
              </MiniScreen>
            ),
          }))}
          onChange={set("material", "dock.material")}
        />
      </Group>
      <Group
        title="Tönung"
        aside={
          <SegmentedControl
            label="Tönung"
            value={tintKind}
            options={TINT_KIND}
            onChange={(kind) => {
              if (kind === tintKind) return;
              set("tint", "dock.tint")(kind === "none" ? "" : kind === "accent" ? "accent" : (lastTint.current ?? TINTS[0]!.color));
            }}
          />
        }
      >
        {tintKind !== "none" && (
          <>
            {tintKind === "color" && (
              <div className="pb-4">
                <ColorPicker label="Farbe der Tönung" value={dock.tint} swatches={TINTS.map((t) => t.color)} swatchName={(swatch) => TINTS.find((t) => t.color === swatch)?.name ?? swatch} onChange={(color) => color && set("tint", "dock.tint")(color)} />
              </div>
            )}
            <SliderRow label="Stärke" value={dock.tintStrength} {...DOCK_LIMITS.tintStrength} defaultValue={DEFAULT_DOCK_LOOK.tintStrength} format={percent} onChange={set("tintStrength", "dock.tintStrength")} />
          </>
        )}
      </Group>
      <Group title="Licht & Schatten">
        <SliderRow label="Deckkraft" value={dock.opacity} {...DOCK_LIMITS.opacity} step={5} defaultValue={DEFAULT_DOCK_LOOK.opacity} format={percent} onChange={set("opacity", "dock.opacity")} />
        <SettingLine label="Leuchtrand" description="In deiner Akzentfarbe">
          <Switch label="Leuchtrand" checked={dock.rim} onChange={set("rim", "dock.rim")} />
        </SettingLine>
        <SettingLine label="Schatten">
          <SegmentedControl label="Schatten" value={dock.shadow} options={SHADOWS} onChange={set("shadow", "dock.shadow")} />
        </SettingLine>
      </Group>
      <Group title="Deine Docks">
        <MyDocks look={dock} onApply={(look) => apply((now) => ({ ...now, dock: { ...DEFAULT_DOCK_LOOK, ...look } }), "dock.mine")} />
      </Group>
    </>
  );
}

// ---------------------------------------------------------------------------
// Symbole: size, growing under the pointer, open apps, details
// ---------------------------------------------------------------------------

const INDICATORS: readonly { value: DockIndicator; label: string }[] = [
  { value: "dot", label: "Punkt" },
  { value: "line", label: "Linie" },
  { value: "glow", label: "Leuchten" },
  { value: "none", label: "Aus" },
];

const reachText = (value: number) => `${(value / 10).toFixed(1).replace(".", ",")} Symbole`;

function IconsPart({ dock, set }: { dock: DockLook; set: Setter }) {
  const vertical = dock.position !== "bottom";
  return (
    <>
      <Group title="Größe & Abstand">
        <SliderRow label="Symbolgröße" value={dock.iconSize} {...DOCK_LIMITS.iconSize} defaultValue={DEFAULT_DOCK_LOOK.iconSize} format={pixels} onChange={set("iconSize", "dock.iconSize")} />
        <SliderRow label="Zwischenraum" value={dock.spacing} {...DOCK_LIMITS.spacing} defaultValue={DEFAULT_DOCK_LOOK.spacing} format={pixels} onChange={set("spacing", "dock.spacing")} />
        <SliderRow label="Innenabstand" value={dock.padding} {...DOCK_LIMITS.padding} defaultValue={DEFAULT_DOCK_LOOK.padding} format={pixels} onChange={set("padding", "dock.padding")} />
      </Group>
      <Group title="Beim Drüberfahren">
        <SliderRow label="Vergrößern" value={dock.magnify} {...DOCK_LIMITS.magnify} step={2} defaultValue={DEFAULT_DOCK_LOOK.magnify} format={(value) => (value === 0 ? "Aus" : percent(value))} onChange={set("magnify", "dock.magnify")} />
        <SliderRow label="Ausbreitung" description="Wie viele Nachbarn mitwachsen." value={dock.reach} {...DOCK_LIMITS.reach} defaultValue={DEFAULT_DOCK_LOOK.reach} format={reachText} disabled={dock.magnify === 0} onChange={set("reach", "dock.reach")} />
      </Group>
      <Group title="Offene Apps">
        <Picks label="Markierung offener Apps" value={dock.indicator} options={INDICATORS.map((indicator) => ({ ...indicator, picture: <IndicatorPicture indicator={indicator.value} /> }))} onChange={set("indicator", "dock.indicator")} />
      </Group>
      <Group title="Details">
        <div className="grid grid-cols-2 gap-2">
          <ToggleTile icon={Type} label="Namen" name="Namen unter den Symbolen" checked={dock.labels} onChange={set("labels", "dock.labels")} />
          <ToggleTile icon={Layers} label="Schatten" name="Schatten unter den Symbolen" checked={dock.iconShadow} onChange={set("iconShadow", "dock.iconShadow")} />
          <ToggleTile icon={FlipVertical2} label="Spiegelung" hint={vertical ? "Nur unten" : undefined} checked={dock.reflection} disabled={vertical} onChange={set("reflection", "dock.reflection")} />
          <ToggleTile icon={Contrast} label="Einfarbig" title="Grau, bis du drüberfährst; die App vorne bleibt farbig." checked={dock.monochrome} onChange={set("monochrome", "dock.monochrome")} />
        </div>
      </Group>
    </>
  );
}

// ---------------------------------------------------------------------------
// Inhalt: widgets, what else is in the bar, the clock
// ---------------------------------------------------------------------------

const START_ICONS: readonly { value: DockStartIcon; label: string }[] = [
  { value: "nova", label: "NOVA" },
  { value: "windows", label: "Windows" },
];
const HOURS: readonly { value: "24" | "12"; label: string }[] = [
  { value: "24", label: "24 h" },
  { value: "12", label: "12 h" },
];
const DATES: readonly { value: DockDate; label: string }[] = [
  { value: "full", label: "Voll" },
  { value: "short", label: "Kurz" },
  { value: "none", label: "Aus" },
];

function ContentPart({ dock, set, controls }: { dock: DockLook; set: Setter; controls?: DockControls }) {
  const place = useSettings((s) => s.weatherPlace);
  return (
    <>
      {controls?.onWidgets && (
        <Group title="Widgets">
          <DockWidgetsPanel look={dock} widgets={controls.widgets ?? []} onWidgets={controls.onWidgets} onEditOnDock={controls.onEditOnDock ?? (() => {})} desktop={controls.desktop} />
        </Group>
      )}
      <Group title="In der Leiste">
        <div className="grid grid-cols-2 gap-2">
          <ToggleTile icon={Search} label="Suchfeld" checked={dock.search} onChange={set("search", "dock.search")} />
          <ToggleTile icon={Wifi} label="WLAN & Ton" name="WLAN, Lautstärke, Akku" checked={dock.status} onChange={set("status", "dock.status")} />
          <ToggleTile icon={Music2} label="Musik" checked={dock.music} onChange={set("music", "dock.music")} />
          <ToggleTile icon={CloudSun} label="Wetter" hint={place?.name} checked={dock.weather} onChange={set("weather", "dock.weather")} />
          <ToggleTile icon={Download} label="Downloads" checked={dock.downloads} onChange={set("downloads", "dock.downloads")} />
          <ToggleTile icon={Trash2} label="Papierkorb" checked={dock.trash} onChange={set("trash", "dock.trash")} />
        </div>
        {dock.weather && !place && <p className="pt-2.5 text-[12px] leading-relaxed text-fg-muted">Fürs Wetter: Wähl in NOVA unter Live-Infos deinen Ort.</p>}
        <div className="pt-4">
          <SettingLine label="Start-Symbol">
            <SegmentedControl label="Start-Symbol" value={dock.startIcon} options={START_ICONS} onChange={set("startIcon", "dock.startIcon")} />
          </SettingLine>
        </div>
      </Group>
      <Group title="Uhr" aside={<Switch label="Uhr" checked={dock.clock} onChange={set("clock", "dock.clock")} />}>
        {dock.clock && (
          <>
            <SettingLine label="Sekunden">
              <Switch label="Sekunden" checked={dock.seconds} onChange={set("seconds", "dock.seconds")} />
            </SettingLine>
            <SettingLine label="Stunden">
              <SegmentedControl label="Stunden" value={dock.hour12 ? "12" : "24"} options={HOURS} onChange={(value) => set("hour12", "dock.hour12")(value === "12")} />
            </SettingLine>
            <SettingLine label="Datum">
              <SegmentedControl label="Datum" value={dock.date} options={DATES} onChange={set("date", "dock.date")} />
            </SettingLine>
          </>
        )}
      </Group>
    </>
  );
}

// ---------------------------------------------------------------------------
// Verhalten: when it makes way, how it moves, the apps
// ---------------------------------------------------------------------------

const GLIDES: readonly { value: DockGlide; label: string }[] = [
  { value: "off", label: "Aus" },
  { value: "fast", label: "Schnell" },
  { value: "normal", label: "Normal" },
  { value: "slow", label: "Ruhig" },
];

function BehaviorPart({ dock, set, controls }: { dock: DockLook; set: Setter; controls?: DockControls }) {
  return (
    <>
      {controls && <DockBehavior {...controls} />}
      <Group title="Bewegung">
        <SettingLine label="Hüpfen beim Klick">
          <Switch label="Hüpfen beim Klick" checked={dock.hop} onChange={set("hop", "dock.hop")} />
        </SettingLine>
        <SettingLine label="Fenster gleiten" description="Aus dem Symbol heraus und wieder hinein." stacked>
          <SegmentedControl label="Fenster gleiten" value={dock.glide} options={GLIDES} onChange={set("glide", "dock.glide")} />
        </SettingLine>
      </Group>
      {controls && <DockAppsTip {...controls} />}
    </>
  );
}

const HIDE_CHOICES: readonly { value: DockHide; label: string; text: string }[] = [
  { value: "never", label: "Nur bei Vollbild", text: "Das Dock bleibt immer da – Fenster enden darüber wie bei der Taskleiste. Nur Spiele und Videos im Vollbild blenden es aus." },
  { value: "smart", label: "Bei Fenstern", text: "Gleitet weg, wenn ein Fenster darunter liegt. Die Maus am Rand holt es zurück." },
  { value: "always", label: "Immer", text: "Kommt nur, wenn du mit der Maus an den Bildschirmrand fährst." },
];

/** What each way of making way looks like: a window, the dock, the pointer at the edge. */
function HidePicture({ hide }: { hide: DockHide }) {
  const away = hide !== "never";
  return (
    <MiniScreen island={false}>
      {hide !== "always" && (
        <span className={cn("absolute inset-x-[8px] top-[6px] overflow-hidden border border-white/40 bg-[rgb(232_236_245/0.22)]", away ? "bottom-0 rounded-t-[3px] border-b-0" : "bottom-[16px] rounded-[3px]")}>
          <span className="block h-[4px] bg-white/45" />
        </span>
      )}
      <span className={cn("absolute left-1/2 flex h-[10px] w-[58%] -translate-x-1/2 items-center justify-center gap-[3px] rounded-[3px] border border-white/35 bg-black/75", away ? "-bottom-[6px] border-dashed opacity-60" : "bottom-[3px]")}>
        {MINI_APPS.slice(0, 3).map((color) => (
          <span key={color} className="block size-[4px] rounded-[1px]" style={{ background: color }} />
        ))}
      </span>
      {hide === "always" && <span className="absolute inset-x-[18%] bottom-0 h-[2px] rounded-full bg-accent shadow-[0_0_6px_var(--color-accent)]" />}
      {hide === "always" && <MousePointer2 size={13} strokeWidth={2.2} className="absolute bottom-[3px] left-[64%] fill-white text-black/70" aria-hidden />}
    </MiniScreen>
  );
}

/** When the running dock makes way for windows (in the taskbar's place). */
export function DockBehavior({ enabled, desktop, hide, onHide }: DockControls) {
  const group = useRef<HTMLDivElement>(null);
  const ids = useId();
  if (!desktop) return null;
  const index = HIDE_CHOICES.findIndex((choice) => choice.value === hide);
  const onKeyDown = (event: KeyboardEvent, at: number) => {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    const step = event.key === "ArrowDown" || event.key === "ArrowRight" ? 1 : event.key === "ArrowUp" || event.key === "ArrowLeft" ? -1 : 0;
    if (step === 0) return;
    event.preventDefault();
    const next = (at + step + HIDE_CHOICES.length) % HIDE_CHOICES.length;
    onHide(HIDE_CHOICES[next]!.value);
    group.current?.querySelectorAll<HTMLElement>("[role=radio]")[next]?.focus();
  };
  return (
    <Group title="Ausblenden" note={enabled ? undefined : "Gilt, sobald das Dock die Taskleiste ersetzt."}>
      <div ref={group} role="radiogroup" aria-label="Dock ausblenden" className="flex flex-col gap-2">
        {HIDE_CHOICES.map((choice, at) => {
          const on = at === index;
          return (
            <button
              key={choice.value}
              type="button"
              role="radio"
              aria-checked={on}
              aria-label={choice.label}
              aria-describedby={`${ids}-${choice.value}`}
              tabIndex={on || (index === -1 && at === 0) ? 0 : -1}
              onClick={() => onHide(choice.value)}
              onKeyDown={(event) => onKeyDown(event, at)}
              className={cn(
                "flex items-center gap-3 rounded-[14px] border p-2 pr-3 text-left transition-[border-color,background-color] duration-200 ease-nova",
                on ? "border-accent bg-accent/[0.09]" : "border-line bg-white/[0.02] hover:border-line-strong hover:bg-white/[0.05]",
              )}
            >
              <span className="block h-12 w-[72px] shrink-0 overflow-hidden rounded-[9px]" aria-hidden>
                <HidePicture hide={choice.value} />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block text-[13px] font-medium text-fg">{choice.label}</span>
                <span id={`${ids}-${choice.value}`} className="block text-[11.5px] leading-snug text-fg-muted">
                  {choice.text}
                </span>
              </span>
              <span aria-hidden className={cn("grid size-4 shrink-0 place-items-center rounded-full border transition-colors", on ? "border-accent bg-accent" : "border-line-strong")}>
                {on && <span className="size-1.5 rounded-full bg-on-accent" />}
              </span>
            </button>
          );
        })}
      </div>
    </Group>
  );
}

/** How the dock's apps are handled, and the way back to the taskbar's. */
export function DockAppsTip({ desktop, arranged, onResetApps }: DockControls) {
  if (!desktop) return null;
  return (
    <Group title="Apps">
      <div className="flex items-start gap-2.5 rounded-[12px] bg-white/[0.03] p-3 text-[12px] leading-relaxed text-fg-muted">
        <MousePointerClick size={14} className="mt-0.5 shrink-0 text-accent-text" aria-hidden />
        <span className="min-w-0 flex-1">
          Im Dock: Apps ziehen zum Sortieren, vom Rand weg ziehen zum Lösen, Rechtsklick für mehr. Offene Apps stehen hinter dem Strich.
          {arranged && (
            <button type="button" onClick={onResetApps} className="mt-1.5 flex items-center gap-1 font-medium text-accent-text hover:underline">
              <RotateCcw size={12} aria-hidden />
              Apps wie in der Taskleiste
            </button>
          )}
        </span>
      </div>
    </Group>
  );
}

// ---------------------------------------------------------------------------
// Deine Docks
// ---------------------------------------------------------------------------

/** Own docks: the current one kept under a name, the kept ones a click away. */
function MyDocks({ look, onApply }: { look: DockLook; onApply: (look: DockLook) => void }) {
  const docks = useMyDocks((s) => s.docks);
  const save = useMyDocks((s) => s.save);
  const remove = useMyDocks((s) => s.remove);
  const [name, setName] = useState("");
  const keep = (event: FormEvent) => {
    event.preventDefault();
    save(name || "Mein Dock", look);
    setName("");
  };
  return (
    <div className="space-y-3">
      <form onSubmit={keep} className="flex gap-2">
        <input
          value={name}
          maxLength={40}
          onChange={(event) => setName(event.target.value)}
          placeholder="Name für dieses Dock"
          aria-label="Name für dieses Dock"
          className="h-8 min-w-0 flex-1 rounded-[10px] border border-line bg-white/[0.04] px-2.5 text-[12.5px] text-fg outline-none focus:border-accent"
        />
        <button type="submit" className="flex h-8 shrink-0 items-center gap-1 rounded-[10px] bg-accent px-3 text-[12px] font-semibold text-on-accent transition-transform active:scale-[0.97]">
          <Plus size={13} aria-hidden />
          Behalten
        </button>
      </form>
      {docks.length > 0 ? (
        <ul className="flex flex-wrap gap-1.5" aria-label="Gespeicherte Docks">
          {docks.map((mine) => (
            <li key={mine.id} className="group flex items-center rounded-full border border-line bg-white/[0.03] pl-3 transition-colors hover:border-line-strong">
              <button type="button" onClick={() => onApply({ ...DEFAULT_DOCK_LOOK, ...mine.look })} className="py-1.5 text-[12.5px] font-medium text-fg">
                {mine.name}
              </button>
              <button type="button" aria-label={`${mine.name} löschen`} onClick={() => remove(mine.id)} className="ml-1 grid size-7 place-items-center rounded-full text-fg-subtle transition-colors hover:text-danger">
                <Trash2 size={12} aria-hidden />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-[12px] text-fg-muted">Noch keine eigenen Docks.</p>
      )}
    </div>
  );
}
