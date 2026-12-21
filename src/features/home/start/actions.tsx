import { useQueryClient } from "@tanstack/react-query";
import { AppWindow, Play, Star, StarOff } from "lucide-react";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { notifyError } from "@/features/notifications/store";
import { GAMES_KEY, launchGame, type LibraryGame, RUNNING_KEY, useFavourite } from "./api";
import { SOURCE_LABELS } from "./model";

/** How long a tile shows that its game is starting (the launcher takes a moment). */
export const LAUNCH_SHOWN_MS = 3600;
/** How long a tile says that its game runs already. */
export const NOTICE_SHOWN_MS = 2400;

export interface StartActions {
  /** The game whose start is under way, for its tile's animation. */
  launching: string | null;
  /** The games that run right now. */
  running: ReadonlySet<string>;
  /** A game a click found running, without a window to bring up: its tile says so for a moment. */
  alreadyRunning: string | null;
  /** Starts a game, or brings it to the front when it runs. */
  launch: (game: LibraryGame) => void;
  toggleFavourite: (game: LibraryGame) => void;
  /** Opens the small menu (Spielen, Favorit) at a point, e.g. on right-click. */
  openMenu: (game: LibraryGame, at: { x: number; y: number }, origin?: HTMLElement | null) => void;
}

const StartActionsContext = createContext<StartActions | null>(null);

export function useStartActions(): StartActions {
  const actions = useContext(StartActionsContext);
  if (!actions) throw new Error("useStartActions needs a StartActionsProvider");
  return actions;
}

interface MenuState {
  game: LibraryGame;
  x: number;
  y: number;
  origin: HTMLElement | null;
}

/** Starting games, favourites and the right-click menu for every Start design. */
export function StartActionsProvider({ running, children }: { running: ReadonlySet<string>; children: ReactNode }) {
  const client = useQueryClient();
  const favourite = useFavourite();
  const [launching, setLaunching] = useState<string | null>(null);
  const [alreadyRunning, setAlreadyRunning] = useState<string | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);
  /** What a screen reader hears: "„Fortnite“ startet …". */
  const [spoken, setSpoken] = useState("");
  const timers = useRef<number[]>([]);
  /** Games clicked and still on their way to NOVA or just starting: another click on one does nothing. */
  const asked = useRef(new Set<string>());

  useEffect(() => () => timers.current.forEach((timer) => window.clearTimeout(timer)), []);

  const launch = useCallback(
    (game: LibraryGame) => {
      if (asked.current.has(game.id)) return;
      asked.current.add(game.id);
      const starts = () => {
        setLaunching(game.id);
        setSpoken(`„${game.name}“ startet …`);
      };
      // A running game comes to the front: no start to show.
      const wasRunning = running.has(game.id);
      if (!wasRunning) starts();
      const done = () => asked.current.delete(game.id);
      launchGame(game.id).then(
        (outcome) => {
          if (outcome === "focused" || outcome === "running") {
            done();
            setLaunching((now) => (now === game.id ? null : now));
            client.setQueryData<string[]>(RUNNING_KEY, (ids) => (ids?.includes(game.id) ? ids : [...(ids ?? []), game.id]));
            setSpoken(outcome === "focused" ? `„${game.name}“ ist jetzt vorn.` : `„${game.name}“ läuft bereits.`);
            if (outcome === "running") {
              setAlreadyRunning(game.id);
              timers.current.push(window.setTimeout(() => setAlreadyRunning((now) => (now === game.id ? null : now)), NOTICE_SHOWN_MS));
            }
            return;
          }
          // It had ended meanwhile, so it starts after all.
          if (wasRunning) starts();
          // Looked at once the launcher had its moment; the regular look follows anyway.
          timers.current.push(window.setTimeout(() => void client.invalidateQueries({ queryKey: RUNNING_KEY }), LAUNCH_SHOWN_MS));
          // Stale at once (no reload yet), so a Start screen opened later reads the new order
          // even when this one is gone before the reload below.
          void client.invalidateQueries({ queryKey: GAMES_KEY, refetchType: "none" });
          timers.current.push(
            window.setTimeout(() => {
              done();
              setLaunching((now) => (now === game.id ? null : now));
            }, LAUNCH_SHOWN_MS),
          );
          // "Played last" changes with the start: the shelf reorders once the animation is over.
          timers.current.push(window.setTimeout(() => void client.invalidateQueries({ queryKey: GAMES_KEY }), LAUNCH_SHOWN_MS + 400));
        },
        (error: unknown) => {
          done();
          setSpoken("");
          setLaunching((now) => (now === game.id ? null : now));
          notifyError(`„${game.name}“ ließ sich nicht starten`, error);
        },
      );
    },
    [client, running],
  );

  const toggleFavourite = useCallback(
    (game: LibraryGame) => {
      favourite.mutate(
        { id: game.id, on: !game.favourite },
        { onError: (error) => notifyError(game.favourite ? "Favorit ließ sich nicht entfernen" : "Favorit ließ sich nicht merken", error) },
      );
    },
    [favourite],
  );

  const openMenu = useCallback((game: LibraryGame, at: { x: number; y: number }, origin?: HTMLElement | null) => {
    // A second click on the button that opened it closes it again.
    setMenu((now) => (now && isMenuButton(now.origin) && now.origin === origin ? null : { game, ...at, origin: origin ?? null }));
  }, []);
  // Stable: the menu's setup (first item focused) must not run again when a start ends meanwhile.
  const closeMenu = useCallback(() => setMenu(null), []);

  const value = useMemo(() => ({ launching, running, alreadyRunning, launch, toggleFavourite, openMenu }), [launching, running, alreadyRunning, launch, toggleFavourite, openMenu]);

  return (
    <StartActionsContext.Provider value={value}>
      {children}
      {/* Always there, so a screen reader notices its text change. */}
      <p aria-live="polite" className="sr-only">
        {spoken}
      </p>
      {menu && <GameMenu menu={menu} running={running.has(menu.game.id)} onClose={closeMenu} onLaunch={launch} onFavourite={toggleFavourite} />}
    </StartActionsContext.Provider>
  );
}

