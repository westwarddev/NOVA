import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef } from "react";
import { GAMES_KEY, useGames, useRunningGames } from "./api";
import { StartActionsProvider } from "./actions";
import { Karussell } from "./designs/Karussell";
import { Kiln } from "./designs/Kiln";
import { Konsole } from "./designs/Konsole";
import { Lounge } from "./designs/Lounge";
import { Minimal } from "./designs/Minimal";
import type { DesignProps } from "./designs/types";
import { shelf, type StartDesignId } from "./model";
import "./start.css";

/** How many games each design shows (the row scrolls past what fits). */
const SHELF_SIZE: Record<Exclude<StartDesignId, "overview">, number> = { lounge: 16, konsole: 16, minimal: 16, kiln: 16, karussell: 15 };

const DESIGNS: Record<Exclude<StartDesignId, "overview">, (props: DesignProps) => React.ReactNode> = { lounge: Lounge, konsole: Konsole, minimal: Minimal, kiln: Kiln, karussell: Karussell };

/** NOVA's Start screen: greeting, time and the games to start right away, in the chosen design. */
export function StartScreen({ design }: { design: Exclude<StartDesignId, "overview"> }) {
  const query = useGames();
  const all = query.data;
  const running = useRunningGames(Boolean(all?.length));
  const games = useMemo(() => shelf(all ?? [], SHELF_SIZE[design], running), [all, design, running]);
  const ready = useMemo(() => (all ?? []).filter((game) => game.ready).length, [all]);
  // Read once, the games keep standing there even when a later look fails.
  const status = all ? "success" : query.status;
  // A game started elsewhere stands first, perhaps without its picture (NOVA reads those of the
  // games played last, of favourites and of what runs): read once more then, once for each game.
  const client = useQueryClient();
  const pictured = useRef(new Set<string>());
  const bare = games.find((game) => running.has(game.id) && !game.cover && !game.icon)?.id;
  useEffect(() => {
    if (!bare || pictured.current.has(bare)) return;
    pictured.current.add(bare);
    void client.invalidateQueries({ queryKey: GAMES_KEY });
  }, [bare, client]);
  const Design = DESIGNS[design];
  return (
    <StartActionsProvider running={running}>
      <div key={design} className="nova-start-fade-in h-full">
        <Design games={games} total={all?.length ?? 0} ready={ready} status={status} error={all ? null : query.error} retry={() => void query.refetch()} />
      </div>
    </StartActionsProvider>
  );
}
