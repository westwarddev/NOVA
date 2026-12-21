import { useQuery } from "@tanstack/react-query";
import { Check, Gamepad2, Pencil, Play, Plus, Rocket, X } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { useDockApps } from "../../context";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { TileButton } from "../extra";
import "./applaunch-gamelaunch.css";

// Two launchers: App-Favoriten (apps you pick, started with one click; dock_apps / dock_launch)
// and Spiele-Schnellstart (your last played Steam games; dock_steam_library / dock_steam_play).
// A picture (`preview`) shows sample data and calls nothing.

const SECOND = 1000;
const MINUTE = 60 * SECOND;
const DAY = 24 * 60 * MINUTE;

const MOST_FAVOURITES = 8;

const errorText = (error: unknown, fallback: string) => (error instanceof Error && error.message ? error.message : typeof error === "string" && error ? error : fallback);
const hueOf = (name: string) => [...name].reduce((h, ch) => (h * 31 + ch.charCodeAt(0)) % 360, 17);
const firstLetter = (name: string) => [...name.trim()][0]?.toUpperCase() ?? "?";

// ===========================================================================
// App-Favoriten
// ===========================================================================

/** What `dock_apps` answers (one app on the dock: pinned or open). */
interface NativeApp {
  id: string;
  name: string;
  icon: string | null;
  running: boolean;
  active: boolean;
  pinned: boolean;
}

interface AppItem {
  id: string;
  name: string;
  icon: string | ReactNode | null;
  running: boolean;
}

interface AppConfig {
  /** The favourites' ids, in their order. */
  ids: string[];
}

const idsOf = (config: AppConfig): string[] => (Array.isArray(config.ids) ? config.ids.filter((id): id is string => typeof id === "string").slice(0, MOST_FAVOURITES) : []);

/** The dock's apps: the real list (refreshed every 15 s), or the sample ones for a picture. */
function useApps(preview: boolean): AppItem[] | null {
  const sample = useDockApps();
  const query = useQuery({
    queryKey: ["dock", "applaunch-apps"],
    queryFn: () => callNative<NativeApp[]>("dock_apps"),
    enabled: !preview && isDesktop(),
    staleTime: 10 * SECOND,
    refetchInterval: 15 * SECOND,
    retry: false,
  });
  if (preview) return sample.map((a) => ({ id: a.id, name: a.name, icon: a.icon, running: a.running }));
  if (!query.data) return null;
  return query.data.map((a) => ({ id: a.id, name: a.name, icon: a.icon, running: a.running }));
}

/** The favourites as they are drawn: the picked ones that exist (a picture: the first four sample apps). */
function useFavourites({ preview, config }: DockWidgetProps<AppConfig>) {
  const apps = useApps(preview);
  const ids = idsOf(config);
  const list = apps ?? [];
  const mine = ids.map((id) => list.find((a) => a.id === id)).filter((a): a is AppItem => a !== undefined);
  const favourites = preview && ids.length === 0 ? list.slice(0, 4) : mine;
  return { apps, ids, favourites };
}

function launch(app: AppItem, preview: boolean): Promise<void> {
  if (preview || !isDesktop()) return Promise.resolve();
  return callNative<void>("dock_launch", { id: app.id });
}

function AppIcon({ app }: { app: AppItem }) {
  const { icon } = app;
  if (typeof icon === "string" && icon) return <img className="pk-applaunch-gamelaunch-img" src={icon} alt="" draggable={false} />;
  if (icon !== null && icon !== undefined && typeof icon !== "string" && icon !== false) return <span className="pk-applaunch-gamelaunch-node">{icon}</span>;
  return (
    <span className="pk-applaunch-gamelaunch-mono" style={{ "--h": hueOf(app.name) } as CSSProperties}>
      {firstLetter(app.name)}
    </span>
  );
}

