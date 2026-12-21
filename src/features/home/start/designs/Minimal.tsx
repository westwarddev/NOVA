import { useStartActions } from "../actions";
import { lastPlayedLabel } from "../model";
import { GameTile, Glance, RunningDot, Shelf, ShelfMessage, ShelfSkeleton, useStartClock } from "../parts";
import type { DesignProps } from "./types";

/** Minimal: greeting and time at the left, lots of quiet, a compact row of games at the foot. */
export function Minimal({ games, total, status, error, retry }: DesignProps) {
  const clock = useStartClock();
  const { running } = useStartActions();
  const width = "w-[clamp(92px,8.2vw,124px)]";
  return (
    <section aria-label="Start" className="nova-start-minimal relative flex h-full flex-col px-[clamp(20px,3.6vw,60px)] pb-[clamp(12px,2.6vh,30px)]">
      <header className="nova-start-rise mt-[clamp(8px,8vh,110px)]">
        <h1 className="text-[clamp(16px,1.45vw,20px)] font-normal text-fg-muted">{clock.greeting}</h1>
        <p className="mt-1 -ml-[0.04em] text-[clamp(96px,11.6vw,172px)] leading-[0.88] font-thin tracking-[-0.06em] text-fg tabular-nums" aria-label={clock.spoken}>
          {clock.time}
          {clock.period && <span className="ml-3 text-[0.16em] font-normal tracking-normal text-fg-muted">{clock.period}</span>}
        </p>
        <div className="mt-5 flex flex-wrap items-center gap-x-6 gap-y-2">
          <span className="text-[14px] font-medium text-fg">{clock.date}</span>
          <Glance now={clock.now} variant="plain" />
        </div>
      </header>

      <div className="mt-auto">
        <div className="mb-4 flex items-baseline justify-between border-t border-line pt-4">
          <h2 className="text-[11px] font-semibold tracking-[0.18em] text-fg-subtle uppercase">Zuletzt gespielt</h2>
          {status === "success" && total > 0 && <span className="text-[12px] text-fg-subtle tabular-nums">{total === 1 ? "1 Spiel" : `${total} Spiele`}</span>}
        </div>
        {status === "success" && games.length > 0 ? (
          <Shelf label="Deine Spiele" className="gap-[clamp(14px,1.4vw,22px)]">
            {games.map((game) => (
              <div key={game.id} className={`nova-start-item shrink-0 ${width}`}>
                <GameTile game={game} className="aspect-[2/3] w-full" plain />
                <p className="nova-start-name mt-2.5 truncate text-[12.5px] font-medium text-fg-muted transition-colors">{game.name}</p>
                {running.has(game.id) ? (
                  <p className="flex items-center gap-1.5 text-[11px] font-medium text-success">
                    <RunningDot className="size-1.5" />
                    Läuft gerade
                  </p>
                ) : (
                  <p className="truncate text-[11px] text-fg-subtle">{lastPlayedLabel(game.lastPlayed, clock.now) ?? "Neu"}</p>
                )}
              </div>
            ))}
          </Shelf>
        ) : status === "pending" ? (
          <div className="flex gap-5 overflow-hidden">
            <ShelfSkeleton count={9} className={`${width} aspect-[2/3] rounded-[12px]`} />
          </div>
        ) : (
          <ShelfMessage error={error} empty={games.length === 0} onRetry={retry} tone="plain" />
        )}
      </div>
    </section>
  );
}
