import { AppWindow, ChevronDown, ExternalLink, Plus, ShieldCheck, TriangleAlert, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type ReactNode, useId, useState } from "react";
import { type Choice, ChoiceCards, ColorPicker, ResetButton, SegmentedControl, SettingLine } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { Switch } from "@/components/ui/Switch";
import { accentOf, type NovaDesign } from "@/design/design";
import { useWallpaperBackdrop } from "@/design/wallpaper";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import { BarPicture, CornerPicture, FramesMini } from "./FramesMini";
import { type FramesLook, type FramesProgram, type FramesState, isChosen, isPlain, openFramesPage, useWindowFrames, wearOf, type WindhawkState } from "./frames";

const BORDERS: readonly { value: FramesLook["border"]; label: string }[] = [
  { value: "windows", label: "Wie Windows" },
  { value: "accent", label: "Akzent" },
  { value: "own", label: "Eigene" },
];
const OTHERS: readonly { value: FramesLook["others"]; label: string }[] = [
  { value: "windows", label: "Wie Windows" },
  { value: "quiet", label: "Dezent" },
  { value: "none", label: "Ohne" },
];
const CORNERS: readonly Choice<FramesLook["corners"]>[] = [
  // Alike on most windows: only a few programs stay square by themselves.
  { value: "windows", label: "Wie Windows", description: "Fast immer rund", preview: <CornerPicture round="16px" /> },
  { value: "round", label: "Rund", description: "Auch die eckigen", preview: <CornerPicture round="16px" /> },
  { value: "slight", label: "Leicht", description: "Halb so rund", preview: <CornerPicture round="8px" /> },
  { value: "square", label: "Eckig", description: "Wie Windows 10", preview: <CornerPicture round="0px" /> },
];

const FRAME_COLOURS: Record<string, string> = { "#8fb6ff": "Gletscherblau", "#c9a2ff": "Flieder", "#7ef0d4": "Polarlicht", "#ffb86b": "Glut", "#ff7eb3": "Neonrosa", "#9cf06a": "Limette", "#f5f5f7": "Weiß" };
const BAR_COLOURS: Record<string, string> = { "#1d2433": "Nachtblau", "#2b2140": "Pflaume", "#17332f": "Tanne", "#3a2420": "Kastanie", "#3b3f4a": "Schiefer", "#f2d7a0": "Sand", "#e9ebf2": "Nebel" };

/** The frame, corners and title bar of every program's windows. */
export function AllWindowsPanel({ design }: { design: NovaDesign }) {
  const frames = useWindowFrames();
  const wallpaper = useWallpaperBackdrop(isDesktop());
  if (frames.error && !frames.state) return <StatusMessage error={frames.error} subject="deine Fenster" onRetry={frames.refresh} />;
  if (!frames.state || !frames.look) {
    return (
      <div aria-busy="true" aria-label="Fenster werden geladen" className="space-y-4 py-2">
        <Skeleton className="h-[172px] rounded-[14px]" />
        <Skeleton className="h-14" />
        <Skeleton className="h-10" />
      </div>
    );
  }
  return <Panel frames={frames} state={frames.state} look={frames.look} accent={accentOf(design)} wallpaper={wallpaper} />;
}

interface PanelProps {
  frames: ReturnType<typeof useWindowFrames>;
  state: FramesState;
  look: FramesLook;
  accent: string;
  wallpaper: string | null;
}

