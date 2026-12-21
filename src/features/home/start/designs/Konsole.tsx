import { AppWindow, Ellipsis, Play, Star } from "lucide-react";
import { useRef, useState } from "react";
import { cn } from "@/lib/cn";
import { type LibraryGame, useGameArt } from "../api";
import { gameButtonProps, useStartActions } from "../actions";
import { artColors, gameFacts, readyLabel, step } from "../model";
import { Crossfade, GameArtwork, GameBadges, Glance, LaunchVeil, RunningDot, Shelf, ShelfMessage, ShelfSkeleton, useRowKeys, useStartClock } from "../parts";
import type { DesignProps } from "./types";

/**
 * Konsole: like a game console's home. One game has the focus: its picture fills the screen,
 * its logo and a big "Spielen" button sit at the bottom. Arrow keys move the focus along the
 * row, Enter plays; a click picks a game, a second click (or the button) starts it.
 */
export function Konsole({ games, total, ready, status, error, retry }: DesignProps) {
  const clock = useStartClock();
  const actions = useStartActions();
  const [focusId, setFocusId] = useState<string | null>(null);
  const focused = games.find((g) => g.id === focusId) ?? games[0] ?? null;
  const art = useGameArt(focused);
  const hero = focused?.hasArt ? (art.data?.hero ?? null) : null;
  const logo = focused?.hasArt && !art.isPlaceholderData ? (art.data?.logo ?? null) : null;
  const launching = focused !== null && actions.launching === focused.id;
  const runs = focused !== null && actions.running.has(focused.id);
  // The arrow keys work as the hint at the foot says, also before a cover has the focus.
  const row = useRef<HTMLDivElement>(null);
  useRowKeys((delta) => {
    const next = focused && games[step(games.indexOf(focused), delta, games.length)];
    if (!next) return;
    setFocusId(next.id);
    const tile = [...(row.current?.querySelectorAll<HTMLElement>("[data-game]") ?? [])].find((item) => item.dataset.game === next.id);
    tile?.focus({ preventScroll: true });
    tile?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  });

  return (
    <section aria-label="Start" className="nova-start-konsole relative h-full overflow-hidden rounded-[30px] border border-white/[0.08] bg-[#05070a] shadow-[0_30px_80px_-30px_rgb(0_0_0/0.8)]">
      <div aria-hidden className="absolute inset-0">
        <Crossfade src={!hero ? (focused?.cover ?? null) : null} imageClassName="scale-[1.4] blur-[80px] saturate-[1.5] opacity-80" />
        {focused && !hero && !focused.cover && <GeneratedRoom key={focused.id} game={focused} />}
        <Crossfade src={hero} imageClassName="object-[60%_22%]" />
        <div className="absolute inset-0 bg-[linear-gradient(90deg,rgb(4_6_9/0.92)_0%,rgb(4_6_9/0.62)_38%,rgb(4_6_9/0.12)_72%,rgb(4_6_9/0.25)_100%)]" />
        <div className="absolute inset-0 bg-[linear-gradient(180deg,rgb(4_6_9/0.75)_0%,transparent_26%,transparent_58%,rgb(4_6_9/0.85)_100%)]" />
      </div>

      <div className="relative z-10 flex h-full flex-col px-[clamp(22px,3.2vw,48px)] pt-[clamp(16px,2.6vh,28px)] pb-[clamp(18px,3.4vh,36px)]">
        <header className="flex items-start justify-between gap-6">
          <div className="flex min-w-0 items-center gap-3">
            <span className="accent-gradient flex size-11 shrink-0 items-center justify-center rounded-full text-[15px] font-semibold text-on-accent shadow-[0_0_0_2px_rgb(255_255_255/0.35),0_8px_24px_-8px_rgb(0_0_0/0.8)]">{clock.initials}</span>
            <div className="min-w-0">
              <h1 className="truncate text-[16px] font-semibold text-white">{clock.greeting}</h1>
              <p className="text-[12.5px] text-white/60">{status === "success" ? readyLabel(ready, total) : "Deine Spiele"}</p>
            </div>
          </div>
          <div className="flex items-start gap-6">
            <Glance now={clock.now} variant="chips" className="mt-1.5 hidden justify-end min-[1180px]:flex" />
            <div className="text-right">
              <p className="text-[clamp(46px,4.8vw,70px)] leading-[0.95] font-light tracking-[-0.045em] text-white tabular-nums" aria-label={clock.spoken}>
                {clock.time}
                {clock.period && <span className="ml-1.5 text-[0.3em] font-medium tracking-normal text-white/70">{clock.period}</span>}
              </p>
              <p className="mt-1 text-[12.5px] text-white/65">{clock.date}</p>
            </div>
          </div>
        </header>

        <div ref={row} className="mt-[clamp(14px,3.4vh,34px)] min-h-[190px]">
          {status === "success" && games.length > 0 ? (
            <Shelf label="Deine Spiele" className="items-end gap-3 px-1">
              {games.map((game) => (
                <KonsoleTile key={game.id} game={game} focused={game.id === focused?.id} onPick={() => setFocusId(game.id)} />
              ))}
            </Shelf>
          ) : status === "pending" ? (
            <div className="flex items-end gap-3 overflow-hidden">
              <ShelfSkeleton count={1} className="h-[180px] w-[120px] rounded-[14px]" />
              <ShelfSkeleton count={9} className="h-[126px] w-[84px] rounded-[14px]" />
            </div>
          ) : (
            <ShelfMessage error={error} empty={games.length === 0} onRetry={retry} />
          )}
        </div>

        {focused && (
          <div className="mt-auto flex items-end justify-between gap-6">
            <div key={focused.id} className="nova-start-hero-text min-w-0 max-w-[600px]">
              {runs && (
                <p className="mb-3 flex h-7 w-fit items-center gap-2 rounded-full border border-white/15 bg-black/35 px-3 text-[12.5px] font-semibold text-white backdrop-blur-md">
                  <RunningDot />
                  Läuft gerade
                </p>
              )}
              {logo ? (
                <img src={logo} alt={focused.name} className="max-h-[clamp(70px,14vh,130px)] max-w-[min(440px,100%)] object-contain object-left drop-shadow-[0_8px_30px_rgb(0_0_0/0.6)]" />
              ) : (
                <h2 className="line-clamp-2 text-[clamp(30px,3.6vw,52px)] leading-[1.02] font-bold tracking-[-0.025em] text-white drop-shadow-[0_6px_30px_rgb(0_0_0/0.5)]">{focused.name}</h2>
              )}
              <p className="mt-3 text-[13.5px] text-white/72">{gameFacts(focused, clock.now)}</p>
              <div className="mt-5 flex items-center gap-3">
                <button type="button" onClick={() => actions.launch(focused)} className="nova-start-play flex h-12 items-center gap-2.5 rounded-full bg-white px-8 text-[15px] font-semibold text-black">
                  {launching ? <span aria-hidden className="nova-start-spinner size-4 rounded-full border-2 border-black/20 border-t-black" /> : runs ? <AppWindow size={17} aria-hidden /> : <Play size={17} className="fill-black" aria-hidden />}
                  {launching ? "Startet …" : actions.alreadyRunning === focused.id ? "Läuft bereits" : runs ? "Zum Spiel" : focused.ready ? "Spielen" : "Aktualisieren und spielen"}
                </button>
                <button
                  type="button"
                  aria-pressed={focused.favourite}
                  aria-label={focused.favourite ? "Aus Favoriten entfernen" : "Zu Favoriten"}
                  title={focused.favourite ? "Aus Favoriten entfernen" : "Zu Favoriten"}
                  onClick={() => actions.toggleFavourite(focused)}
                  className="flex size-12 items-center justify-center rounded-full border border-white/20 bg-white/10 text-white backdrop-blur-md transition-colors hover:bg-white/20"
                >
                  <Star size={18} className={cn(focused.favourite && "fill-amber-300 text-amber-300")} aria-hidden />
                </button>
                <button
                  type="button"
                  aria-haspopup="menu"
                  aria-label={`Mehr zu ${focused.name}`}
                  onClick={(event) => {
                    const box = event.currentTarget.getBoundingClientRect();
                    actions.openMenu(focused, { x: box.left, y: box.top - 110 }, event.currentTarget);
                  }}
                  className="flex size-12 items-center justify-center rounded-full border border-white/20 bg-white/10 text-white backdrop-blur-md transition-colors hover:bg-white/20"
                >
                  <Ellipsis size={18} aria-hidden />
                </button>
              </div>
            </div>
            <p aria-hidden className="hidden shrink-0 items-center gap-2 text-[11.5px] text-white/50 min-[1100px]:flex">
              <kbd className="rounded-[6px] border border-white/20 bg-white/10 px-1.5 py-0.5 font-sans text-white/80">←</kbd>
              <kbd className="rounded-[6px] border border-white/20 bg-white/10 px-1.5 py-0.5 font-sans text-white/80">→</kbd>
              wählen
              <kbd className="ml-2 rounded-[6px] border border-white/20 bg-white/10 px-1.5 py-0.5 font-sans text-white/80">Enter</kbd>
              {runs ? "zum Spiel" : "spielen"}
            </p>
          </div>
        )}
      </div>
    </section>
  );
}

