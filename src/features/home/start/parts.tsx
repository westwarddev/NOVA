import { Star } from "lucide-react";
import { TasksIcon } from "@/components/icons";
import { Children, type CSSProperties, type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { describeDockWeather } from "@/features/dock/dockWeather";
import { useForecast } from "@/features/live/api";
import { addDays, clockTime, groupTasks, type Task, toISODate } from "@/features/productivity/model";
import { useProductivity } from "@/features/productivity/store";
import { useProfile } from "@/features/profile/useProfile";
import { cn } from "@/lib/cn";
import { NativeUnavailableError } from "@/lib/native";
import { greetingFor, isoWeek, uiLocale, useNow } from "@/lib/time";
import { useSettings } from "@/stores/settings";
import { clockParts } from "@/widgets/builtin/clocks/time";
import type { LibraryGame } from "./api";
import { gameButtonLabel, gameButtonProps, useStartActions } from "./actions";
import { artColors, monogram, SOURCE_LABELS, step } from "./model";

// ---------------------------------------------------------------------------
// Time and greeting
// ---------------------------------------------------------------------------

/** The greeting with the user's first name, the time and the date, right to the minute. */
export function useStartClock() {
  const now = useNow(60_000);
  const use24Hour = useSettings((s) => s.use24HourClock);
  const profile = useProfile();
  const locale = uiLocale();
  const clock = clockParts(now, use24Hour, locale);
  return {
    now,
    ...clock,
    greeting: `${greetingFor(now)}${profile.firstName ? `, ${profile.firstName}` : ""}`,
    /** The time as read aloud: "Es ist 19:42 Uhr", "Es ist 7:42 PM". */
    spoken: `Es ist ${clock.time}${clock.period ? ` ${clock.period}` : " Uhr"}`,
    firstName: profile.firstName,
    initials: profile.initials,
    date: new Intl.DateTimeFormat(locale, { weekday: "long", day: "numeric", month: "long" }).format(now),
    week: isoWeek(now),
  };
}

// ---------------------------------------------------------------------------
// Weather and the next task
// ---------------------------------------------------------------------------

export interface GlanceData {
  weather: { temperature: string; label: string; icon: React.ComponentType<{ size?: number; className?: string; strokeWidth?: number }> } | null;
  task: { title: string; when: string | null } | null;
}

/** When a task is due, short: "überfällig", "14:30", "heute", "morgen 14:30", "Do 14:30", "24. Dez."; null: some day. */
export function taskWhen(task: Pick<Task, "dueDate" | "dueTime">, overdue: boolean, now: Date, use24Hour: boolean, locale: string): string | null {
  if (overdue) return "überfällig";
  if (!task.dueDate) return null;
  const time = task.dueTime ? clockTime(task.dueTime, use24Hour, locale) : "";
  const today = toISODate(now);
  if (task.dueDate === today) return time || "heute";
  const [year, month, day] = task.dueDate.split("-").map(Number);
  const date = new Date(year!, month! - 1, day!);
  // Within the week its weekday says enough.
  const on = task.dueDate === addDays(today, 1) ? "morgen" : new Intl.DateTimeFormat(locale, task.dueDate < addDays(today, 7) ? { weekday: "short" } : { day: "numeric", month: "short" }).format(date);
  return [on, time].filter(Boolean).join(" ");
}

/** What's worth a look besides the games: the weather (when a place is set) and the next task. */
export function useGlance(now: Date): GlanceData {
  const forecast = useForecast();
  const status = useProductivity((s) => s.status);
  const load = useProductivity((s) => s.load);
  const tasks = useProductivity((s) => s.tasks);
  const use24Hour = useSettings((s) => s.use24HourClock);
  useEffect(() => {
    if (status === "idle") void load();
  }, [status, load]);

  let weather: GlanceData["weather"] = null;
  if (forecast.data) {
    const { label, icon } = describeDockWeather(forecast.data.current.weatherCode, forecast.data.current.isDay);
    weather = { temperature: `${Math.round(forecast.data.current.temperature)}°`, label, icon };
  }
  const groups = groupTasks(tasks, now);
  const next = groups.overdue[0] ?? groups.today[0] ?? groups.upcoming[0] ?? null;
  const task = next ? { title: next.title, when: taskWhen(next, groups.overdue[0] === next, now, use24Hour, uiLocale()) } : null;
  return { weather, task };
}

/** Weather and next task as small glass chips, plain text or console letters. */
export function Glance({ now, variant, className }: { now: Date; variant: "chips" | "plain" | "mono"; className?: string }) {
  const { weather, task } = useGlance(now);
  if (!weather && !task) return null;
  if (variant === "mono") {
    return (
      <p className={cn("flex flex-wrap items-center gap-x-5 gap-y-1 font-mono text-[11.5px] tracking-[0.14em] text-white/55 uppercase", className)}>
        {weather && (
          <span>
            <span className="text-white/90">{weather.temperature}</span> {weather.label}
          </span>
        )}
        {task && (
          <span className="max-w-[420px] truncate">
            Als Nächstes <span className="text-white/90">{task.title}</span>
            {task.when ? ` · ${task.when}` : ""}
          </span>
        )}
      </p>
    );
  }
  const chip = variant === "chips" ? "flex h-8 max-w-[360px] items-center gap-2 rounded-full border border-white/[0.12] bg-black/25 px-3.5 text-[12.5px] text-white/85 backdrop-blur-md" : "flex max-w-[420px] items-center gap-2 text-[13.5px] text-fg-muted";
  return (
    <div className={cn("flex flex-wrap items-center", variant === "chips" ? "gap-2" : "gap-x-6 gap-y-1.5", className)}>
      {weather && (
        <span className={chip}>
          <weather.icon size={variant === "chips" ? 14 : 15} strokeWidth={1.8} className="shrink-0 opacity-80" />
          <span className="font-semibold text-inherit tabular-nums">{weather.temperature}</span>
          <span className="truncate opacity-80">{weather.label}</span>
        </span>
      )}
      {task && (
        <span className={chip}>
          <TasksIcon size={variant === "chips" ? 14 : 15} strokeWidth={1.8} className="shrink-0 opacity-80" aria-hidden />
          <span className="truncate">
            <span className="opacity-70">Als Nächstes: </span>
            {task.title}
          </span>
          {task.when && <span className="shrink-0 opacity-60 tabular-nums">{task.when}</span>}
        </span>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Covers
// ---------------------------------------------------------------------------

/**
 * A game's picture filling its box: the portrait cover, Steam's wide header or a Store game's
 * square logo on its own blur, or for games without art a look of their own (colors from the name, the program's icon).
 * A picture that doesn't load gives way to that look instead of leaving an empty box.
 */
export function GameArtwork({ game, plain = false }: { game: LibraryGame; plain?: boolean }) {
  const [broken, setBroken] = useState<ReadonlySet<string>>(() => new Set());
  const fail = (src: string | null) => () => src && setBroken((before) => new Set(before).add(src));
  const cover = game.cover && !broken.has(game.cover) ? game.cover : null;
  const icon = game.icon && !broken.has(game.icon) ? game.icon : null;
  if (cover && game.square) {
    const { from, to } = artColors(game.name);
    return (
      <span aria-hidden className="absolute inset-0 overflow-hidden bg-black" style={{ background: `linear-gradient(165deg, ${from}, ${to})` }}>
        <img src={cover} alt="" draggable={false} className="absolute inset-0 size-full scale-150 object-cover opacity-80 blur-xl saturate-150" />
        <span className="absolute inset-0 bg-[linear-gradient(180deg,rgb(0_0_0/0.1)_40%,rgb(0_0_0/0.6))]" />
        <img src={cover} alt="" draggable={false} onError={fail(cover)} className={cn("absolute inset-x-[9%] aspect-square w-[82%] rounded-[10%] object-contain shadow-[0_10px_30px_rgb(0_0_0/0.45)]", plain ? "top-[22%]" : "top-[13%]")} />
        {!plain && (
          <span className="nova-start-art-name absolute inset-x-2.5 bottom-2.5">
            <span className="block text-[9.5px] font-semibold tracking-[0.14em] text-white/60 uppercase">{SOURCE_LABELS[game.source]}</span>
            <span className="mt-0.5 line-clamp-2 text-[13px] leading-tight font-bold text-white">{game.name}</span>
          </span>
        )}
      </span>
    );
  }
  if (cover && !game.wide) {
    return <img src={cover} alt="" draggable={false} decoding="async" onError={fail(cover)} className="nova-start-art absolute inset-0 size-full object-cover" />;
  }
  if (cover) {
    return (
      <span aria-hidden className="absolute inset-0 overflow-hidden bg-black">
        <img src={cover} alt="" draggable={false} className="absolute inset-0 size-full scale-150 object-cover opacity-70 blur-xl saturate-150" />
        <img src={cover} alt="" draggable={false} onError={fail(cover)} className="absolute inset-x-0 top-[30%] w-full shadow-[0_10px_30px_rgb(0_0_0/0.5)]" />
        {!plain && <span className="nova-start-art-name absolute inset-x-2.5 bottom-2.5 line-clamp-2 text-[12px] leading-tight font-semibold text-white/90 drop-shadow">{game.name}</span>}
      </span>
    );
  }
  const { from, to } = artColors(game.name);
  return (
    <span aria-hidden className="nova-start-generated absolute inset-0 overflow-hidden" style={{ "--art-from": from, "--art-to": to } as CSSProperties}>
      <span className="absolute inset-0 flex items-center justify-center pb-[18%]">
        {icon ? (
          <img src={icon} alt="" draggable={false} onError={fail(icon)} className="size-[34%] max-w-16 object-contain drop-shadow-[0_8px_18px_rgb(0_0_0/0.45)]" />
        ) : (
          <span className="text-[clamp(22px,30cqw,46px)] font-black tracking-tight text-white/90 drop-shadow-[0_4px_14px_rgb(0_0_0/0.35)]">{monogram(game.name)}</span>
        )}
      </span>
      {!plain && (
        <span className="nova-start-art-name absolute inset-x-2.5 bottom-2.5">
          <span className="block text-[9.5px] font-semibold tracking-[0.14em] text-white/60 uppercase">{SOURCE_LABELS[game.source]}</span>
          <span className="mt-0.5 line-clamp-2 text-[13px] leading-tight font-bold text-white">{game.name}</span>
        </span>
      )}
    </span>
  );
}

/** The light that runs around a starting game's tile and the words on it, or that it runs already. */
export function LaunchVeil({ game, compact = false }: { game: LibraryGame; compact?: boolean }) {
  const { launching, alreadyRunning } = useStartActions();
  if (alreadyRunning === game.id) {
    return (
      <span className="nova-start-veil absolute inset-0 flex items-end justify-center bg-[linear-gradient(180deg,transparent_35%,rgb(0_0_0/0.78))] p-2.5 text-center">
        <span className={cn("font-semibold text-white", compact ? "text-[11px]" : "text-[12.5px]")}>Läuft bereits</span>
      </span>
    );
  }
  if (launching !== game.id) return null;
  return (
    <>
      <span aria-hidden className="nova-start-ring" />
      <span aria-hidden className="nova-start-burst" />
      <span className="nova-start-veil absolute inset-0 flex flex-col items-center justify-end bg-[linear-gradient(180deg,transparent_35%,rgb(0_0_0/0.78))] p-2.5 text-center">
        <span className="nova-start-spinner mb-2 size-5 rounded-full border-2 border-white/25 border-t-white" aria-hidden />
        <span className={cn("font-semibold text-white", compact ? "text-[11px]" : "text-[12.5px]")}>Startet …</span>
        {!compact && SOURCE_LABELS[game.source] !== game.name && <span className="mt-0.5 text-[10.5px] text-white/65">über {SOURCE_LABELS[game.source]}</span>}
      </span>
    </>
  );
}

export function FavouriteBadge({ className }: { className?: string }) {
  return (
    <span className={cn("absolute top-2 right-2 flex size-6 items-center justify-center rounded-full bg-black/45 shadow-[0_2px_8px_rgb(0_0_0/0.35)] backdrop-blur-md", className)} title="Favorit">
      <Star size={12} className="fill-amber-300 text-amber-300" aria-hidden />
    </span>
  );
}

/** The green sign of a game that runs: "Läuft" with a breathing dot, or the dot alone on small tiles. */
export function RunningBadge({ compact = false, className }: { compact?: boolean; className?: string }) {
  return (
    <span className={cn("nova-start-running absolute z-[2] flex items-center rounded-full bg-black/60 backdrop-blur-md", compact ? "top-1.5 left-1.5 size-5 justify-center" : "top-2 left-2 h-6 gap-1.5 pr-2.5 pl-2 text-[11px] font-semibold text-white", className)} title="Läuft gerade">
      <RunningDot />
      {!compact && "Läuft"}
    </span>
  );
}

export function RunningDot({ className }: { className?: string }) {
  return <span aria-hidden className={cn("nova-start-running-dot block size-2 shrink-0 rounded-full bg-success", className)} />;
}

/** What a tile wears: running (left), favourite (right), and that an update waits (below). */
export function GameBadges({ game, compact = false }: { game: LibraryGame; compact?: boolean }) {
  const { launching, alreadyRunning, running } = useStartActions();
  const runs = running.has(game.id);
  return (
    <>
      {runs && <RunningBadge compact={compact} />}
      {game.favourite && <FavouriteBadge className={compact ? "top-1.5 right-1.5 size-5" : undefined} />}
      {!game.ready && !runs && !compact && launching !== game.id && alreadyRunning !== game.id && <UpdateBadge />}
    </>
  );
}

export function UpdateBadge() {
  return <span className="nova-start-update absolute bottom-2 left-2 rounded-full bg-black/55 px-2 py-0.5 text-[10px] font-semibold text-white/85 backdrop-blur-md">Update</span>;
}

/** A game as a tall box with its cover: click starts it (or brings it to the front), right-click opens its menu. */
export function GameTile({ game, className, onFocusGame, children, badges = true, plain = false, tabIndex }: { game: LibraryGame; className?: string; onFocusGame?: (game: LibraryGame | null) => void; children?: ReactNode; badges?: boolean; plain?: boolean; tabIndex?: number }) {
  const actions = useStartActions();
  return (
    <button
      type="button"
      {...gameButtonProps(game, actions)}
      tabIndex={tabIndex}
      aria-label={gameButtonLabel(game, actions.running.has(game.id))}
      onClick={() => actions.launch(game)}
      onPointerEnter={() => onFocusGame?.(game)}
      onFocus={() => onFocusGame?.(game)}
      className={cn("nova-start-tile group relative block shrink-0 overflow-hidden [container-type:inline-size]", className)}
    >
      <GameArtwork game={game} plain={plain} />
      {badges && <GameBadges game={game} />}
      {children}
      <LaunchVeil game={game} />
    </button>
  );
}

// ---------------------------------------------------------------------------
// The row of games
// ---------------------------------------------------------------------------

/**
 * A row that scrolls sideways (wheel too), fades at an edge with more behind it, and moves
 * the focus between its games with the arrow keys.
 */
export function Shelf({ children, className, label, fade = true }: { children: ReactNode; className?: string; label: string; fade?: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  const [edges, setEdges] = useState({ start: false, end: false });
  // Every scroll event measures; the row only draws again when an edge changes.
  const measure = useCallback(() => {
    const row = ref.current;
    if (!row) return;
    const start = row.scrollLeft > 4;
    const end = row.scrollLeft + row.clientWidth < row.scrollWidth - 4;
    setEdges((before) => (before.start === start && before.end === end ? before : { start, end }));
  }, []);

  // Also when a game comes or goes: the row itself keeps its size then.
  const count = Children.count(children);
  useEffect(measure, [measure, count]);
  useEffect(() => {
    const row = ref.current;
    if (!row) return;
    row.addEventListener("scroll", measure, { passive: true });
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(row);
    return () => {
      row.removeEventListener("scroll", measure);
      observer?.disconnect();
    };
  }, [measure]);

  const onWheel = (event: React.WheelEvent<HTMLDivElement>) => {
    const row = ref.current;
    if (!row || Math.abs(event.deltaX) > Math.abs(event.deltaY) || row.scrollWidth <= row.clientWidth) return;
    row.scrollBy({ left: event.deltaY, behavior: "auto" });
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight" && event.key !== "Home" && event.key !== "End") return;
    const items = [...(ref.current?.querySelectorAll<HTMLElement>("[data-game]") ?? [])];
    const index = items.indexOf(document.activeElement as HTMLElement);
    if (index < 0) return;
    event.preventDefault();
    const next = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1 : step(index, event.key === "ArrowRight" ? 1 : -1, items.length);
    items[next]?.focus();
    // The row's own scroll-behavior: smooth, or at once with reduced motion (start.css).
    items[next]?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  };

  const mask = fade && (edges.start || edges.end) ? `linear-gradient(90deg, ${edges.start ? "transparent 0, #000 64px" : "#000 0"}, ${edges.end ? "#000 calc(100% - 64px), transparent 100%" : "#000 100%"})` : undefined;
  return (
    <div
      ref={ref}
      role="group"
      aria-label={label}
      onWheel={onWheel}
      onKeyDown={onKeyDown}
      className={cn("nova-start-shelf flex overflow-x-auto overflow-y-visible", className)}
      style={mask ? { maskImage: mask, WebkitMaskImage: mask } : undefined}
    >
      {children}
    </div>
  );
}

/** Where the arrow keys have a meaning of their own. */
const OWN_ARROWS = "input, textarea, select, [contenteditable], [role=dialog], [role=menu], [role=listbox], [role=radiogroup], [role=tablist], [role=slider]";

/**
 * ← and → for a row before anything in it has the focus, e.g. right after the page opened or with
 * its "Spielen" button clicked. Left to whatever uses the arrows itself (a field, a menu, a dialog).
 */
export function useRowKeys(move: (delta: 1 | -1) => void) {
  const latest = useRef(move);
  latest.current = move;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      if (event.defaultPrevented || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
      if ((event.target instanceof Element && event.target.closest(OWN_ARROWS)) || document.querySelector("[aria-modal=true]")) return;
      event.preventDefault();
      latest.current(event.key === "ArrowRight" ? 1 : -1);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

/** What stands where the games would be while they load, when there are none, or when reading failed. */
export function ShelfMessage({ error, empty, onRetry, tone = "glass" }: { error: unknown; empty: boolean; onRetry?: () => void; tone?: "glass" | "plain" | "mono" }) {
  const text =
    error instanceof NativeUnavailableError
      ? "Deine Spiele zeigt NOVA in der Desktop-App."
      : error
        ? "Deine Spiele ließen sich gerade nicht lesen."
        : empty
          ? "Noch keine Spiele gefunden. NOVA kennt Steam, Epic, EA, Ubisoft, GOG, Rockstar, Xbox, Roblox und Minecraft."
          : "";
  if (!text) return null;
  return (
    <div
      role="status"
      className={cn(
        "flex items-center gap-3 text-[13px]",
        tone === "glass" && "w-fit rounded-[16px] border border-white/[0.1] bg-black/30 px-4 py-3 text-white/80 backdrop-blur-md",
        tone === "plain" && "text-fg-muted",
        tone === "mono" && "font-mono text-[11.5px] tracking-[0.12em] text-white/55 uppercase",
      )}
    >
      {text}
      {error && !(error instanceof NativeUnavailableError) && onRetry ? (
        <button type="button" onClick={onRetry} className={cn("rounded-full border px-3 py-1 text-[12px] font-medium normal-case", tone === "plain" ? "border-line text-fg hover:bg-white/[0.06]" : "border-white/15 text-white/90 hover:bg-white/10")}>
          Nochmal
        </button>
      ) : null}
    </div>
  );
}

/** Stand-ins for covers while the games load. */
export function ShelfSkeleton({ count, className }: { count: number; className: string }) {
  return (
    <>
      {Array.from({ length: count }, (_, i) => (
        <span key={i} aria-hidden className={cn("nova-start-skeleton block shrink-0", className)} style={{ animationDelay: `${i * 90}ms` }} />
      ))}
    </>
  );
}

// ---------------------------------------------------------------------------
// Pictures that change softly
// ---------------------------------------------------------------------------

/** One picture over the last: the new one fades in, the old one leaves once it has. Without a picture, the last one fades away. */
export function Crossfade({ src, className, imageClassName }: { src: string | null; className?: string; imageClassName?: string }) {
  const [layers, setLayers] = useState<{ src: string; key: number }[]>(() => (src ? [{ src, key: 0 }] : []));
  const counter = useRef(1);
  useEffect(() => {
    setLayers((current) => {
      if (!src || current.at(-1)?.src === src) return current;
      return [...current.slice(-1), { src, key: counter.current++ }];
    });
  }, [src]);
  return (
    <div aria-hidden className={cn("pointer-events-none absolute inset-0 overflow-hidden transition-opacity duration-700", !src && "opacity-0", className)}>
      {layers.map((layer, i) => (
        <img
          key={layer.key}
          src={layer.src}
          alt=""
          draggable={false}
          className={cn("absolute inset-0 size-full object-cover", i === layers.length - 1 && layers.length > 1 && "nova-start-fade-in", imageClassName)}
          onAnimationEnd={() => setLayers((current) => current.slice(-1))}
        />
      ))}
    </div>
  );
}

/** Follows the pointer and the keyboard over a row, a little late, so sweeping over covers doesn't load every picture. */
export function useSettledGame(delay = 140) {
  const [game, setGame] = useState<LibraryGame | null>(null);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const point = (next: LibraryGame | null) => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setGame(next), delay);
  };
  return [game, point] as const;
}
