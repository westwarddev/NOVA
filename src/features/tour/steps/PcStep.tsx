import { ArrowRight, Check, Folder, Gamepad2, Music2 } from "lucide-react";
import { type ReactNode, useCallback, useMemo, useState } from "react";
import { Button } from "@/components/ui/Button";
import { Switch } from "@/components/ui/Switch";
import { designOf, type NovaDesign } from "@/design/design";
import { DesktopCanvas } from "@/features/desktop/DesktopCanvas";
import { PLAIN_DRESS } from "@/features/desktop/DesktopWidgetView";
import type { DesktopLayout } from "@/features/desktop/types";
import { DesignStage } from "@/features/design/studio/DesignStage";
import { useDesign } from "@/features/design/studio/useDesign";
import { WINDOWS_DEFAULTS } from "@/features/design/windows/taskbar";
import { TaskbarMini } from "@/features/design/windows/TaskbarMini";
import { dockWidget } from "@/features/dock/widgets/registry";
import type { DockApp } from "@/features/dock/types";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { useTour } from "../store";
import { type PcSwitch, TIDY, useDesktopSwitch, useDockSwitch, useDockWidgets, useIslandSwitch, useTidyTaskbar } from "../switches";
import { suggestedDesktop, suggestedWidgets } from "../uses";
import { StepTitle, useStepAction } from "./frame";
import { usePictures } from "./pictures";

/**
 * What NOVA may change on this PC. Every switch shows what is really so, works at once and
 * takes its change back again; nothing is switched by going on.
 */
export function PcStep() {
  const desktop = isDesktop();
  const uses = useSettings((s) => s.pcUses);
  const icons = useTour((s) => s.icons);
  const variant = useTour((s) => s.variant);
  const studio = useDesign();
  const { wallpaper, apps } = usePictures();
  const design = useMemo(() => designOf(studio.design.window, studio.island, studio.dock.look), [studio.design.window, studio.island, studio.dock.look]);
  const suggested = useMemo(() => suggestedWidgets(uses), [uses]);
  const arrangement = useMemo(() => suggestedDesktop(uses), [uses]);
  const clock = useMemo(() => arrangement.build(), [arrangement]);

  const dock = useDockSwitch();
  const widgets = useDockWidgets(suggested);
  const taskbar = useTidyTaskbar();
  const island = useIslandSwitch();
  const desk = useDesktopSwitch(arrangement);
  useStepAction({});

  const names = suggested.slice(0, 3).map((widget) => dockWidget(widget.kind)?.name ?? "");
  const something = dock.on || island.on || desk.on || (taskbar.on && !taskbar.already);
  const stage = { design, islandBase: studio.island, wallpaper, apps };

  return (
    <>
      <StepTitle title="Was darf ich an deinem PC ändern?">
        {!desktop ? "Das geht nur in der NOVA-App auf deinem PC." : something ? "Jeder Schalter wirkt sofort. Ausschalten macht es wieder rückgängig." : "Noch ist alles aus. Einschalten wirkt sofort, ausschalten macht es wieder rückgängig."}
      </StepTitle>
      <ul className="grid grid-cols-3 gap-3.5">
        <Choice title="NOVA-Dock" line="Ersetzt die Taskleiste. Aus holt sie sofort zurück." control={dock} picture={<DesktopCut {...stage} from="bottom" zoom={1.75} />} />
        <Choice
          title="Widgets im Dock"
          line={widgets.own ? "Deine eigenen bleiben, wie sie sind." : dock.on ? `${names.join(", ")} und mehr.` : "Passend zu dir. Geht, sobald das Dock an ist."}
          control={widgets}
          hidden={widgets.own}
          disabled={!dock.on}
          picture={<DesktopCut {...stage} from="bottom" zoom={2.5} widgets={studio.widgets.length > 0 ? studio.widgets : suggested} align="end" />}
        />
        <Choice
          title="Taskleiste aufräumen"
          line={taskbar.locked === "dock" ? "Nicht nötig, solange das Dock da ist." : taskbar.locked === "windows" ? "Dein Windows lässt das leider nicht zu." : taskbar.already ? "Ist bei dir schon aufgeräumt." : "Kleine Suche, ein Knopf weniger. Aus stellt beides wieder her."}
          control={taskbar}
          disabled={taskbar.locked !== null || taskbar.already}
          picture={<BarPicture values={{ ...(taskbar.state?.values ?? { ...WINDOWS_DEFAULTS, light: false }), ...TIDY }} apps={apps} wallpaper={wallpaper} accent={taskbar.state?.accent ?? null} />}
        />
        <Choice title="Island" line="Musik und Timer oben am Bildschirm. Aus kommt sie nur, wenn ich antworte oder etwas frage." control={island} picture={<DesktopCut {...stage} from="top" zoom={2.1} />} />
        <Choice title="Uhr auf dem Desktop" line="Hinter deinen Fenstern. Deine Symbole bleiben, wo sie sind." control={desk} picture={<DeskPicture layout={clock} wallpaper={wallpaper} />} />
        <Choice
          title="Symbole als Glas"
          line={icons ? "Zeige ich dir gleich am Ende." : "Erst in Ruhe ansehen, dann entscheiden."}
          picture={<GlassPicture wallpaper={wallpaper} />}
          action={
            <Button size="sm" aria-pressed={icons} aria-label="Symbole als Glas am Ende zeigen" icon={icons ? <Check size={13} aria-hidden /> : undefined} onClick={() => useTour.setState({ icons: !icons })}>
              {icons ? "Gemerkt" : variant === "update" ? "Danach" : "Später"}
              {!icons && <ArrowRight size={13} aria-hidden />}
            </Button>
          }
        />
      </ul>
    </>
  );
}