/** The room for a game without pictures: its own colors as light, its icon large at the right. */
function GeneratedRoom({ game }: { game: LibraryGame }) {
  const colors = artColors(game.name);
  return (
    <div className="nova-start-fade-in absolute inset-0">
      <div className="absolute inset-0 opacity-60" style={{ background: `radial-gradient(55% 75% at 76% 32%, ${colors.from}, transparent 72%), radial-gradient(50% 60% at 18% 100%, ${colors.to}, transparent 70%)` }} />
      {game.icon && (
        <>
          <img src={game.icon} alt="" className="absolute right-[10%] bottom-[14%] size-[clamp(84px,14vh,124px)] scale-[2.2] opacity-45 blur-3xl" />
          <img src={game.icon} alt="" className="absolute right-[10%] bottom-[14%] size-[clamp(84px,14vh,124px)] rotate-[-6deg] object-contain drop-shadow-[0_30px_50px_rgb(0_0_0/0.55)]" />
        </>
      )}
    </div>
  );
}

function keyboardFocus(element: HTMLElement): boolean {
  try {
    return element.matches(":focus-visible");
  } catch {
    return false;
  }
}

/** A cover in the console row: small, or large with a white frame when it has the focus. */
function KonsoleTile({ game, focused, onPick }: { game: LibraryGame; focused: boolean; onPick: () => void }) {
  const actions = useStartActions();
  const runs = actions.running.has(game.id);
  return (
    <button
      type="button"
      {...gameButtonProps(game, actions)}
      aria-current={focused}
      aria-label={`${game.name}${game.favourite ? " (Favorit)" : ""}${runs ? ", läuft" : ""}${focused ? `, gewählt: Enter ${runs ? "holt es nach vorn" : "spielt"}` : ""}`}
      // Keyboard focus picks the game; a mouse press only focuses, its click picks.
      onFocus={(event) => keyboardFocus(event.currentTarget) && onPick()}
      onClick={() => (focused ? actions.launch(game) : onPick())}
      onDoubleClick={() => actions.launch(game)}
      className={cn("nova-start-tile relative shrink-0 overflow-hidden [container-type:inline-size]", focused ? "h-[180px] w-[120px]" : "h-[126px] w-[84px]")}
    >
      <GameArtwork game={game} plain={!focused} />
      <GameBadges game={game} compact={!focused} />
      <LaunchVeil game={game} compact={!focused} />
    </button>
  );
}
