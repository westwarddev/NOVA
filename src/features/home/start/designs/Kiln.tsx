import type { ReactNode } from "react";
import { useStartActions } from "../actions";
import { lastPlayedShort, playtimeLabel } from "../model";
import { GameTile, Glance, RunningDot, Shelf, ShelfMessage, ShelfSkeleton, useStartClock } from "../parts";
import type { DesignProps } from "./types";

/** Each sign as seven rows of dots, five wide (the colon one wide): the board's own letters. */
const DOTS: Record<string, readonly string[]> = {
  0: [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
  1: ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
  2: [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
  3: [".###.", "#...#", "....#", "..##.", "....#", "#...#", ".###."],
  4: ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
  5: ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
  6: ["..##.", ".#...", "#....", "####.", "#...#", "#...#", ".###."],
  7: ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
  8: [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
  9: [".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##.."],
  ":": [".", ".", "#", ".", "#", ".", "."],
};

/** The time out of glowing dots, the colon breathing; scales with its box. */
export function DotClock({ time, className }: { time: string; className?: string }) {
  const pitch = 10;
  const radius = pitch * 0.36;
  const dots: ReactNode[] = [];
  let column = 0;
  for (const sign of time) {
    const rows = DOTS[sign];
    if (!rows) continue;
    const colon = sign === ":";
    rows.forEach((row, y) => {
      [...row].forEach((cell, x) => {
        const on = cell === "#";
        dots.push(<circle key={`${column + x}-${y}`} cx={(column + x) * pitch + pitch / 2} cy={y * pitch + pitch / 2} r={radius} className={on ? (colon ? "nova-start-dot-on nova-start-dot-colon" : "nova-start-dot-on") : "nova-start-dot-off"} />);
      });
    });
    column += (rows[0]?.length ?? 0) + 1;
  }
  const width = Math.max(1, column - 1) * pitch;
  return (
    <svg viewBox={`0 0 ${width} ${7 * pitch}`} className={className} aria-hidden overflow="visible">
      {dots}
    </svg>
  );
}

/** Kiln: near-black like a kiln at night, the time in glowing dots, everything else in console letters. */
export function Kiln({ games, total, status, error, retry }: DesignProps) {
  const clock = useStartClock();
  const { running } = useStartActions();
  const day = new Intl.DateTimeFormat("de-DE", { weekday: "short", day: "2-digit", month: "2-digit", year: "numeric" }).format(clock.now).replace(",", "");
  const width = "w-[clamp(100px,9.2vw,140px)]";
  return (
    <section aria-label="Start" className="nova-start-kiln relative h-full overflow-hidden rounded-[30px] border border-white/[0.07] shadow-[0_30px_80px_-30px_rgb(0_0_0/0.85)]">
      <div className="relative z-10 flex h-full flex-col px-[clamp(20px,3.4vw,52px)] pt-[clamp(14px,2.6vh,26px)] pb-[clamp(16px,3vh,32px)]">
        <header className="flex items-center justify-between font-mono text-[11px] tracking-[0.22em] text-white/45 uppercase">
          <span className="flex items-center gap-2.5">
            <span aria-hidden className="size-1.5 rounded-full bg-accent shadow-[0_0_10px_2px_var(--nova-accent)]" />
            NOVA · Start
          </span>
          <span className="tabular-nums">
            {day} · KW {String(clock.week).padStart(2, "0")}
          </span>
        </header>

        <div className="nova-start-rise mt-[clamp(10px,5.5vh,70px)] flex flex-col items-center text-center">
          <h1 className="font-mono text-[clamp(11px,0.95vw,13px)] tracking-[0.34em] text-white/65 uppercase">{clock.greeting}</h1>
          <p className="mt-[clamp(14px,3vh,30px)]" role="img" aria-label={clock.spoken}>
            <DotClock time={clock.time} className="h-[clamp(96px,19vh,176px)] w-auto [@media(max-height:720px)]:h-[clamp(72px,15vh,176px)]" />
          </p>
          {clock.period && <p className="mt-2 font-mono text-[12px] tracking-[0.3em] text-white/60">{clock.period}</p>}
          <p className="mt-[clamp(12px,2.6vh,26px)] font-mono text-[11.5px] tracking-[0.3em] text-white/50 uppercase">{clock.date}</p>
          <Glance now={clock.now} variant="mono" className="mt-2.5 justify-center" />
        </div>

        <div className="mt-auto">
          <div className="mb-4 flex items-center gap-4 font-mono text-[11px] tracking-[0.24em] text-white/45 uppercase">
            <span>Spiele</span>
            <span aria-hidden className="h-px flex-1 bg-[linear-gradient(90deg,rgb(255_255_255/0.14),rgb(255_255_255/0.04))]" />
            {status === "success" && <span className="tabular-nums">{String(total).padStart(2, "0")}</span>}
          </div>
          {status === "success" && games.length > 0 ? (
            <Shelf label="Deine Spiele" className="gap-[clamp(12px,1.2vw,18px)]">
              {games.map((game, index) => (
                <div key={game.id} className={`nova-start-item shrink-0 ${width}`}>
                  <GameTile game={game} className="aspect-[2/3] w-full" badges={false} plain>
                    {running.has(game.id) && (
                      <span className="absolute top-2 left-2 z-[2] flex items-center gap-1.5 bg-black/70 px-1.5 py-0.5 font-mono text-[9px] tracking-[0.14em] text-white/90 uppercase">
                        <RunningDot className="size-1.5" />
                        Läuft
                      </span>
                    )}
                    {!game.ready && !running.has(game.id) && <span className="absolute bottom-2 left-2 z-[2] bg-black/70 px-1.5 py-0.5 font-mono text-[9px] tracking-[0.14em] text-white/80 uppercase">Update</span>}
                  </GameTile>
                  <p className="nova-start-caption mt-2.5 truncate font-mono text-[10.5px] tracking-[0.1em] text-white/50 uppercase transition-colors">
                    <span className="text-accent-text">{String(index + 1).padStart(2, "0")}</span>{" "}
                    {game.favourite && <span aria-hidden title="Favorit" className="mr-1.5 mb-px inline-block size-1.5 rounded-full bg-accent align-middle shadow-[0_0_8px_2px_var(--nova-accent)]" />}
                    {game.name}
                  </p>
                  <p className="truncate font-mono text-[10px] tracking-[0.12em] text-white/30 uppercase">{[running.has(game.id) ? "läuft" : (lastPlayedShort(game.lastPlayed, clock.now) ?? "neu"), playtimeLabel(game.playtime)].filter(Boolean).join(" · ")}</p>
                </div>
              ))}
            </Shelf>
          ) : status === "pending" ? (
            <div className="flex gap-4 overflow-hidden">
              <ShelfSkeleton count={9} className={`${width} aspect-[2/3] rounded-[6px]`} />
            </div>
          ) : (
            <ShelfMessage error={error} empty={games.length === 0} onRetry={retry} tone="mono" />
          )}
        </div>
      </div>
    </section>
  );
}