function AppsTile(props: DockWidgetProps<AppConfig>) {
  const { preview, size } = props;
  const { favourites } = useFavourites(props);
  const room = size === "l" ? 3 : size === "m" ? 2 : 0;
  if (room > 0 && favourites.length > 0) {
    return (
      <TileBox className="pk-applaunch-gamelaunch-row">
        {favourites.slice(0, room).map((app) => (
          <TileButton key={app.id} preview={preview} label={`${app.name} starten`} className="pk-applaunch-gamelaunch-open" onClick={() => void launch(app, preview).catch(() => {})}>
            <span className="pk-applaunch-gamelaunch-ico" data-running={app.running || undefined}>
              <AppIcon app={app} />
            </span>
            <small>{app.name}</small>
          </TileButton>
        ))}
      </TileBox>
    );
  }
  if (favourites.length === 0) {
    return (
      <TileBox className="pk-applaunch-gamelaunch-empty" tone="idle">
        <Rocket size="1.5em" strokeWidth={2} />
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-mid">App-Favoriten</b>
            <span className="nova-w-small">Apps wählen</span>
          </span>
        )}
      </TileBox>
    );
  }
  // Small (or a column): up to four icons as a little square.
  const shown = favourites.slice(0, 4);
  return (
    <TileBox className="pk-applaunch-gamelaunch-mini">
      <span className="pk-applaunch-gamelaunch-quad" data-count={shown.length}>
        {shown.map((app) => (
          <span key={app.id} className="pk-applaunch-gamelaunch-ico" data-running={app.running || undefined}>
            <AppIcon app={app} />
          </span>
        ))}
      </span>
    </TileBox>
  );
}

