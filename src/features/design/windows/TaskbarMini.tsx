import { ChevronUp, CloudSun, Layers2, Search, Volume2, Wifi } from "lucide-react";
import { AnimatePresence, LayoutGroup, motion } from "motion/react";
import { type CSSProperties, type ReactNode, useEffect, useId, useState } from "react";
import type { DockApp } from "@/features/dock/types";
import { cn } from "@/lib/cn";
import { colourOf, type TaskbarValues } from "./taskbar";
import "./windows-taskbar.css";

/** A setting whose effect only shows at its moment: the picture plays it while its row is pointed at. */
export type Spot = "flashing" | "endTask" | "autoHide" | null;

interface TaskbarMiniProps {
  values: TaskbarValues;
  apps: readonly DockApp[];
  wallpaper: string | null;
  /** Windows' accent colour. */
  accent: string | null;
  displays?: number;
  spot?: Spot;
  /** A small still picture for a card: no clock text, no second screen. */
  thumbnail?: boolean;
  className?: string;
}

const FALLBACK_WALLPAPER = "radial-gradient(120% 90% at 15% 10%, #3b6ea5 0%, transparent 58%), radial-gradient(90% 80% at 85% 95%, #6a46a8 0%, transparent 62%), linear-gradient(160deg, #18233d, #0c1020)";
const WINDOWS_BLUE = "#0078d4";
const GLIDE = { type: "spring", stiffness: 420, damping: 36 } as const;

/** Lengths in the picture (em of the bar), enough to know how many apps fit. */
const ROOM = { across: 42, down: 24.5 };
const TRAY = { across: 9.2, withSeconds: 10.6, down: 6.6 };
const CELL = 2.45;
const NAMED = 6;
/** A card's picture is a few finger widths wide: things are bigger in it, so fewer fit. */
const SMALL_ROOM = { across: 26, down: 19.5, tray: 4.4, trayDown: 2.6, widgets: 2.6, box: 4.6, named: 4.9 };
const SEARCH: Record<TaskbarValues["search"], number> = { hidden: 0, icon: CELL, label: 6.5, box: 7.4 };

/** Open apps carry their name when names are shown and the bar lies flat. */
const named = (values: TaskbarValues, app: DockApp) => values.labels !== "hide" && app.running && isFlat(values);
const isFlat = (values: Pick<TaskbarValues, "position">) => values.position === "bottom" || values.position === "top";

/** The apps that fit beside everything else the bar shows: from the front, as Windows does. */
export function fittingApps(values: TaskbarValues, apps: readonly DockApp[], thumbnail = false): readonly DockApp[] {
  const flat = isFlat(values);
  const tray = thumbnail ? (flat ? SMALL_ROOM.tray : SMALL_ROOM.trayDown) : flat ? (values.seconds ? TRAY.withSeconds : TRAY.across) : TRAY.down;
  const widgets = !values.widgets ? 0 : flat && !thumbnail ? 4.4 : CELL;
  const search = !flat ? (values.search === "hidden" ? 0 : CELL) : thumbnail && values.search === "box" ? SMALL_ROOM.box : SEARCH[values.search];
  // In the middle, what the tray takes at one end is missing at the other as well.
  const ends = values.align === "center" ? 2 * Math.max(tray, widgets) : tray + widgets;
  const { across, down } = thumbnail ? SMALL_ROOM : ROOM;
  let room = (flat ? across : down) - ends - CELL - search - (values.taskView ? CELL : 0);
  const fitting: DockApp[] = [];
  for (const app of apps) {
    room -= named(values, app) ? (thumbnail ? SMALL_ROOM.named : NAMED) : CELL;
    if (room < 0) break;
    fitting.push(app);
  }
  return fitting;
}

function useClock(seconds: boolean, still: boolean): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    if (still) return;
    setNow(new Date());
    const timer = setInterval(() => setNow(new Date()), seconds ? 1000 : 10_000);
    return () => clearInterval(timer);
  }, [seconds, still]);
  return now;
}

function describe(values: TaskbarValues): string {
  const edge = { bottom: "unten", top: "oben", left: "links", right: "rechts" }[values.position];
  const colour = { dark: "dunkel", light: "hell", accent: "in der Akzentfarbe" }[colourOf(values)];
  const search = { hidden: "ohne Suche", icon: "mit Suchsymbol", label: "mit Suche", box: "mit Suchfeld" }[values.search];
  return `So sieht deine Taskleiste aus: ${edge}, ${colour}, Symbole ${values.align === "center" ? "in der Mitte" : "am Anfang"}, ${search}${values.autoHide ? ", blendet sich aus" : ""}`;
}