interface ChoiceProps {
  title: string;
  line: string;
  picture: ReactNode;
  control?: PcSwitch;
  disabled?: boolean;
  /** Nothing to switch here. */
  hidden?: boolean;
  /** In the switch's place. */
  action?: ReactNode;
}

function Choice({ title, line, picture, control, disabled = false, hidden = false, action }: ChoiceProps) {
  const on = control?.on ?? false;
  const problem = isDesktop() && !disabled ? control?.problem : null;
  return (
    <li className={cn("flex flex-col overflow-hidden rounded-[20px] border transition-[background-color,border-color] duration-300 ease-nova", on && !disabled ? "border-accent/70 bg-accent/[0.08]" : "border-line bg-white/[0.03]")}>
      <div aria-hidden inert className={cn("relative h-[92px] overflow-hidden transition-[opacity,filter] duration-500", disabled && !on ? "opacity-40 saturate-50" : "opacity-100")}>
        {picture}
      </div>
      <div className="flex flex-1 items-start gap-3 px-4 pt-3 pb-3.5">
        <div className="min-w-0 flex-1">
          <h3 className="text-[14.5px] font-semibold tracking-[-0.005em] text-fg">{title}</h3>
          {problem ? (
            <p role="alert" className="mt-0.5 text-[12.5px] leading-snug text-warning">
              {problem}{" "}
              {!control!.ready && (
                <button type="button" onClick={control!.retry} className="font-medium text-fg underline underline-offset-2">
                  Nochmal fragen
                </button>
              )}
            </p>
          ) : (
            <p className="mt-0.5 text-[12.5px] leading-snug text-pretty text-fg-muted">{line}</p>
          )}
        </div>
        {action}
        {control && !hidden && <Switch label={title} checked={on} disabled={!control.ready || disabled} onChange={control.set} />}
      </div>
    </li>
  );
}

/** A strip of the desktop as the design dresses it: along its top (the Island) or its bottom (the dock). */
function DesktopCut({ from, zoom, align = "center", ...stage }: { design: NovaDesign; islandBase: React.ComponentProps<typeof DesignStage>["islandBase"]; wallpaper: string | null; apps: readonly DockApp[]; widgets?: React.ComponentProps<typeof DesignStage>["widgets"]; from: "top" | "bottom"; zoom: number; align?: "center" | "end" }) {
  const left = align === "end" ? 1 - zoom * 0.93 : (1 - zoom) / 2;
  return (
    <div className={cn("absolute", from === "top" ? "top-0" : "bottom-0")} style={{ width: `${zoom * 100}%`, left: `${left * 100}%` }}>
      <DesignStage {...stage} scene="music" thumbnail bare />
    </div>
  );
}

/** The studio's small picture of the taskbar is drawn for narrower cards: this much larger it fills one here. */
const BAR_SCALE = 1.5;

function BarPicture(props: Pick<React.ComponentProps<typeof TaskbarMini>, "values" | "apps" | "wallpaper" | "accent">) {
  const top = props.values.position === "top";
  return (
    <div className={cn("absolute left-0", top ? "top-0 origin-top-left" : "bottom-0 origin-bottom-left")} style={{ width: `${100 / BAR_SCALE}%`, transform: `scale(${BAR_SCALE})` }}>
      <TaskbarMini {...props} thumbnail />
    </div>
  );
}

const SCREEN = { w: 1536, h: 864 } as const;
const SCREEN_RECT = { x: 0, y: 0, ...SCREEN } as const;
const FALLBACK_WALLPAPER = "radial-gradient(120% 80% at 15% 10%, #2c4a6e 0%, transparent 55%), radial-gradient(90% 70% at 85% 90%, #35506b 0%, transparent 60%), linear-gradient(160deg, #101726, #07090f)";
const behind = (wallpaper: string | null) => ({ background: wallpaper ? `url("${wallpaper}") center / cover` : FALLBACK_WALLPAPER });

/** The suggested widgets on a small desktop. */
function DeskPicture({ layout, wallpaper }: { layout: DesktopLayout; wallpaper: string | null }) {
  const [width, setWidth] = useState(280);
  const measure = useCallback((element: HTMLElement | null) => {
    if (element && element.clientWidth > 0) setWidth(element.clientWidth);
  }, []);
  const scale = width / SCREEN.w;
  // The widgets' middle in the picture's middle: the strip is far flatter than a screen.
  const middle = layout.widgets.length > 0 ? (Math.min(...layout.widgets.map((w) => w.y)) + Math.max(...layout.widgets.map((w) => w.y + w.h))) / 2 : SCREEN.h / 2;
  return (
    <div ref={measure} className="absolute inset-0" style={behind(wallpaper)}>
      <div className="absolute top-1/2 left-0 origin-top-left" style={{ width: SCREEN.w, height: SCREEN.h, transform: `scale(${scale}) translateY(${-middle}px)` }}>
        <DesktopCanvas layout={layout} room={layout.area} display={SCREEN_RECT} wall={null} dress={PLAIN_DRESS} preview />
      </div>
    </div>
  );
}

const TILES = [Folder, Gamepad2, Music2] as const;

/** Icons on panes of glass, drawn. */
function GlassPicture({ wallpaper }: { wallpaper: string | null }) {
  return (
    <div className="absolute inset-0 flex items-center justify-center gap-4" style={behind(wallpaper)}>
      {TILES.map((Icon, i) => (
        <span key={i} className="grid size-[52px] place-items-center rounded-[16px] border border-white/25 bg-white/[0.16] text-white shadow-[inset_0_1px_0_rgb(255_255_255/0.35),0_10px_24px_-12px_rgb(0_0_0/0.7)] backdrop-blur-md">
          <Icon size={25} strokeWidth={1.6} />
        </span>
      ))}
    </div>
  );
}
