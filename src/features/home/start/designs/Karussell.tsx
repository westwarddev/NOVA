import { ChevronLeft, ChevronRight } from "lucide-react";
import { type CSSProperties, useRef, useState } from "react";
import { cn } from "@/lib/cn";
import type { LibraryGame } from "../api";
import { gameButtonLabel, gameButtonProps, useStartActions } from "../actions";
import { gameFacts, step } from "../model";
import { Crossfade, GameArtwork, GameBadges, Glance, LaunchVeil, RunningDot, ShelfMessage, ShelfSkeleton, useRowKeys, useStartClock } from "../parts";
import type { DesignProps } from "./types";

/** Where a cover stands in the fan, `offset` places from the one in front (in cover widths). The front one lies in the screen itself, so its picture and words stay sharp. */
export function flowPlace(offset: number): { x: number; z: number; turn: number; opacity: number } {
  const distance = Math.abs(offset);
  const side = Math.sign(offset);
  if (distance === 0) return { x: 0, z: 0, turn: 0, opacity: 1 };
  return { x: side * (0.92 + (distance - 1) * 0.4), z: -150 - distance * 60, turn: -side * 48, opacity: distance <= 3 ? 1 : distance === 4 ? 0.4 : 0 };
}

/** Fewer games than this stay in a line; more go round, the oldest at the left of the front one. */
const ROUND_FROM = 8;

/** Places from the front game, the short way round when the fan goes round. */
export function flowOffset(index: number, active: number, count: number): number {
  const straight = index - active;
  if (count < ROUND_FROM) return straight;
  const ahead = ((straight % count) + count) % count;
  return ahead > count / 2 ? ahead - count : ahead;
}

/**
 * Karussell: the covers in a fan like a record shelf, one in front, its name right below. Fan
 * and name stand together in the middle of the room under the time, however tall the window.
 * The front game's colors are the light. Wheel, arrows or a click turn the fan; a click on
 * the front cover starts it.
 */