/** Windows' taskbar on a small screen, drawn: each choice shows here at once. */
export function TaskbarMini({ values, apps, wallpaper, accent, displays = 1, spot = null, thumbnail = false, className }: TaskbarMiniProps) {
  const group = useId();
  const now = useClock(values.seconds, thumbnail);
  const flat = isFlat(values);
  const small = values.size === "small";
  const shown = fittingApps(values, apps, thumbnail);
  // Who gets the badge and the attention: an open app that isn't in front.
  const busy = (shown.findLast((app) => app.running && !app.active) ?? shown.at(-1))?.id;
  const colour = colourOf(values);
  const time = now.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit", second: values.seconds && flat ? "2-digit" : undefined });

  const widgets = values.widgets && (
    <Piece key="widgets" className="wtb-widgets">
      <CloudSun className="wtb-sun" aria-hidden />
      {flat && !thumbnail && <span className="wtb-text">18°</span>}
    </Piece>
  );
  const bar = (
    <motion.div
      key={values.position}
      className="wtb-bar"
      data-edge={values.position}
      data-align={values.align}
      data-colour={colour}
      data-clear={values.transparency || undefined}
      data-small={small || undefined}
      data-tucked={(values.autoHide && !spot) || undefined}
      initial={thumbnail ? false : { opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
      transition={{ duration: 0.22 }}
    >
      <LayoutGroup id={group}>
        <div className="wtb-zone" data-zone="lead">
          <AnimatePresence initial={false}>{values.align === "center" && widgets}</AnimatePresence>
        </div>
        <div className="wtb-zone" data-zone="main">
          <AnimatePresence initial={false} mode="popLayout">
            <Piece key="start">
              <span className="wtb-start" aria-hidden>
                <i />
                <i />
                <i />
                <i />
              </span>
            </Piece>
            {values.search !== "hidden" && (
              <Piece key="search" className="wtb-search" data-kind={flat ? values.search : "icon"}>
                <Search aria-hidden />
                {flat && values.search !== "icon" && (thumbnail ? <span className="wtb-line" /> : <span className="wtb-text">Suchen</span>)}
              </Piece>
            )}
            {values.taskView && (
              <Piece key="taskView">
                <Layers2 aria-hidden />
              </Piece>
            )}
            {shown.map((app) => (
              <Piece key={app.id} className="wtb-app" data-active={app.active || undefined} data-running={app.running || undefined} data-named={named(values, app) || undefined} data-flash={(spot === "flashing" && values.flashing && app.id === busy) || undefined}>
                <span className="wtb-icon" data-small={small || values.smallIcons === "always" || undefined}>
                  {typeof app.icon === "string" ? <img src={app.icon} alt="" draggable={false} /> : (app.icon ?? <b>{app.name.charAt(0)}</b>)}
                  {values.badges && app.id === busy && <em>2</em>}
                </span>
                {named(values, app) && (thumbnail ? <span className="wtb-line" /> : <span className="wtb-text wtb-name">{app.name}</span>)}
              </Piece>
            ))}
          </AnimatePresence>
        </div>
        <div className="wtb-zone" data-zone="tray">
          <AnimatePresence initial={false}>{values.align === "left" && widgets}</AnimatePresence>
          <Piece key="tray" className="wtb-tray">
            {thumbnail ? (
              <span className="wtb-line" />
            ) : (
              <>
                <ChevronUp aria-hidden />
                <Wifi aria-hidden />
                <Volume2 aria-hidden />
                <span className="wtb-clock">
                  <span>{time}</span>
                  {flat && !small && <span>{now.toLocaleDateString("de-DE", { day: "2-digit", month: "2-digit", year: "numeric" })}</span>}
                </span>
              </>
            )}
          </Piece>
        </div>
      </LayoutGroup>
    </motion.div>
  );

  return (
    <div
      role="img"
      aria-label={describe(values)}
      className={cn("wtb-screen", className)}
      data-thumbnail={thumbnail || undefined}
      style={{ "--wtb-accent": accent ?? WINDOWS_BLUE, backgroundImage: wallpaper ? `url("${wallpaper}")` : FALLBACK_WALLPAPER } as CSSProperties}
    >
      <AnimatePresence initial={false}>{bar}</AnimatePresence>
      {!thumbnail && displays > 1 && <SecondScreen values={values} apps={apps} />}
      <AnimatePresence>
        {spot === "endTask" && (
          <motion.div key="menu" className="wtb-menu" data-edge={values.position} initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: 0.16 }}>
            <span>{apps.find((app) => app.running)?.name ?? "App"}</span>
            <span>Von Taskleiste lösen</span>
            {values.endTask && <span data-new>Task beenden</span>}
            <span>Fenster schließen</span>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

/** One thing on the bar. It glides when the bar's order changes and fades when it comes or goes. */
function Piece({ className, children, ...data }: { className?: string; children: ReactNode; [data: `data-${string}`]: string | boolean | undefined }) {
  return (
    <motion.span layout="position" className={cn("wtb-piece", className)} initial={{ opacity: 0, scale: 0.6 }} animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: 0.6 }} transition={GLIDE} {...data}>
      {children}
    </motion.span>
  );
}

/** The other display, in the corner: whether it has a bar, and how much of the apps. */
function SecondScreen({ values, apps }: { values: TaskbarValues; apps: readonly DockApp[] }) {
  const running = apps.filter((app) => app.running).length;
  const dots = values.appsOn === "all" ? Math.max(2, Math.min(5, running + 1)) : 1;
  return (
    <div className="wtb-second" aria-hidden>
      <b>2</b>
      <AnimatePresence initial={false}>
        {values.allDisplays && (
          <motion.span key={values.position} className="wtb-second-bar" data-edge={values.position} data-colour={colourOf(values)} initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.2 }}>
            {Array.from({ length: dots }, (_, index) => (
              <i key={index} data-wide={values.labelsOther !== "hide" || undefined} />
            ))}
          </motion.span>
        )}
      </AnimatePresence>
    </div>
  );
}