function Panel({ frames, state, look, accent, wallpaper }: PanelProps) {
  const { set } = frames;
  const bar = (titleBar: FramesLook["titleBar"]) => {
    const title = wearOf({ ...look, titleBar }, accent, true).title;
    return <BarPicture back={title?.back ?? "#e4e6ec"} text={title?.text ?? "#1b1c20"} />;
  };
  const bars: readonly Choice<FramesLook["titleBar"]>[] = [
    { value: "windows", label: "Wie Windows", preview: bar("windows") },
    { value: "dark", label: "Dunkel", preview: bar("dark") },
    { value: "accent", label: "Akzent", preview: bar("accent") },
    { value: "own", label: "Eigene", preview: bar("own") },
  ];
  return (
    <>
      <div>
        {/* Stays in view beside the settings, so each choice further down still shows in it. */}
        <div className="sticky -top-4 z-10 pt-2 pb-2">
          <FramesMini look={look} accent={accent} wallpaper={wallpaper} />
        </div>

        <Master wearing={state.wearing} look={look} onChange={(on) => set({ on })} />
        {look.on && state.windhawk.rivals.length > 0 && (
          <p role="alert" className="mt-2 flex items-start gap-2.5 rounded-[14px] border border-warning/30 bg-warning/[0.07] px-3 py-2.5 text-[12px] leading-relaxed text-fg-muted">
            <TriangleAlert size={14} className="mt-0.5 shrink-0 text-warning" aria-hidden />
            <span>
              In Windhawk ist <b className="font-medium text-fg">{state.windhawk.rivals.join(", ")}</b> an und ändert dasselbe. Sieht ein Fenster anders aus als hier, schalte eins von beiden aus.
            </span>
          </p>
        )}

        <div className="mt-4 divide-y divide-line">
          <SettingLine label="Rahmen vorn" description="Um das Fenster, in dem du gerade bist. Windows malt ihn fein und in einer Farbe." stacked>
            <SegmentedControl label="Rahmen vorn" value={look.border} options={BORDERS} onChange={(border) => set({ border })} />
            <Reveal open={look.border === "own"}>
              <ColorPicker label="Farbe des Rahmens" value={look.borderColor} swatches={Object.keys(FRAME_COLOURS)} swatchName={(color) => FRAME_COLOURS[color] ?? color} onChange={(color) => color && set({ borderColor: color }, true)} />
            </Reveal>
          </SettingLine>
          <SettingLine label="Rahmen dahinter" description="Um alle anderen Fenster." stacked>
            <SegmentedControl label="Rahmen dahinter" value={look.others} options={OTHERS} onChange={(others) => set({ others })} />
          </SettingLine>
          <SettingLine label="Ecken" stacked>
            <ChoiceCards label="Ecken" value={look.corners} options={CORNERS} columns={2} onChange={(corners) => set({ corners })} />
          </SettingLine>
          <SettingLine label="Titelleiste" description="Bei Programmen mit der normalen von Windows. Browser, Office und der Explorer malen ihre eigene, die bleibt." stacked>
            <ChoiceCards label="Titelleiste" value={look.titleBar} options={bars} columns={2} onChange={(titleBar) => set({ titleBar })} />
            <Reveal open={look.titleBar === "own"}>
              <ColorPicker label="Farbe der Titelleiste" value={look.titleColor} swatches={Object.keys(BAR_COLOURS)} swatchName={(color) => BAR_COLOURS[color] ?? color} onChange={(color) => color && set({ titleColor: color }, true)} />
            </Reveal>
          </SettingLine>
          <Exceptions programs={state.programs} except={look.except} onChange={(except) => set({ except })} onLook={frames.refresh} />
        </div>

        <p className="mt-4 flex items-start gap-2.5 text-[12px] leading-relaxed text-fg-muted">
          <ShieldCheck size={15} className="mt-0.5 shrink-0 text-accent-text" aria-hidden />
          <span>Spiele, Vollbild, Programme mit Administratorrechten und Windows selbst lässt NOVA immer in Ruhe. Beendest du NOVA, sehen alle Fenster aus wie vorher.</span>
        </p>

        {(look.on || isChosen(look)) && (
          <div className="mt-3 flex items-center justify-between gap-3 rounded-[14px] border border-line bg-white/[0.02] py-2 pr-2 pl-3.5">
            <p className="text-[12px] text-fg-muted">Alles wie vor NOVA.</p>
            <ResetButton label="Zurück auf Original" confirmLabel="Wirklich zurück" disabled={frames.restoring} onReset={() => void frames.restore()} />
          </div>
        )}
      </div>
      <MacDots windhawk={state.windhawk} build={state.build} />
    </>
  );
}

/** What the switch says about the real windows right now. */
function saysNow(look: FramesLook, wearing: number): string {
  if (!isDesktop()) return "Das geht nur in der NOVA-App auf deinem PC.";
  if (!look.on) return "Noch aus: Du siehst nur die Vorschau.";
  if (isPlain(look)) return "Gerade steht alles auf „Wie Windows“.";
  // While NOVA is in front, no other window has the frame of the one in front.
  if (wearing === 0) return look.border === "windows" ? "Gilt für jedes Fenster, das du öffnest." : "Geh in ein anderes Programm, dann siehst du ihn.";
  return `${wearing === 1 ? "Ein Fenster trägt" : `${wearing} Fenster tragen`} ihn. Aus stellt sofort alles zurück.`;
}

