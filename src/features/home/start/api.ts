import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { callNative, isDesktop } from "@/lib/native";

/** Where a game comes from; Rust's `games_library` decides. */
export type GameSource = "steam" | "epic" | "ea" | "ubisoft" | "gog" | "rockstar" | "xbox" | "roblox" | "minecraft";

/** One installed game, as `games_library` hands it out. */
export interface LibraryGame {
  /** `steam:730`, `epic:Fortnite`, `roblox`, …: what `games_launch` takes. */
  id: string;
  name: string;
  source: GameSource;
  /** Portrait cover (JPEG data URL), Steam's wide header when `wide`, or a Store game's square logo when `square`. */
  cover: string | null;
  wide: boolean;
  square: boolean;
  /** The program's icon (PNG data URL) for games without art. */
  icon: string | null;
  /** `games_art` has a hero picture or logo for it. */
  hasArt: boolean;
  /** Unix milliseconds; null: never, as far as this PC tells. */
  lastPlayed: number | null;
  /** Minutes in all, when the launcher notes it. */
  playtime: number | null;
  installed: boolean;
  /** False while the launcher still updates or downloads it. */
  ready: boolean;
  favourite: boolean;
}

/** The wide picture behind a game and its logo, both from Steam's cache. */
export interface GameArt {
  hero: string | null;
  logo: string | null;
}

export const GAMES_KEY = ["games", "library"] as const;
export const RUNNING_KEY = ["games", "running"] as const;

/** How often the Start screen looks which games run (only while it is on screen). */
export const RUNNING_EVERY_MS = 5000;

/**
 * The installed games, played last first. Read after a start, and when one comes back to NOVA
 * after a while: what was installed, updated or played elsewhere meanwhile (NOVA stays open for
 * days). Not in the middle of a start (marked as old then, see actions.tsx): it reads them itself.
 */
export function useGames() {
  return useQuery({
    queryKey: GAMES_KEY,
    queryFn: () => callNative<LibraryGame[]>("games_library"),
    staleTime: 5 * 60_000,
    refetchOnWindowFocus: (query) => !query.state.isInvalidated,
    retry: (count, error) => isDesktop() && count < 1 && !(error instanceof Error && error.message.includes("Nur im Hauptfenster")),
  });
}

const NONE: ReadonlySet<string> = new Set();

/**
 * The ids of the games that run right now. Asked every few seconds while a Start design is on
 * screen: not on other pages, not while NOVA's window is hidden, not before there are games.
 */
export function useRunningGames(enabled: boolean): ReadonlySet<string> {
  const { data } = useQuery({
    queryKey: RUNNING_KEY,
    queryFn: () => callNative<string[]>("games_running"),
    enabled,
    staleTime: 0,
    // After a failed look, less often; hidden windows don't ask at all.
    refetchInterval: (query) => (query.state.status === "error" ? RUNNING_EVERY_MS * 6 : RUNNING_EVERY_MS),
    refetchIntervalInBackground: false,
    refetchOnWindowFocus: true,
    retry: false,
  });
  return useMemo(() => (data && data.length > 0 ? new Set(data) : NONE), [data]);
}

/** A game's hero picture and logo, once it is in focus (kept for the session). */
export function useGameArt(game: LibraryGame | null | undefined) {
  return useQuery({
    queryKey: ["games", "art", game?.id],
    queryFn: () => callNative<GameArt>("games_art", { id: game!.id }),
    enabled: Boolean(game?.hasArt),
    // The picture before stays until the next one is there: no flash of nothing in between.
    placeholderData: (previous) => previous,
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 30 * 60_000,
    retry: false,
  });
}

/** Marks a game as a favourite or not; the shelf shows it at once. */
export function useFavourite() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ id, on }: { id: string; on: boolean }) => callNative<string[]>("games_favourite", { id, on }),
    onMutate: async ({ id, on }) => {
      // Right after a start the library is read again, or is to be (marked as old): what is set
      // below ends both, so it is made good in onSettled.
      const state = client.getQueryState(GAMES_KEY);
      const reload = state?.fetchStatus === "fetching" ? "active" : state?.isInvalidated ? "none" : null;
      await client.cancelQueries({ queryKey: GAMES_KEY });
      const before = client.getQueryData<LibraryGame[]>(GAMES_KEY);
      client.setQueryData<LibraryGame[]>(GAMES_KEY, (games) => games?.map((game) => (game.id === id ? { ...game, favourite: on } : game)));
      return { before, reload } as const;
    },
    onError: (_error, _vars, context) => {
      if (context?.before) client.setQueryData(GAMES_KEY, context.before);
    },
    onSuccess: (favourites) => {
      const set = new Set(favourites);
      client.setQueryData<LibraryGame[]>(GAMES_KEY, (games) => games?.map((game) => ({ ...game, favourite: set.has(game.id) })));
    },
    onSettled: (_favourites, _error, _vars, context) => {
      if (context?.reload) void client.invalidateQueries({ queryKey: GAMES_KEY, refetchType: context.reload });
    },
  });
}

/** What a click on a game did: it starts, its window came to the front, or it runs without one to show. */
export type LaunchOutcome = "started" | "focused" | "running";

/** Starts a game, or brings it to the front when it runs already (NOVA looks again itself). */
export function launchGame(id: string): Promise<LaunchOutcome> {
  return callNative<LaunchOutcome>("games_launch", { id });
}