function AppsCard(props: DockWidgetProps<AppConfig>) {
  const { preview, closeCard, setConfig } = props;
  const { apps, ids, favourites } = useFavourites(props);
  const [editing, setEditing] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const [starting, setStarting] = useState<string | null>(null);
  const pickable = (apps ?? []).filter((a) => !ids.includes(a.id));
  const full = ids.length >= MOST_FAVOURITES;
  const open = (app: AppItem) => {
    if (preview) return;
    setFailed(null);
    setStarting(app.id);
    launch(app, preview).then(
      () => closeCard(),
      (error: unknown) => {
        setStarting(null);
        setFailed(errorText(error, `${app.name} ließ sich nicht starten.`));
      },
    );
  };
  const add = (app: AppItem) => {
    if (preview || full) return;
    setConfig({ ids: [...ids, app.id] });
  };
  const remove = (app: AppItem) => {
    if (preview) return;
    setConfig({ ids: ids.filter((id) => id !== app.id) });
  };
  const toFront = (app: AppItem) => {
    if (preview) return;
    setConfig({ ids: [app.id, ...ids.filter((id) => id !== app.id)] });
  };
  const showPicker = (editing || favourites.length === 0) && !preview;
  return (
    <div className="nova-w-card pk-applaunch-gamelaunch-card">
      <CardHead icon={Rocket} title="App-Favoriten">
        {favourites.length > 0 && (
          <button type="button" className="nova-w-link pk-applaunch-gamelaunch-edit" onClick={() => setEditing((now) => !now)} data-on={editing || undefined}>
            {editing ? (
              <>
                <Check size={12} /> Fertig
              </>
            ) : (
              <>
                <Pencil size={11} /> Ändern
              </>
            )}
          </button>
        )}
      </CardHead>
      {favourites.length === 0 ? (
        <p className="nova-w-empty">{apps === null && !preview ? "Ich schaue, welche Apps im Dock sind …" : "Such dir unten bis zu acht Apps aus – ein Klick startet sie, offene holst du nach vorn."}</p>
      ) : (
        <ul className="pk-applaunch-gamelaunch-grid">
          {favourites.map((app, index) => (
            <li key={app.id}>
              <button
                type="button"
                className="pk-applaunch-gamelaunch-app"
                title={editing ? `${app.name} nach vorn` : app.running ? `${app.name} – läuft` : `${app.name} starten`}
                data-starting={starting === app.id || undefined}
                onClick={() => (editing ? toFront(app) : open(app))}
              >
                <span className="pk-applaunch-gamelaunch-ico pk-applaunch-gamelaunch-big" data-running={app.running || undefined}>
                  <AppIcon app={app} />
                </span>
                <b>{app.name}</b>
                <small>{editing ? (index === 0 ? "ganz vorn" : "nach vorn") : starting === app.id ? "startet …" : app.running ? "läuft" : " "}</small>
              </button>
              {editing && (
                <button type="button" className="pk-applaunch-gamelaunch-remove" aria-label={`${app.name} entfernen`} title="Entfernen" onClick={() => remove(app)}>
                  <X size={11} strokeWidth={2.6} />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {showPicker && (
        <div className="pk-applaunch-gamelaunch-pick">
          <span className="pk-applaunch-gamelaunch-label">{full ? "Acht Favoriten sind genug" : "Hinzufügen"}</span>
          {pickable.length === 0 ? (
            <p className="nova-w-empty">{full ? "Nimm erst einen weg, um einen neuen zu wählen." : "Alle Apps aus dem Dock sind schon dabei. Pinne weitere im Dock, dann erscheinen sie hier."}</p>
          ) : (
            <ul className="pk-applaunch-gamelaunch-list">
              {pickable.map((app) => (
                <li key={app.id}>
                  <button type="button" disabled={full} onClick={() => add(app)} title={`${app.name} hinzufügen`}>
                    <span className="pk-applaunch-gamelaunch-ico pk-applaunch-gamelaunch-small">
                      <AppIcon app={app} />
                    </span>
                    <span className="pk-applaunch-gamelaunch-name">{app.name}</span>
                    <Plus size={13} />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      {failed && <p className="nova-w-foot pk-applaunch-gamelaunch-error">{failed}</p>}
    </div>
  );
}

export const applaunchWidget = defineWidget<AppConfig>({
  kind: "applaunch",
  name: "App-Favoriten",
  description: "Deine liebsten Apps griffbereit – ein Klick startet sie oder holt sie nach vorn.",
  category: "apps",
  icon: Rocket,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { ids: [] },
  keywords: "apps favoriten starten programme schnellstart launcher schnellzugriff lieblingsapps öffnen anwendungen",
  cardWidth: 320,
  Tile: AppsTile,
  Card: AppsCard,
});

// ===========================================================================
// Spiele-Schnellstart
// ===========================================================================

/** What `dock_steam_library` answers (the games, played last first). */
interface SteamGame {
  appid: string;
  name: string;
  size: number;
  lastPlayed: number | null;
  minutes: number | null;
  ready: boolean;
  cover: string | null;
  wide: boolean;
}

interface SteamLibrary {
  found: boolean;
  games: SteamGame[];
  totalSize: number;
}

interface GameConfig {
  sort: "recent" | "most";
}

const sortOf = (config: GameConfig): GameConfig["sort"] => (config.sort === "most" ? "most" : "recent");

/** Made-up games for a picture. */
function sampleGames(now: number): SteamLibrary {
  const at = (days: number) => Math.round((now - days * DAY) / SECOND);
  const game = (appid: string, name: string, days: number | null, minutes: number | null): SteamGame => ({ appid, name, size: 12e9, lastPlayed: days === null ? null : at(days), minutes, ready: true, cover: null, wide: false });
  const games = [game("1", "Sternenfahrer", 0.1, 3140), game("2", "Nebelwald", 1, 1210), game("3", "Pixel-Rennen", 3, 486), game("4", "Burgbauer II", 6, 2075), game("5", "Tiefsee", 11, 342), game("6", "Wüstensturm", 19, 95)];
  return { found: true, games, totalSize: games.reduce((sum, g) => sum + g.size, 0) };
}

function useLibrary(preview: boolean): SteamLibrary | undefined {
  const query = useQuery({
    queryKey: ["dock", "steam"],
    queryFn: () => callNative<SteamLibrary>("dock_steam_library"),
    enabled: !preview && isDesktop(),
    staleTime: MINUTE,
    refetchInterval: 5 * MINUTE,
    retry: false,
  });
  return preview ? sampleGames(Date.now()) : query.data;
}

/** The games to show: last played first, or the most played first. */
function ranked(library: SteamLibrary | undefined, sort: GameConfig["sort"]): SteamGame[] {
  const games = library?.games ?? [];
  if (sort === "most") return games.filter((g) => (g.minutes ?? 0) > 0).sort((a, b) => (b.minutes ?? 0) - (a.minutes ?? 0));
  const played = games.filter((g) => g.lastPlayed).sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0));
  return played.length > 0 ? played : games;
}

/** "gerade eben", "heute", "gestern", "vor 3 Tagen", "vor 2 Wochen", "vor 4 Monaten", "noch nie". */
function playedWhen(lastPlayed: number | null, now: number): string {
  if (!lastPlayed) return "noch nie gespielt";
  const at = lastPlayed * SECOND;
  if (now - at < 30 * MINUTE) return "gerade eben";
  const today = new Date(now);
  const midnight = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
  if (at >= midnight) return "heute";
  const days = Math.ceil((midnight - at) / DAY);
  if (days <= 1) return "gestern";
  if (days < 14) return `vor ${days} Tagen`;
  if (days < 60) return `vor ${Math.round(days / 7)} Wochen`;
  if (days < 365) return `vor ${Math.round(days / 30.44)} Monaten`;
  return "vor über einem Jahr";
}

/** "47 Min.", "8 Std. 47 Min.", "52 Std."; null when unknown. */
function playtime(minutes: number | null): string | null {
  if (minutes === null || minutes <= 0) return null;
  if (minutes < 60) return `${minutes} Min.`;
  const hours = Math.floor(minutes / 60);
  if (hours < 10 && minutes % 60) return `${hours} Std. ${minutes % 60} Min.`;
  return `${Math.round(minutes / 60).toLocaleString("de-DE")} Std.`;
}

function startGame(game: SteamGame, preview: boolean): Promise<boolean> {
  if (preview || !isDesktop()) return Promise.resolve(false);
  return callNative<void>("dock_steam_play", { appid: game.appid }).then(
    () => true,
    () => false,
  );
}

/** A game's cover: Steam's picture (its wide header on a blurred copy), or one drawn from its name. */
function Cover({ game }: { game: SteamGame }) {
  const style = { "--h": hueOf(game.name) } as CSSProperties;
  if (!game.cover) {
    return (
      <span className="pk-applaunch-gamelaunch-cover pk-applaunch-gamelaunch-drawn" style={style}>
        <b>{game.name}</b>
      </span>
    );
  }
  return (
    <span className="pk-applaunch-gamelaunch-cover" data-wide={game.wide || undefined} style={style}>
      {game.wide && <img className="pk-applaunch-gamelaunch-blur" src={game.cover} alt="" draggable={false} />}
      <img src={game.cover} alt="" draggable={false} />
    </span>
  );
}

function GamesTile({ preview, size, config }: DockWidgetProps<GameConfig>) {
  const library = useLibrary(preview);
  const now = useNow(60 * MINUTE);
  const sort = sortOf(config);
  const games = ranked(library, sort);
  const last = games[0];
  if (!last) {
    return (
      <TileBox className="pk-applaunch-gamelaunch-empty" tone="idle">
        <Gamepad2 size="1.5em" />
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-mid">Spiele</b>
            <span className="nova-w-small">{library?.found === false ? "kein Steam" : library ? "noch nichts gespielt" : "Schnellstart"}</span>
          </span>
        )}
      </TileBox>
    );
  }
  const others = games.slice(1, 3);
  return (
    <TileBox className="pk-applaunch-gamelaunch-games" style={size === "s" ? { padding: 0 } : undefined}>
      <span className="pk-applaunch-gamelaunch-hero" data-size={size}>
        <Cover game={last} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack pk-applaunch-gamelaunch-text">
          <b className="nova-w-mid">{last.name}</b>
          <span className="nova-w-small">{sort === "most" ? (playtime(last.minutes) ?? "Meistgespielt") : playedWhen(last.lastPlayed, now)}</span>
        </span>
      )}
      {size === "l" &&
        others.map((game) => (
          <TileButton key={game.appid} preview={preview} label={`${game.name} spielen`} className="pk-applaunch-gamelaunch-mini-game" onClick={() => void startGame(game, preview)}>
            <Cover game={game} />
          </TileButton>
        ))}
      <TileButton preview={preview} label={`${last.name} spielen`} className="pk-applaunch-gamelaunch-play" onClick={() => void startGame(last, preview)}>
        <Play size="0.95em" fill="currentColor" />
      </TileButton>
    </TileBox>
  );
}

function GamesCard({ preview, closeCard, config, setConfig }: DockWidgetProps<GameConfig>) {
  const library = useLibrary(preview);
  const now = useNow(10 * MINUTE);
  const sort = sortOf(config);
  const [starting, setStarting] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  // The card goes a moment after the start, unless it went already.
  const leaving = useRef<{ gone: boolean; timer?: ReturnType<typeof setTimeout> }>({ gone: false });
  useEffect(() => {
    const mine = leaving.current;
    mine.gone = false;
    return () => {
      mine.gone = true;
      clearTimeout(mine.timer);
    };
  }, []);
  const start = (game: SteamGame) => {
    if (preview) return;
    setFailed(false);
    setStarting(game.appid);
    void startGame(game, preview).then((ok) => {
      if (ok) {
        if (!leaving.current.gone) leaving.current.timer = setTimeout(closeCard, 900);
      } else if (!leaving.current.gone) {
        setStarting(null);
        setFailed(true);
      }
    });
  };
  const head = (
    <CardHead icon={Gamepad2} title="Spiele-Schnellstart">
      {library && library.games.length > 0 && (
        <Chips
          label="Reihenfolge"
          value={sort}
          options={[
            { value: "recent", label: "Zuletzt" },
            { value: "most", label: "Meist" },
          ]}
          onChange={(next) => !preview && setConfig({ sort: next })}
        />
      )}
    </CardHead>
  );
  if (!library) {
    return (
      <div className="nova-w-card pk-applaunch-gamelaunch-card">
        {head}
        <p className="nova-w-empty">Ich schaue in deine Steam-Bibliothek …</p>
      </div>
    );
  }
  if (!library.found || library.games.length === 0) {
    return (
      <div className="nova-w-card pk-applaunch-gamelaunch-card">
        {head}
        <p className="nova-w-empty">{library.found ? "In Steam ist noch kein Spiel installiert." : "Steam ist auf diesem PC nicht installiert."}</p>
      </div>
    );
  }
  const games = ranked(library, sort);
  const [hero, ...rest] = games;
  return (
    <div className="nova-w-card pk-applaunch-gamelaunch-card">
      {head}
      {!hero ? (
        <p className="nova-w-empty">Hier ist noch nichts, was du gespielt hast – spiel ein Spiel, dann taucht es hier auf.</p>
      ) : (
        <>
          <div className="pk-applaunch-gamelaunch-feature">
            <button type="button" className="pk-applaunch-gamelaunch-feature-cover" title={`${hero.name} spielen`} data-starting={starting === hero.appid || undefined} onClick={() => start(hero)}>
              <Cover game={hero} />
              <span className="pk-applaunch-gamelaunch-badge" aria-hidden>
                <Play size={16} fill="currentColor" />
              </span>
            </button>
            <div className="pk-applaunch-gamelaunch-facts">
              <span className="pk-applaunch-gamelaunch-label">{sort === "most" ? "Meistgespielt" : "Zuletzt gespielt"}</span>
              <b className="pk-applaunch-gamelaunch-title">{hero.name}</b>
              <span className="pk-applaunch-gamelaunch-line">{playedWhen(hero.lastPlayed, now)}</span>
              {playtime(hero.minutes) && <span className="pk-applaunch-gamelaunch-line">{playtime(hero.minutes)} gespielt</span>}
              {!hero.ready && <span className="pk-applaunch-gamelaunch-line">Update nötig</span>}
              <Btn tone="primary" onClick={() => start(hero)}>
                <Play size={13} fill="currentColor" /> {starting === hero.appid ? "Startet …" : "Spielen"}
              </Btn>
            </div>
          </div>
          {rest.length > 0 && (
            <>
              <span className="pk-applaunch-gamelaunch-label">{sort === "most" ? "Danach" : "Davor gespielt"}</span>
              <ul className="pk-applaunch-gamelaunch-shelf">
                {rest.slice(0, 8).map((game) => (
                  <li key={game.appid}>
                    <button
                      type="button"
                      className="pk-applaunch-gamelaunch-shelf-item"
                      title={`${game.name} – ${playedWhen(game.lastPlayed, now)}${playtime(game.minutes) ? ` · ${playtime(game.minutes)}` : ""}`}
                      data-starting={starting === game.appid || undefined}
                      onClick={() => start(game)}
                    >
                      <Cover game={game} />
                      <span className="pk-applaunch-gamelaunch-badge pk-applaunch-gamelaunch-badge-small" aria-hidden>
                        <Play size={12} fill="currentColor" />
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            </>
          )}
        </>
      )}
      {failed && <p className="nova-w-foot pk-applaunch-gamelaunch-error">Das Spiel ließ sich nicht starten. Läuft Steam?</p>}
    </div>
  );
}

export const gamelaunchWidget = defineWidget<GameConfig>({
  kind: "gamelaunch",
  name: "Spiele-Schnellstart",
  description: "Deine zuletzt gespielten Steam-Spiele mit Cover – ein Klick, und es geht los.",
  category: "games",
  icon: Gamepad2,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { sort: "recent" },
  keywords: "spiele steam zuletzt gespielt schnellstart zocken starten games bibliothek cover launcher meistgespielt",
  cardWidth: 330,
  Tile: GamesTile,
  Card: GamesCard,
});