export function Karussell({ games, status, error, retry }: DesignProps) {
  const clock = useStartClock();
  const { running } = useStartActions();
  // The front game by id: when the shelf reorders (a start moves its game to the front of the
  // list), the same game stays in front instead of the fan turning on its own.
  const [activeId, setActiveId] = useState<string | null>(null);
  const area = useRef<HTMLDivElement>(null);
  const lastTurn = useRef(0);
  const active = Math.max(0, games.findIndex((g) => g.id === activeId));
  const current: LibraryGame | null = games[active] ?? null;

  const runs = current !== null && running.has(current.id);

  const round = games.length >= ROUND_FROM;
  const turn = (delta: number, focus = false) => {
    if (games.length === 0) return;
    const next = round && Math.abs(delta) === 1 ? (active + delta + games.length) % games.length : step(active, delta, games.length);
    setActiveId(games[next]!.id);
    if (focus) requestAnimationFrame(() => area.current?.querySelector<HTMLElement>(`[data-flow="${next}"] [data-game]`)?.focus({ preventScroll: true }));
  };

  useRowKeys((delta) => turn(delta, true));

  const onWheel = (event: React.WheelEvent) => {
    const now = performance.now();
    const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
    if (Math.abs(delta) < 4 || now - lastTurn.current < 140) return;
    lastTurn.current = now;
    turn(delta > 0 ? 1 : -1);
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
      event.preventDefault();
      turn(event.key === "ArrowRight" ? 1 : -1, true);
    } else if (event.key === "Home" || event.key === "End") {
      event.preventDefault();
      turn(event.key === "Home" ? -games.length : games.length, true);
    }
  };

  return (
    <section aria-label="Start" className="nova-start-karussell relative h-full overflow-hidden rounded-[30px] border border-white/[0.08] bg-[#06080c] shadow-[0_30px_80px_-30px_rgb(0_0_0/0.8)]">
      <div aria-hidden className="absolute inset-0">
        <div className="absolute inset-0" style={{ background: "radial-gradient(60% 50% at 50% 58%, var(--nova-accent-glow), transparent 75%)" }} />
        <Crossfade src={current?.cover ?? null} imageClassName="scale-[1.5] blur-[90px] saturate-[1.6] opacity-60" />
        <div className="absolute inset-0 bg-[linear-gradient(180deg,rgb(6_8_12/0.35)_0%,rgb(6_8_12/0.2)_45%,rgb(6_8_12/0.75)_100%)]" />
        {/* The floor the covers stand on. */}
        <div className="absolute inset-x-0 bottom-0 h-[30%] bg-[linear-gradient(180deg,transparent,rgb(0_0_0/0.5))]" />
      </div>

      <div className="relative z-10 flex h-full flex-col items-center">
        <header className="nova-start-rise mt-[clamp(12px,3.6vh,44px)] flex flex-col items-center text-center">
          <h1 className="text-[clamp(14px,1.25vw,17px)] font-medium text-white/80">{clock.greeting}</h1>
          <p className="mt-1 text-[clamp(64px,8.4vw,124px)] leading-[0.92] font-extralight tracking-[-0.05em] text-white tabular-nums" aria-label={clock.spoken}>
            {clock.time}
            {clock.period && <span className="ml-2 text-[0.22em] font-medium tracking-normal text-white/70">{clock.period}</span>}
          </p>
          <div className="mt-2 flex flex-wrap items-center justify-center gap-x-4 gap-y-2">
            <span className="text-[13px] text-white/65">{clock.date}</span>
            <Glance now={clock.now} variant="chips" />
          </div>
        </header>

        {status === "success" && games.length > 0 ? (
          // The covers as large as the room allows: their height, reflection and the name fit in it.
          <div
            ref={area}
            role="group"
            aria-label="Deine Spiele"
            aria-roledescription="Karussell"
            onWheel={onWheel}
            onKeyDown={onKeyDown}
            className="my-[clamp(6px,1.8vh,24px)] flex min-h-[240px] w-full flex-1 flex-col items-center justify-center [container-type:size]"
            style={{ "--cw": "min(16vw, 320px, (100cqh - 72px) / 1.75)" } as CSSProperties}
          >
            <div className="nova-start-carousel relative h-[calc(var(--cw)*1.5)] w-full shrink-0">
              {games.map((game, index) => {
                const offset = flowOffset(index, active, games.length);
                const place = flowPlace(offset);
                if (place.opacity === 0) return null;
                return (
                  <div
                    key={game.id}
                    data-flow={index}
                    data-active={offset === 0 || undefined}
                    className="nova-start-flow"
                    style={{
                      width: "var(--cw)",
                      transform: `translateX(calc(-50% + var(--cw) * ${place.x})) translateZ(${place.z}px) rotateY(${place.turn}deg)`,
                      zIndex: 100 - Math.abs(offset),
                      opacity: place.opacity,
                      filter: offset === 0 ? undefined : `brightness(${Math.max(0.45, 0.85 - Math.abs(offset) * 0.1)})`,
                    }}
                  >
                    <FlowTile game={game} front={offset === 0} onBringForward={() => setActiveId(game.id)} />
                  </div>
                );
              })}
              {/* At an end its button is gone: the cover in front takes the focus (turn). */}
              {games.length > 1 && (
                <>
                  <button type="button" aria-label="Vorheriges Spiel" disabled={!round && active === 0} onClick={() => turn(-1, !round && active <= 1)} className="absolute top-1/2 left-[clamp(12px,2.4vw,36px)] z-[200] -translate-y-1/2 flex size-11 items-center justify-center rounded-full border border-white/15 bg-black/30 text-white backdrop-blur-md transition-opacity hover:bg-white/15 disabled:opacity-0">
                    <ChevronLeft size={20} aria-hidden />
                  </button>
                  <button type="button" aria-label="Nächstes Spiel" disabled={!round && active >= games.length - 1} onClick={() => turn(1, !round && active >= games.length - 2)} className="absolute top-1/2 right-[clamp(12px,2.4vw,36px)] z-[200] -translate-y-1/2 flex size-11 items-center justify-center rounded-full border border-white/15 bg-black/30 text-white backdrop-blur-md transition-opacity hover:bg-white/15 disabled:opacity-0">
                    <ChevronRight size={20} aria-hidden />
                  </button>
                </>
              )}
            </div>
            {current && (
              <div key={current.id} className="nova-start-fade-in relative z-[210] mt-[calc(var(--cw)*0.2)] max-w-[80%] shrink-0 text-center">
                <p className="truncate text-[clamp(17px,1.6vw,24px)] leading-tight font-semibold text-white drop-shadow-[0_2px_12px_rgb(0_0_0/0.8)]">{current.name}</p>
                <p className="mt-1 flex items-center justify-center gap-2 text-[12.5px] text-white/65 drop-shadow-[0_1px_8px_rgb(0_0_0/0.8)]">
                  {runs && <RunningDot />}
                  {gameFacts(current, clock.now, runs)}
                </p>
              </div>
            )}
          </div>
        ) : status === "pending" ? (
          <div className="flex flex-1 items-center gap-6">
            <ShelfSkeleton count={1} className="h-[150px] w-[100px] rounded-[14px] opacity-60" />
            <ShelfSkeleton count={1} className="h-[240px] w-[160px] rounded-[14px]" />
            <ShelfSkeleton count={1} className="h-[150px] w-[100px] rounded-[14px] opacity-60" />
          </div>
        ) : (
          <div className="flex flex-1 items-center">
            <ShelfMessage error={error} empty={games.length === 0} onRetry={retry} />
          </div>
        )}
      </div>
    </section>
  );
}

/** A cover in the fan: the front one starts its game, any other comes to the front. */
function FlowTile({ game, front, onBringForward }: { game: LibraryGame; front: boolean; onBringForward: () => void }) {
  const actions = useStartActions();
  return (
    <button
      type="button"
      {...gameButtonProps(game, actions)}
      tabIndex={front ? 0 : -1}
      aria-label={front ? gameButtonLabel(game, actions.running.has(game.id)) : `${game.name} in die Mitte holen`}
      onClick={() => (front ? actions.launch(game) : onBringForward())}
      className={cn("nova-start-tile relative block aspect-[2/3] w-full overflow-hidden [container-type:inline-size]")}
    >
      <GameArtwork game={game} />
      <GameBadges game={game} />
      <LaunchVeil game={game} />
    </button>
  );
}
