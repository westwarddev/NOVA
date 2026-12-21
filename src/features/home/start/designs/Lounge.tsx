import { useGameArt } from "../api";
import { useStartActions } from "../actions";
import { gameFacts } from "../model";
import { Crossfade, GameTile, Glance, RunningDot, Shelf, ShelfMessage, ShelfSkeleton, useSettledGame, useStartClock } from "../parts";
import type { DesignProps } from "./types";

/**
 * Lounge: the time very large in the middle, the greeting above it, and the picture of the game
 * played last filling the room behind. Pointing at another cover brings its picture.
 */
export function Lounge({ games, status, error, retry }: DesignProps) {
  const clock = useStartClock();
  const { running } = useStartActions();
  const [pointed, point] = useSettledGame();
  // The caption tells about the game pointed at, else the one running or played last; the room shows the
  // picture of the game pointed at, else of the last one played that has a picture.
  const featured = (pointed && games.find((g) => g.id === pointed.id)) || games[0] || null;
  const room = (pointed && games.find((g) => g.id === pointed.id)) || games.find((g) => g.hasArt) || games.find((g) => g.cover) || featured;
  const art = useGameArt(room);
  const runs = featured !== null && running.has(featured.id);
  const hero = room?.hasArt ? (art.data?.hero ?? null) : null;
  const tile = "aspect-[2/3] w-[clamp(118px,11.2vw,172px)]";

  return (
    <section aria-label="Start" className="nova-start-lounge relative h-full overflow-hidden rounded-[30px] border border-white/[0.08] bg-[#07090d] shadow-[0_30px_80px_-30px_rgb(0_0_0/0.8)]">
      {/* The room: the game's wide picture, else its cover blown up into light. */}
      <div aria-hidden className="absolute inset-0">
        <div className="absolute inset-0" style={{ background: "radial-gradient(70% 60% at 50% 30%, var(--nova-accent-glow), transparent 70%)" }} />
        <Crossfade src={!hero ? (room?.cover ?? null) : null} imageClassName="scale-[1.35] blur-[70px] saturate-[1.4] opacity-70" />
        <Crossfade src={hero} imageClassName="object-[50%_30%]" />
        <div className="absolute inset-0 bg-[linear-gradient(180deg,rgb(5_7_11/0.62)_0%,rgb(5_7_11/0.28)_30%,rgb(5_7_11/0.38)_55%,rgb(5_7_11/0.9)_82%,rgb(5_7_11/0.97)_100%)]" />
        <div className="absolute inset-0 bg-[radial-gradient(ellipse_at_50%_35%,transparent_35%,rgb(0_0_0/0.5)_100%)]" />
      </div>

      <div className="relative z-10 flex h-full flex-col items-center">
        <header className="nova-start-rise mt-[clamp(18px,6vh,72px)] flex flex-col items-center text-center">
          <h1 className="text-[clamp(17px,1.6vw,22px)] font-medium tracking-[-0.01em] text-white/85">{clock.greeting}</h1>
          <p className="nova-start-clock mt-1 text-[clamp(92px,12.5vw,180px)] leading-[0.92] font-extralight tracking-[-0.05em] text-white tabular-nums" aria-label={clock.spoken}>
            {clock.time}
            {clock.period && <span className="ml-3 align-top text-[0.18em] font-medium tracking-normal text-white/70">{clock.period}</span>}
          </p>
          <p className="mt-2 text-[clamp(13px,1.1vw,16px)] text-white/65">{clock.date}</p>
          <Glance now={clock.now} variant="chips" className="mt-5 justify-center" />
        </header>

        <div className="mt-auto w-full pb-[clamp(16px,3.2vh,34px)]">
          <div className="mb-4 flex items-baseline gap-4 px-[clamp(20px,3vw,44px)]">
            <h2 className="flex shrink-0 items-center gap-2 text-[13px] font-semibold tracking-[0.01em] text-white/90">
              {runs && <RunningDot />}
              {runs ? "Läuft gerade" : "Weiterspielen"}
            </h2>
            {featured && (
              <p key={featured.id} className="nova-start-fade-in min-w-0 truncate text-[12.5px] text-white/60">
                <span className="font-medium text-white/85">{featured.name}</span> · {gameFacts(featured, clock.now)}
              </p>
            )}
          </div>
          {status === "success" && games.length > 0 ? (
            <Shelf label="Deine Spiele" className="gap-[clamp(12px,1.2vw,18px)] px-[clamp(20px,3vw,44px)]">
              {games.map((game) => (
                <GameTile key={game.id} game={game} className={tile} onFocusGame={point} />
              ))}
            </Shelf>
          ) : status === "pending" ? (
            <div className="flex gap-4 overflow-hidden px-[clamp(20px,3vw,44px)]">
              <ShelfSkeleton count={8} className={`${tile} rounded-[16px]`} />
            </div>
          ) : (
            <div className="px-[clamp(20px,3vw,44px)]">
              <ShelfMessage error={error} empty={games.length === 0} onRetry={retry} />
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