/** The switch for the real windows; until then only the picture changes. */
function Master({ wearing, look, onChange }: { wearing: number; look: FramesLook; onChange: (on: boolean) => void }) {
  return (
    <div className={cn("flex items-center gap-3 rounded-[16px] border p-2.5 pr-3 transition-colors", look.on ? "border-accent/40 bg-accent/[0.06]" : "border-line bg-white/[0.02]")}>
      <span className={cn("grid size-9 shrink-0 place-items-center rounded-[11px] transition-colors", look.on ? "bg-accent text-on-accent" : "bg-white/[0.06] text-accent-text")}>
        <AppWindow size={16} aria-hidden />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-[13px] font-medium text-fg">Look für alle Programme</span>
        <span className="block text-[11.5px] leading-snug text-fg-muted" aria-live="polite">
          {saysNow(look, wearing)}
        </span>
      </span>
      <Switch label="Look für alle Programme" checked={look.on} disabled={!isDesktop()} onChange={onChange} />
    </div>
  );
}

const CHIP = "flex h-8 max-w-full min-w-0 items-center gap-2 rounded-full border border-line bg-white/[0.04] pr-3 pl-2 text-[12px] font-medium text-fg transition-colors hover:border-line-strong hover:bg-white/[0.08]";

/** Programs that stay as they are: chips to take away, and the open ones to add. */
function Exceptions({ programs, except, onChange, onLook }: { programs: readonly FramesProgram[]; except: readonly string[]; onChange: (except: string[]) => void; onLook: () => void }) {
  const [adding, setAdding] = useState(false);
  const listId = useId();
  const left = except.map((id) => programs.find((program) => program.id === id) ?? { id, name: id, icon: null });
  const open = programs.filter((program) => !except.includes(program.id));
  return (
    <SettingLine label="Ausnahmen" description="Programme, die bleiben sollen, wie sie sind." stacked>
      <div className="flex flex-wrap gap-1.5">
        {left.map((program) => (
          <button key={program.id} type="button" aria-label={`${program.name} nicht mehr ausnehmen`} onClick={() => onChange(except.filter((id) => id !== program.id))} className={CHIP}>
            <ProgramIcon icon={program.icon} />
            <span className="truncate">{program.name}</span>
            <X size={12} className="shrink-0 text-fg-subtle" aria-hidden />
          </button>
        ))}
        <button
          type="button"
          aria-expanded={adding}
          aria-controls={listId}
          onClick={() => {
            // What is open may have changed since the page came up.
            if (!adding) onLook();
            setAdding(!adding);
          }}
          className="flex h-8 items-center gap-1.5 rounded-full border border-dashed border-line-strong px-3 text-[12px] font-medium text-fg-muted transition-colors hover:text-fg"
        >
          {!adding && <Plus size={13} aria-hidden />}
          {adding ? "Fertig" : "Programm ausnehmen"}
        </button>
      </div>
      <div id={listId}>
        <Reveal open={adding}>
          <div role="group" aria-label="Offene Programme" className="rounded-[14px] border border-line bg-black/15 p-2.5">
            {open.length === 0 ? (
              <p className="px-1 text-[12px] leading-relaxed text-fg-muted">Gerade ist kein anderes Programm offen. Öffne es einmal, dann steht es hier.</p>
            ) : (
              <div className="flex flex-wrap gap-1.5">
                {open.map((program) => (
                  <button key={program.id} type="button" aria-label={`${program.name} ausnehmen`} onClick={() => onChange([...except, program.id])} className={CHIP}>
                    <ProgramIcon icon={program.icon} />
                    <span className="truncate">{program.name}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </Reveal>
      </div>
    </SettingLine>
  );
}

function ProgramIcon({ icon }: { icon: string | null }) {
  return icon ? <img src={icon} alt="" draggable={false} className="size-4 shrink-0 object-contain" /> : <AppWindow size={14} className="shrink-0 text-fg-subtle" aria-hidden />;
}

/** The Windows build the mod's author names as tested (readme of version 1.1). */
const DOTS_TESTED = "26200.9457";

function dotsHere(windhawk: WindhawkState): string {
  if (windhawk.dots === "on") return "Windhawk und der Mod sind bei dir schon an.";
  if (windhawk.dots === "off") return "Den Mod hast du schon, er ist aber aus.";
  if (windhawk.installed) return `Windhawk${windhawk.version ? ` ${windhawk.version}` : ""} hast du schon, der Mod fehlt noch.`;
  return "Windhawk ist noch nicht auf deinem PC.";
}

/** What NOVA can't do from outside, said plainly: whose work it is, what it risks, where to find it. */
function MacDots({ windhawk, build }: { windhawk: WindhawkState; build: string | null }) {
  const [steps, setSteps] = useState(false);
  return (
    <section aria-labelledby="mac-dots" className="mt-4 mb-2 rounded-[16px] border border-line bg-white/[0.02] p-3.5">
      <div className="flex items-center gap-2.5">
        <span className="aw-dots" aria-hidden>
          <i className="bg-window-minimize" />
          <i className="bg-window-maximize" />
          <i className="bg-window-close" />
        </span>
        <h3 id="mac-dots" className="text-[13px] font-medium text-fg">
          Mac-Punkte in allen Programmen
        </h3>
      </div>
      <p className="mt-2 text-[12px] leading-relaxed text-fg-muted">
        NOVAs Fenster haben sie schon. Bei anderen Programmen malt Windows die Knöpfe, und das ändert nur ein Programm, das sich direkt in Windows einklinkt: <b className="font-medium text-fg">Windhawk</b> mit dem Mod <b className="font-medium text-fg">Caption Buttons Customizer</b>. Beide sind kostenlos, quelloffen und nicht von NOVA.
      </p>
      <ul className="mt-2 list-disc space-y-1 pl-4 text-[12px] leading-relaxed text-fg-muted marker:text-fg-subtle">
        <li>Nach einem Windows-Update kann der Mod ausfallen, bis sein Autor ihn anpasst.</li>
        <li>
          Getestet hat er ihn mit Windows {DOTS_TESTED}.{build && (build === DOTS_TESTED ? " Das hast du auch." : ` Du hast ${build}.`)}
        </li>
        <li>Browser, Office und Apps aus dem Store behalten ihre Knöpfe.</li>
      </ul>
      <p className="mt-2.5 text-[12px] font-medium text-fg">{dotsHere(windhawk)}</p>
      <div className="mt-2.5 flex flex-wrap items-center gap-2">
        {!windhawk.installed && <PageButton onClick={() => void openFramesPage("windhawk")}>Windhawk ansehen</PageButton>}
        <PageButton onClick={() => void openFramesPage("dots")}>Mod ansehen</PageButton>
        {windhawk.dots !== "on" && (
          <button type="button" aria-expanded={steps} onClick={() => setSteps(!steps)} className="flex h-8 items-center gap-1.5 rounded-full px-2 text-[12px] font-medium text-fg-muted transition-colors hover:text-fg">
            <ChevronDown size={13} className={cn("transition-transform duration-300 ease-nova", steps && "rotate-180")} aria-hidden />
            So richtest du es ein
          </button>
        )}
      </div>
      <Reveal open={steps && windhawk.dots !== "on"}>
        <ol className="list-decimal space-y-1 pl-4 text-[12px] leading-relaxed text-fg-muted marker:text-fg-subtle">
          <li>{windhawk.installed ? "Öffne Windhawk und installiere dort den Mod." : "Installiere Windhawk und darin den Mod."}</li>
          <li>
            Trag in Windhawk unter „Settings“, „Advanced settings“, „More advanced settings“ bei „Process inclusion list“ <code className="rounded bg-white/[0.08] px-1 py-0.5 font-mono text-[11px] text-fg">dwm.exe</code> ein. Das ist der Teil von Windows, der alle Fenster zeichnet.
          </li>
          <li>Wähle beim Mod unter „Caption button style“ den Stil „macOS“.</li>
        </ol>
      </Reveal>
      <p className="mt-2.5 text-[11.5px] leading-relaxed text-fg-subtle">NOVA installiert und ändert hier nichts. Stand: Dezember 2026.</p>
    </section>
  );
}

function PageButton({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <Button size="sm" onClick={onClick}>
      {children}
      <ExternalLink size={12} aria-hidden />
      <span className="sr-only">(öffnet im Browser)</span>
    </Button>
  );
}

/** Opens and closes smoothly; closed, it isn't there. */
function Reveal({ open, children }: { open: boolean; children: ReactNode }) {
  return (
    <AnimatePresence initial={false}>
      {open && (
        // A little room at the sides, or the cut would take the rings of what is inside.
        <motion.div initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.26, ease: [0.22, 1, 0.36, 1] }} className="-mx-1.5 overflow-hidden px-1.5">
          <div className="pt-3 pb-1">{children}</div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