/** What a game's button is called: what a click on it does. */
export function gameButtonLabel(game: LibraryGame, running: boolean): string {
  const favourite = game.favourite ? " (Favorit)" : "";
  return running ? `${game.name} läuft, nach vorn holen${favourite}` : `${game.name} spielen${favourite}`;
}

/** Props for a game's own button: click starts, right-click and the menu key open the menu. */
export function gameButtonProps(game: LibraryGame, actions: StartActions) {
  return {
    "data-game": game.id,
    "data-launching": actions.launching === game.id ? "" : undefined,
    "data-running": actions.running.has(game.id) ? "" : undefined,
    onContextMenu: (event: React.MouseEvent<HTMLElement>) => {
      event.preventDefault();
      actions.openMenu(game, { x: event.clientX, y: event.clientY }, event.currentTarget);
    },
    onKeyDown: (event: React.KeyboardEvent<HTMLElement>) => {
      if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
        event.preventDefault();
        const box = event.currentTarget.getBoundingClientRect();
        actions.openMenu(game, { x: box.left + box.width / 2, y: box.top + box.height / 2 }, event.currentTarget);
      }
    },
  };
}

/** A button that opens the menu and nothing else (not a game's own tile). */
function isMenuButton(element: HTMLElement | null): boolean {
  return element?.getAttribute("aria-haspopup") === "menu";
}

function GameMenu({ menu, running, onClose, onLaunch, onFavourite }: { menu: MenuState; running: boolean; onClose: () => void; onLaunch: (game: LibraryGame) => void; onFavourite: (game: LibraryGame) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState({ left: menu.x, top: menu.y });
  const { game } = menu;

  const close = useCallback(() => {
    onClose();
    menu.origin?.focus?.({ preventScroll: true });
  }, [menu.origin, onClose]);

  // Inside the window, also next to its right and bottom edges.
  useLayoutEffect(() => {
    const box = ref.current?.getBoundingClientRect();
    if (!box) return;
    setPlace({ left: Math.max(8, Math.min(menu.x, window.innerWidth - box.width - 8)), top: Math.max(8, Math.min(menu.y, window.innerHeight - box.height - 8)) });
  }, [menu.x, menu.y]);

  useEffect(() => {
    ref.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus({ preventScroll: true });
    const onPointer = (event: PointerEvent) => {
      const target = event.target as Node;
      // Its own button is left alone: its click closes the menu (see openMenu).
      if (ref.current?.contains(target) || (isMenuButton(menu.origin) && menu.origin?.contains(target))) return;
      onClose();
    };
    const onBlur = () => onClose();
    window.addEventListener("pointerdown", onPointer, true);
    window.addEventListener("blur", onBlur);
    window.addEventListener("resize", onBlur);
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("resize", onBlur);
    };
  }, [menu.origin, onClose]);

  const onKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    const items = [...(ref.current?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
    const index = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      items[(index + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
    } else if (event.key === "Escape" || event.key === "Tab") {
      event.preventDefault();
      close();
    }
  };

  const item = "flex w-full items-center gap-2.5 rounded-[11px] px-3 py-2 text-left text-[13px] text-fg outline-none transition-colors hover:bg-white/[0.08] focus-visible:bg-white/[0.08]";
  return createPortal(
    <div
      ref={ref}
      role="menu"
      aria-label={game.name}
      onKeyDown={onKeyDown}
      onContextMenu={(event) => event.preventDefault()}
      className="nova-start-menu glass-strong fixed z-[60] w-60 rounded-[16px] p-1.5"
      style={place}
    >
      <p className="truncate px-3 pt-1.5 pb-1 text-[11.5px] font-medium text-fg-subtle">
        {game.name} · {SOURCE_LABELS[game.source]}
      </p>
      <button
        type="button"
        role="menuitem"
        className={item}
        onClick={() => {
          close();
          onLaunch(game);
        }}
      >
        {running ? <AppWindow size={15} className="text-accent-text" aria-hidden /> : <Play size={15} className="text-accent-text" aria-hidden />}
        {running ? "Zum Spiel" : "Spielen"}
      </button>
      <button
        type="button"
        role="menuitem"
        className={item}
        onClick={() => {
          close();
          onFavourite(game);
        }}
      >
        {game.favourite ? <StarOff size={15} className="text-fg-muted" aria-hidden /> : <Star size={15} className="text-amber-300" aria-hidden />}
        {game.favourite ? "Aus Favoriten entfernen" : "Zu Favoriten"}
      </button>
    </div>,
    document.body,
  );
}
