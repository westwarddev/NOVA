import { useQuery } from "@tanstack/react-query";
import { CloudSun, Droplets, MapPin, MicVocal, Moon, Music2, Pause, Play, SkipBack, SkipForward, SlidersHorizontal, Snowflake, Sunrise, Sunset, Umbrella, Volume1, Volume2, VolumeX, Wind } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import type { Forecast, HourlyWeather } from "@/features/live/api";
import { type AudioApp, centeredScrollTop, currentLine, type LyricLine, type MediaState } from "@/features/media/api";
import { type Media, useMedia } from "@/features/island/hooks";
import { callNative } from "@/lib/native";
import { describeDockWeather } from "../../dockWeather";
import { useDockApps } from "../context";
import { Btn, CardHead, TileBox } from "../kit";
import { formatSpan, openLive, useForecastFor, useNow, useWeatherPlace } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./media.css";

const DAY = 86_400_000;
const HOUR = 3_600_000;
const QUARTER = 900_000;
const clamp01 = (v: number) => Math.min(1, Math.max(0, Number.isFinite(v) ? v : 0));
const two = (n: number) => String(n).padStart(2, "0");

// ---------------------------------------------------------------------------
// Mini-Player (Windows' media session: Spotify, the browser, any player)
// ---------------------------------------------------------------------------

function control(action: "toggle" | "next" | "previous", preview: boolean) {
  if (!preview) void callNative("media_control", { action }).catch(() => {});
}

/** A button inside a tile: it doesn't open the card. */
const inTile = (action: () => void) => (event: MouseEvent) => {
  event.stopPropagation();
  action();
};

/** A button in a tile; in a picture (inside another button: the drawer, the stage) only its look. */
function TileButton({ preview, label, onClick, children }: { preview: boolean; label: string; onClick: (event: MouseEvent) => void; children: ReactNode }) {
  return preview ? (
    <span className="nova-w-tile-button">{children}</span>
  ) : (
    <button type="button" className="nova-w-tile-button" aria-label={label} onClick={onClick}>
      {children}
    </button>
  );
}

/** For the gallery's pictures while nothing plays. */
const SAMPLE_TRACK: MediaState = {
  sourceAppId: "Spotify.exe",
  title: "Sommernacht",
  artist: "Die Lichter",
  album: "Stadt am Meer",
  status: "playing",
  canPlayPause: true,
  canNext: true,
  canPrevious: true,
  canSeek: true,
  positionMs: 83_000,
  durationMs: 214_000,
  sampledAtMs: 0,
  artworkKey: null,
};

/** What plays; in a picture with nothing playing, a sample. */
function usePlaying(preview: boolean): Media {
  const live = useMedia(true);
  return preview && !live.state ? { state: { ...SAMPLE_TRACK, sampledAtMs: Date.now() }, artwork: null } : live;
}

/** Where the song is at `now`: the player's last report, run on while it plays. */
export function playedAt(state: MediaState | null, now: number): number | null {
  if (!state || state.positionMs === null) return null;
  const position = state.positionMs + (state.status === "playing" ? Math.max(0, now - state.sampledAtMs) : 0);
  return state.durationMs ? Math.min(position, state.durationMs) : position;
}

function PlayerTile({ size, preview }: DockWidgetProps) {
  const media = usePlaying(preview);
  const state = media.state;
  const playing = state?.status === "playing";
  const cover = media.artwork ? <img src={media.artwork} alt="" draggable={false} /> : <Music2 size="1.3em" />;
  // Drawn again at each report (every 1.5 s); CSS runs the line on in between.
  const position = playedAt(state, Date.now());
  const progress = position !== null && state?.durationMs ? clamp01(position / state.durationMs) : null;
  return (
    <TileBox className="nova-w-player" tone={state ? undefined : "idle"}>
      <span className="nova-w-cover" data-playing={playing || undefined}>
        {cover}
        {size === "s" && state && <span className="nova-w-cover-state">{playing ? <Pause size="0.9em" fill="currentColor" /> : <Play size="0.9em" fill="currentColor" />}</span>}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack nova-w-player-text">
          <b className="nova-w-mid">{state?.title ?? "Nichts läuft"}</b>
          <span className="nova-w-small">{state?.artist || (state ? "" : "Musik, Videos, Podcasts")}</span>
        </span>
      )}
      {size === "l" && state && (
        <span className="nova-w-player-buttons">
          <TileButton preview={preview} label={playing ? "Pause" : "Abspielen"} onClick={inTile(() => control("toggle", preview))}>
            {playing ? <Pause size="1.1em" fill="currentColor" /> : <Play size="1.1em" fill="currentColor" />}
          </TileButton>
          {state.canNext && (
            <TileButton preview={preview} label="Nächster Titel" onClick={inTile(() => control("next", preview))}>
              <SkipForward size="1.1em" fill="currentColor" />
            </TileButton>
          )}
        </span>
      )}
      {size !== "s" && progress !== null && <span key={state?.title} className="nova-w-player-line" data-playing={playing || undefined} style={{ "--p": progress.toFixed(4) } as CSSProperties} aria-hidden />}
    </TileBox>
  );
}

/** The song's position: drawn as a line, dragged to jump where the player lets it. */
function SeekBar({ position, duration, canSeek, onSeek }: { position: number; duration: number; canSeek: boolean; onSeek: (ms: number) => void }) {
  const track = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const at = (clientX: number) => {
    const box = track.current?.getBoundingClientRect();
    return box && box.width > 0 ? clamp01((clientX - box.left) / box.width) : 0;
  };
  const shown = drag !== null ? drag * duration : Math.min(position, duration);
  const percent = `${(clamp01(shown / duration) * 100).toFixed(2)}%`;
  const down = (event: PointerEvent<HTMLDivElement>) => {
    if (!canSeek || event.button !== 0) return;
    event.currentTarget.setPointerCapture?.(event.pointerId);
    setDrag(at(event.clientX));
  };
  const up = () => {
    if (drag === null) return;
    onSeek(drag * duration);
    setDrag(null);
  };
  const key = (event: KeyboardEvent) => {
    if (!canSeek) return;
    const step = event.key === "ArrowRight" ? 5_000 : event.key === "ArrowLeft" ? -5_000 : 0;
    if (!step) return;
    event.preventDefault();
    onSeek(Math.min(duration, Math.max(0, position + step)));
  };
  return (
    <div className="nova-w-seek" data-can={canSeek || undefined} data-dragging={drag !== null || undefined}>
      <div
        ref={track}
        className="nova-w-seek-track"
        role="slider"
        tabIndex={canSeek ? 0 : -1}
        aria-label="Position im Titel"
        aria-valuemin={0}
        aria-valuemax={Math.round(duration / 1000)}
        aria-valuenow={Math.round(shown / 1000)}
        aria-valuetext={formatSpan(shown)}
        aria-disabled={!canSeek || undefined}
        title={canSeek ? undefined : "Dieser Player lässt nicht spulen"}
        onPointerDown={down}
        onPointerMove={(event) => drag !== null && setDrag(at(event.clientX))}
        onPointerUp={up}
        onPointerCancel={() => setDrag(null)}
        onKeyDown={key}
      >
        <span className="nova-w-seek-rail">
          <i style={{ width: percent }} />
        </span>
        {canSeek && <b style={{ left: percent }} />}
      </div>
      <span>{formatSpan(shown)}</span>
      <span>−{formatSpan(Math.max(0, duration - shown))}</span>
    </div>
  );
}

const APP_NAMES: Record<string, string> = {
  "system sounds": "Systemklänge",
  msedge: "Edge",
  msedgewebview2: "Edge WebView",
  chrome: "Chrome",
  firefox: "Firefox",
  opera: "Opera",
  operagx: "Opera GX",
  brave: "Brave",
  spotify: "Spotify",
  discord: "Discord",
  steam: "Steam",
  steamwebhelper: "Steam",
  vlc: "VLC",
  "ms-teams": "Teams",
  teams: "Teams",
  zoom: "Zoom",
  obs64: "OBS",
  code: "VS Code",
  applemusic: "Apple Music",
  itunes: "iTunes",
  tidal: "TIDAL",
  deezer: "Deezer",
};

/** "msedge" → "Edge"; "fortniteclient-win64-shipping" → "Fortniteclient-win64-shipping". */
export function mixerName(program: string): string {
  return APP_NAMES[program] ?? program.charAt(0).toUpperCase() + program.slice(1);
}

/** Whether a mixer program is the player Windows reports ("Spotify.exe", "Chrome", "…!Microsoft.ZuneMusic"). */
export function playsHere(program: string, sourceAppId: string | undefined): boolean {
  if (!sourceAppId || program === "system sounds") return false;
  const source = sourceAppId.toLowerCase().replace(/\.exe$/, "");
  return source === program || source.includes(program) || (program.length >= 4 && program.includes(source));
}

/** The mixer while it is open: Windows' programs and their own volume. Changes go out one after
 * another, only the newest of a fast drag; the slider shows the change at once. */
function useMixer(enabled: boolean, preview: boolean) {
  const mixer = useQuery({ queryKey: ["dock", "mixer"], queryFn: () => callNative<AudioApp[]>("media_mixer"), enabled: enabled && !preview, refetchInterval: 3000, retry: false });
  const [changed, setChanged] = useState<Record<string, { level?: number; muted?: boolean; at: number }>>({});
  const sending = useRef(new Map<string, { busy: boolean; next: { level?: number; muted?: boolean } | null }>());
  const change = (name: string, patch: { level?: number; muted?: boolean }) => {
    setChanged((now) => ({ ...now, [name]: { ...now[name], ...patch, at: Date.now() } }));
    if (preview) return;
    const slot = sending.current.get(name) ?? { busy: false, next: null };
    slot.next = { ...slot.next, ...patch };
    sending.current.set(name, slot);
    if (slot.busy) return;
    slot.busy = true;
    void (async () => {
      while (slot.next) {
        const next = slot.next;
        slot.next = null;
        await callNative("media_mixer_set", { name, ...next }).catch(() => {});
      }
      slot.busy = false;
    })();
  };
  const sample: AudioApp[] = [
    { name: "spotify", level: 0.8, muted: false },
    { name: "chrome", level: 0.55, muted: false },
    { name: "discord", level: 1, muted: true },
    { name: "system sounds", level: 0.4, muted: false },
  ];
  // What was just changed here wins over the list for a moment (the list may be older).
  const apps = (preview ? sample : (mixer.data ?? [])).map((app) => {
    const mine = changed[app.name];
    return mine && Date.now() - mine.at < 3500 ? { ...app, ...mine } : app;
  });
  return { apps, loading: !preview && mixer.isLoading, failed: !preview && mixer.isError, change };
}

function AppMark({ name }: { name: string }) {
  const apps = useDockApps();
  const label = mixerName(name).toLowerCase();
  const app = name === "system sounds" ? null : apps.find((a) => typeof a.icon === "string" && (a.name.toLowerCase().includes(label) || label.includes(a.name.toLowerCase())));
  if (name === "system sounds") return <span className="nova-w-mix-mark" data-system><Volume1 size={13} /></span>;
  return <span className="nova-w-mix-mark">{app && typeof app.icon === "string" ? <img src={app.icon} alt="" draggable={false} /> : mixerName(name).charAt(0)}</span>;
}

function Mixer({ state, preview }: { state: MediaState | null; preview: boolean }) {
  const { apps, loading, failed, change } = useMixer(true, preview);
  // The player that plays first, Windows' own sounds last (as Rust sorts them).
  const sorted = [...apps].sort((a, b) => Number(playsHere(b.name, state?.sourceAppId)) - Number(playsHere(a.name, state?.sourceAppId)));
  if (failed) return <p className="nova-w-empty">Der Lautstärkemixer antwortet gerade nicht.</p>;
  if (loading) return <p className="nova-w-empty">Einen Moment …</p>;
  if (!sorted.length) return <p className="nova-w-empty">Gerade macht kein Programm Ton.</p>;
  return (
    <ul className="nova-w-mix" aria-label="Lautstärke je Programm">
      {sorted.map((app) => {
        const level = Math.round(app.level * 100);
        const name = mixerName(app.name);
        return (
          <li key={app.name} data-muted={app.muted || undefined}>
            <AppMark name={app.name} />
            <span className="nova-w-mix-name" title={name}>
              {name}
              {playsHere(app.name, state?.sourceAppId) && <em>spielt</em>}
            </span>
            <input
              type="range"
              min={0}
              max={100}
              value={level}
              aria-label={`Lautstärke ${name}`}
              style={{ "--fill": `${app.muted ? 0 : level}%` } as CSSProperties}
              onChange={(event) => change(app.name, { level: Number(event.target.value) / 100, ...(app.muted ? { muted: false } : {}) })}
            />
            <button type="button" className="nova-w-mix-mute" aria-label={app.muted ? `${name} wieder laut` : `${name} stumm`} title={app.muted ? "Ton an" : "Stumm"} onClick={() => change(app.name, { muted: !app.muted })}>
              {app.muted ? <VolumeX size={14} /> : <Volume2 size={14} />}
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** The song's text from LRCLIB (asked only while it is open: the song's name goes there). */
function Lyrics({ state, position, preview, onSeek }: { state: MediaState; position: number | null; preview: boolean; onSeek: ((ms: number) => void) | null }) {
  const lyrics = useQuery({
    queryKey: ["dock", "lyrics", state.title, state.artist],
    queryFn: () => callNative<LyricLine[]>("media_lyrics", { title: state.title, artist: state.artist, durationMs: state.durationMs }),
    enabled: !preview && state.title !== "",
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 30 * 60_000,
    retry: false,
  });
  const lines: LyricLine[] = preview
    ? ["Zeile eins des Songtexts", "Zeile zwei, gleich dran", "Zeile drei leuchtet gerade", "Zeile vier wartet schon"].map((text, i) => ({ atMs: 70_000 + i * 6_000, text }))
    : (lyrics.data ?? []);
  const synced = lines.length > 0 && lines[0]!.atMs !== null;
  const current = synced && position !== null ? currentLine(lines, position) : -1;
  const box = useRef<HTMLDivElement>(null);
  // Scrolled by hand: it follows the song again a few seconds later.
  const handled = useRef(0);
  useEffect(() => {
    const list = box.current;
    const line = list?.querySelector<HTMLElement>("[data-current]");
    if (!list || !line || Date.now() - handled.current < 4000) return;
    list.scrollTo?.({ top: centeredScrollTop(list, line), behavior: "smooth" });
  }, [current]);
  if (!preview && lyrics.isLoading) return <p className="nova-w-lyrics-note">Suche den Songtext …</p>;
  if (!preview && lyrics.isError) return <p className="nova-w-lyrics-note">Der Songtext ließ sich gerade nicht laden. Ist das Internet da?</p>;
  if (!lines.length) return <p className="nova-w-lyrics-note">Für diesen Titel gibt es keinen Songtext in der freien Datenbank LRCLIB.</p>;
  return (
    <div className="nova-w-lyrics" ref={box} data-synced={synced || undefined} onWheel={() => (handled.current = Date.now())}>
      {lines.map((line, i) =>
        synced && onSeek && line.atMs !== null ? (
          <button key={i} type="button" data-current={i === current || undefined} data-past={i < current || undefined} onClick={() => onSeek(line.atMs!)}>
            {line.text || "♪"}
          </button>
        ) : (
          <p key={i} data-current={i === current || undefined} data-past={i < current || undefined}>
            {line.text || (synced ? "♪" : " ")}
          </p>
        ),
      )}
    </div>
  );
}

type PlayerView = "player" | "lyrics" | "mixer";

function PlayerCard({ preview }: DockWidgetProps) {
  const live = useMedia(!preview);
  const media: Media = preview ? { state: { ...SAMPLE_TRACK, sampledAtMs: Date.now() }, artwork: null } : live;
  const state = media.state;
  const playing = state?.status === "playing";
  const [view, setView] = useState<PlayerView>("player");
  const now = useNow(view === "lyrics" ? 250 : 500, playing);
  // A jump just asked for: shown at once, until the player's own report has caught up.
  const [jump, setJump] = useState<{ to: number; at: number; title: string } | null>(null);
  const reported = playedAt(state, now);
  const expected = jump ? jump.to + (playing ? now - jump.at : 0) : 0;
  const caughtUp = !jump || jump.title !== state?.title || now - jump.at > 5000 || (state !== null && state.sampledAtMs > jump.at && reported !== null && Math.abs(reported - expected) < 1500);
  const position = !caughtUp && jump ? Math.min(expected, state?.durationMs ?? Number.POSITIVE_INFINITY) : reported;
  useEffect(() => {
    if (jump && caughtUp) setJump(null);
  }, [jump, caughtUp]);
  const duration = state?.durationMs ?? null;
  const canSeek = Boolean(state?.canSeek && duration && position !== null);
  const seek = (ms: number) => {
    if (!state || !canSeek) return;
    const to = Math.max(0, Math.round(ms));
    setJump({ to, at: Date.now(), title: state.title });
    if (!preview) void callNative("media_seek", { positionMs: to }).catch(() => setJump(null));
  };
  const toggleView = (next: PlayerView) => setView((now) => (now === next ? "player" : next));
  const art = (big: boolean) => (
    <span className={big ? "nova-w-player-art" : "nova-w-player-thumb"} data-playing={playing || undefined}>
      {media.artwork ? <img src={media.artwork} alt="" draggable={false} /> : <Music2 size={big ? 40 : 18} />}
    </span>
  );
  return (
    <div className="nova-w-card nova-w-player-card" data-view={view}>
      {media.artwork && <span className="nova-w-player-backdrop" style={{ backgroundImage: `url("${media.artwork}")` }} aria-hidden />}
      <CardHead icon={Music2} title="Läuft gerade">
        {state && (
          <>
            <button type="button" className="nova-w-icon-btn nova-w-player-toggle" aria-pressed={view === "lyrics"} aria-label="Songtext" title="Songtext" onClick={() => toggleView("lyrics")}>
              <MicVocal size={14} />
            </button>
            <button type="button" className="nova-w-icon-btn nova-w-player-toggle" aria-pressed={view === "mixer"} aria-label="Lautstärke je Programm" title="Lautstärke je Programm" onClick={() => toggleView("mixer")}>
              <SlidersHorizontal size={14} />
            </button>
          </>
        )}
      </CardHead>
      {state ? (
        <>
          {view === "player" ? (
            <>
              {art(true)}
              <div className="nova-w-player-meta">
                <b>{state.title}</b>
                <span>{[state.artist, state.album].filter(Boolean).join(" · ")}</span>
              </div>
            </>
          ) : (
            <div className="nova-w-player-mini">
              {art(false)}
              <span className="nova-w-stack">
                <b>{state.title}</b>
                <span className="nova-w-small">{state.artist}</span>
              </span>
            </div>
          )}
          {view === "lyrics" && <Lyrics state={state} position={position} preview={preview} onSeek={canSeek ? seek : null} />}
          {view === "mixer" && <Mixer state={state} preview={preview} />}
          {position !== null && duration ? <SeekBar position={position} duration={duration} canSeek={canSeek} onSeek={seek} /> : null}
          <div className="nova-w-row nova-w-row-center nova-w-player-controls">
            <Btn label="Voriger Titel" round disabled={!state.canPrevious} onClick={() => control("previous", preview)}>
              <SkipBack size={16} fill="currentColor" />
            </Btn>
            <Btn tone="primary" round label={playing ? "Pause" : "Abspielen"} disabled={!state.canPlayPause} onClick={() => control("toggle", preview)}>
              {playing ? <Pause size={18} fill="currentColor" /> : <Play size={18} fill="currentColor" />}
            </Btn>
            <Btn label="Nächster Titel" round disabled={!state.canNext} onClick={() => control("next", preview)}>
              <SkipForward size={16} fill="currentColor" />
            </Btn>
          </div>
          {view === "lyrics" && <p className="nova-w-foot nova-w-player-credit">Songtext aus der freien Datenbank LRCLIB</p>}
        </>
      ) : (
        <p className="nova-w-empty">Gerade spielt nichts. Starte Musik, ein Video oder einen Podcast – hier steuerst du es dann.</p>
      )}
    </div>
  );
}

export const playerWidget = defineWidget<Record<string, unknown>>({
  kind: "player",
  name: "Mini-Player",
  description: "Was gerade läuft – Cover, Spulen, Songtext und Lautstärke je Programm.",
  category: "media",
  icon: Music2,
  sizes: ["s", "m", "l"],
  defaultSize: "l",
  defaults: {},
  keywords: "musik spotify song cover medien play pause songtext lyrics lautstärke mixer spulen",
  cardWidth: 290,
  Tile: PlayerTile,
  Card: PlayerCard,
});

// ---------------------------------------------------------------------------
// Wetter
// ---------------------------------------------------------------------------

const weekday = (date: string, i: number) => (i === 0 ? "Heute" : new Date(`${date}T12:00:00`).toLocaleDateString("de-DE", { weekday: "short" }).replace(".", ""));
const isSnow = (code: number) => (code >= 71 && code <= 77) || code === 85 || code === 86;
/** Less than this in a quarter of an hour is dry (Open-Meteo reports tenths of a mm). */
const WET_MM = 0.1;

/** The hours still to come, the current one first. */
export function upcomingHours(hourly: readonly HourlyWeather[] | undefined, now: number, count = 25): HourlyWeather[] {
  return (hourly ?? []).filter((hour) => hour.atMs + HOUR > now).slice(0, count);
}

/** "17:45" at the place (its own clock, as the forecast is told in). */
export function placeClock(atMs: number, offsetSeconds: number): string {
  const at = new Date(atMs + offsetSeconds * 1000);
  return `${two(at.getUTCHours())}:${two(at.getUTCMinutes())}`;
}

export type RainOutlook =
  | { kind: "dry"; snow: boolean }
  | { kind: "starts"; at: number; snow: boolean }
  | { kind: "stops"; at: number; snow: boolean }
  | { kind: "ongoing"; snow: boolean }
  | { kind: "chance"; probability: number; snow: boolean };

/** Rain (or snow) in the next hour: from the quarter hours where there are any, else the next
 * hour's chance. Null when the forecast doesn't say. */
export function rainOutlook(forecast: Pick<Forecast, "current" | "hourly" | "minutely">, now: number): RainOutlook | null {
  const next = upcomingHours(forecast.hourly, now).find((hour) => hour.atMs > now);
  const snow = isSnow(next?.weatherCode ?? forecast.current.weatherCode);
  // A quarter counts what fell in the 15 minutes before its time: those that end after now and begin within the hour.
  const quarters = (forecast.minutely ?? []).filter((q) => q.atMs > now && q.atMs - QUARTER < now + HOUR);
  if (quarters.length >= 2) {
    const wet = quarters.map((q) => q.precipitation >= WET_MM);
    if (!wet.some(Boolean)) return { kind: "dry", snow };
    if (wet.every(Boolean)) return { kind: "ongoing", snow };
    if (wet[0]) return { kind: "stops", at: quarters[wet.indexOf(false)]!.atMs - QUARTER, snow };
    return { kind: "starts", at: Math.max(now, quarters[wet.indexOf(true)]!.atMs - QUARTER), snow };
  }
  const chance = next?.precipitationProbability;
  if (chance === null || chance === undefined) return null;
  return chance >= 30 ? { kind: "chance", probability: Math.round(chance), snow } : { kind: "dry", snow };
}

/** The outlook as a sentence. */
export function rainText(outlook: RainOutlook, offsetSeconds: number, now: number): string {
  const what = outlook.snow ? "Schnee" : "Regen";
  switch (outlook.kind) {
    case "dry":
      return "Die nächste Stunde bleibt es trocken.";
    case "starts":
      return outlook.at - now < 10 * 60_000 ? `Gleich fängt es an zu ${outlook.snow ? "schneien" : "regnen"}.` : `${what} ab etwa ${placeClock(outlook.at, offsetSeconds)} Uhr.`;
    case "stops":
      return `${outlook.snow ? "Der Schneefall" : "Der Regen"} hört gegen ${placeClock(outlook.at, offsetSeconds)} Uhr auf.`;
    case "ongoing":
      return `${what} die ganze nächste Stunde.`;
    case "chance":
      return `${what} in der nächsten Stunde: ${outlook.probability} % wahrscheinlich.`;
  }
}

/** A smooth line through points (monotone: it never swings above or below the values). */
export function smoothPath(points: readonly (readonly [number, number])[]): string {
  const n = points.length;
  if (n === 0) return "";
  const f = (v: number) => (Math.round(v * 100) / 100).toString();
  if (n === 1) return `M${f(points[0]![0])} ${f(points[0]![1])}`;
  const dx: number[] = [];
  const slope: number[] = [];
  for (let i = 0; i < n - 1; i++) {
    dx.push(points[i + 1]![0] - points[i]![0]);
    slope.push(dx[i]! === 0 ? 0 : (points[i + 1]![1] - points[i]![1]) / dx[i]!);
  }
  const m = points.map((_, i) => (i === 0 ? slope[0]! : i === n - 1 ? slope[n - 2]! : slope[i - 1]! * slope[i]! <= 0 ? 0 : (slope[i - 1]! + slope[i]!) / 2));
  for (let i = 0; i < n - 1; i++) {
    if (slope[i] === 0) {
      m[i] = 0;
      m[i + 1] = 0;
      continue;
    }
    const a = m[i]! / slope[i]!;
    const b = m[i + 1]! / slope[i]!;
    const sum = a * a + b * b;
    if (sum > 9) {
      const t = 3 / Math.sqrt(sum);
      m[i] = t * a * slope[i]!;
      m[i + 1] = t * b * slope[i]!;
    }
  }
  let path = `M${f(points[0]![0])} ${f(points[0]![1])}`;
  for (let i = 0; i < n - 1; i++) {
    const [x0, y0] = points[i]!;
    const [x1, y1] = points[i + 1]!;
    const h = dx[i]! / 3;
    path += ` C${f(x0 + h)} ${f(y0 + m[i]! * h)} ${f(x1 - h)} ${f(y1 - m[i + 1]! * h)} ${f(x1)} ${f(y1)}`;
  }
  return path;
}

const TEMP_STOPS: readonly [number, [number, number, number]][] = [
  [-10, [196, 181, 253]],
  [0, [147, 197, 253]],
  [8, [94, 234, 212]],
  [15, [190, 242, 100]],
  [21, [252, 211, 77]],
  [27, [251, 146, 60]],
  [33, [248, 113, 113]],
];

/** A temperature's colour (°C): violet in frost, through green, to red in heat. */
export function tempColor(celsius: number): string {
  const c = Number.isFinite(celsius) ? celsius : 10;
  let i = TEMP_STOPS.findIndex(([at]) => at > c);
  if (i === -1) i = TEMP_STOPS.length - 1;
  if (i === 0) i = 1;
  const [a, from] = TEMP_STOPS[i - 1]!;
  const [b, to] = TEMP_STOPS[i]!;
  const t = clamp01((c - a) / (b - a));
  const mix = from.map((v, k) => Math.round(v + (to[k]! - v) * t));
  return `rgb(${mix.join(" ")})`;
}

const toCelsius = (value: number, unit: string) => (/f/i.test(unit) ? ((value - 32) * 5) / 9 : value);

function weatherKind(code: number, isDay: boolean): string {
  if (code <= 1) return isDay ? "sun" : "night";
  if (code === 2) return isDay ? "part" : "night";
  if (code >= 95) return "storm";
  if (isSnow(code)) return "snow";
  if ((code >= 51 && code <= 67) || (code >= 80 && code <= 82)) return "rain";
  return "cloud";
}

/** For the gallery's pictures: a plausible day (a mild one with a shower in the evening). */
export function sampleForecast(now: number): Forecast {
  const start = Math.floor(now / HOUR) * HOUR;
  const offset = -new Date(now).getTimezoneOffset() * 60;
  const hourly: HourlyWeather[] = Array.from({ length: 25 }, (_, i) => {
    const at = start + i * HOUR;
    const hour = new Date(at).getHours();
    const rain = hour >= 18 && hour <= 21;
    return {
      time: "",
      atMs: at,
      temperature: 12 + 6 * Math.sin(((hour - 9) / 24) * 2 * Math.PI),
      weatherCode: rain ? 61 : hour >= 7 && hour <= 16 ? 2 : 3,
      precipitationProbability: rain ? 70 : 10,
      precipitation: rain ? 0.6 : 0,
      isDay: hour >= 7 && hour <= 17,
    };
  });
  const date = (i: number) => {
    const day = new Date(now + i * DAY);
    return `${day.getFullYear()}-${two(day.getMonth() + 1)}-${two(day.getDate())}`;
  };
  return {
    current: { temperature: hourly[0]!.temperature, apparentTemperature: hourly[0]!.temperature - 2, humidity: 64, windSpeed: 11, weatherCode: 2, isDay: true },
    daily: [2, 61, 3, 1, 0, 80, 2].map((weatherCode, i) => ({ date: date(i), weatherCode, max: 18 - (i % 3), min: 8 + (i % 2), precipitationProbability: weatherCode >= 61 ? 70 : 10, sunrise: null, sunset: null })),
    temperatureUnit: "°C",
    windUnit: "km/h",
    fetchedAtMs: now,
    hourly,
    minutely: Array.from({ length: 8 }, (_, i) => ({ time: "", atMs: Math.ceil(now / QUARTER) * QUARTER + i * QUARTER, precipitation: i >= 3 && i <= 5 ? 0.3 : 0 })),
    utcOffsetSeconds: offset,
  };
}

/** NOVA's place and its forecast; in a picture without either, a sample. */
function useWeather(preview: boolean) {
  const settings = useWeatherPlace();
  const place = settings.data?.place ?? null;
  const forecast = useForecastFor(place, settings.data?.fahrenheit ?? false);
  if (preview && !forecast.data) return { place: place ?? { name: "Berlin", latitude: 52.52, longitude: 13.41 }, data: sampleForecast(Date.now()), failed: false };
  return { place, data: forecast.data, failed: forecast.isError };
}

function WeatherTile({ size, preview }: DockWidgetProps) {
  const { place, data } = useWeather(preview);
  const minute = useNow(60_000);
  const now = data?.current;
  const Icon = now ? describeDockWeather(now.weatherCode, now.isDay).icon : CloudSun;
  const today = data?.daily[0];
  const outlook = size === "l" && data ? rainOutlook(data, minute) : null;
  const wet = outlook && outlook.kind !== "dry" && (outlook.kind !== "chance" || outlook.probability >= 50) ? outlook : null;
  return (
    <TileBox className="nova-w-weather" data-size={size}>
      <Icon className="nova-w-weather-icon" size={size === "s" ? "1.5em" : "1.7em"} />
      {size === "s" ? (
        <b className="nova-w-weather-s">{now ? `${Math.round(now.temperature)}°` : place ? "…" : "Ort?"}</b>
      ) : (
        <span className="nova-w-stack">
          <b className="nova-w-big">{now ? `${Math.round(now.temperature)}°` : "–"}</b>
          <span className="nova-w-small">{place?.name ?? "Ort wählen"}</span>
        </span>
      )}
      {size === "l" && wet ? (
        <span className="nova-w-stack nova-w-weather-wet" title={rainText(wet, data?.utcOffsetSeconds ?? 0, minute)}>
          {wet.snow ? <Snowflake size="1.05em" /> : <Umbrella size="1.05em" />}
          <span>{wet.kind === "starts" ? placeClock(wet.at, data?.utcOffsetSeconds ?? 0) : wet.kind === "chance" ? `${wet.probability} %` : "jetzt"}</span>
        </span>
      ) : (
        size === "l" &&
        today && (
          <span className="nova-w-stack nova-w-weather-range">
            <span>↑ {Math.round(today.max)}°</span>
            <span>↓ {Math.round(today.min)}°</span>
          </span>
        )
      )}
    </TileBox>
  );
}

/** The next hours: the temperature as a curve, the chance of rain behind it, a symbol every
 * three hours. Pointing at it tells each hour. */
function HourlyChart({ hours, offset, unit, nowTemperature, now }: { hours: HourlyWeather[]; offset: number; unit: string; nowTemperature: number | null; now: number }) {
  const id = useId().replace(/[^a-zA-Z0-9]/g, "");
  const [hover, setHover] = useState<number | null>(null);
  const n = hours.length;
  if (n < 2) return null;
  // "Jetzt" is the temperature now, not the one at the full hour.
  const temps = hours.map((hour, i) => (i === 0 && hour.atMs <= now && nowTemperature !== null ? nowTemperature : hour.temperature));
  const lo = Math.min(...temps);
  const hi = Math.max(...temps);
  const span = Math.max(hi - lo, /f/i.test(unit) ? 8 : 4);
  const floor = (lo + hi) / 2 - span / 2;
  const W = 240;
  const H = 46;
  const PAD = 4;
  const xPct = (i: number) => PAD + (i / (n - 1)) * (100 - 2 * PAD);
  const yOf = (t: number) => 5 + (1 - (t - floor) / span) * (H - 10);
  const points = temps.map((t, i) => [(xPct(i) / 100) * W, yOf(t)] as const);
  const line = smoothPath(points);
  const hourOf = (hour: HourlyWeather) => new Date(hour.atMs + offset * 1000).getUTCHours();
  const dayOf = (hour: HourlyWeather) => new Date(hour.atMs + offset * 1000).toLocaleDateString("de-DE", { weekday: "short", timeZone: "UTC" }).replace(".", "");
  const labelOf = (i: number) => (i === 0 ? "Jetzt" : hourOf(hours[i]!) === 0 ? dayOf(hours[i]!) : String(hourOf(hours[i]!)));
  const every = n > 13 ? 3 : 2;
  const marks = hours.map((_, i) => i).filter((i) => i % every === 0);
  const pick = (event: PointerEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const at = (((event.clientX - box.left) / box.width) * 100 - PAD) / (100 - 2 * PAD);
    setHover(Math.round(clamp01(at) * (n - 1)));
  };
  const shown = hover !== null ? hours[hover]! : null;
  const chance = shown?.precipitationProbability ?? null;
  const top = toCelsius(hi, unit);
  const bottom = toCelsius(lo, unit);
  return (
    <div className="nova-w-hours-block">
      <div className="nova-w-hours-read">
        {shown && hover !== null ? (
          <>
            <b>{hover === 0 ? "Jetzt" : `${hourOf(shown)} Uhr`}</b>
            <span>
              {Math.round(temps[hover]!)}° · {describeDockWeather(shown.weatherCode, shown.isDay).label}
            </span>
            {chance !== null && chance >= 5 && (
              <span className="nova-w-hours-chance">
                <Droplets size={11} /> {Math.round(chance)} %
              </span>
            )}
          </>
        ) : (
          <>
            <b>Nächste 24 Stunden</b>
            <span className="nova-w-hours-chance-quiet">
              {Math.round(lo)}° bis {Math.round(hi)}°
            </span>
          </>
        )}
      </div>
      <div className="nova-w-hours" onPointerMove={pick} onPointerLeave={() => setHover(null)} onPointerDown={pick}>
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden>
          <defs>
            <linearGradient id={`${id}-line`} gradientUnits="userSpaceOnUse" x1="0" y1={yOf(hi)} x2="0" y2={yOf(lo) + 0.01}>
              <stop offset="0" stopColor={tempColor(top)} />
              <stop offset="1" stopColor={tempColor(bottom)} />
            </linearGradient>
            <linearGradient id={`${id}-fill`} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor={tempColor(top)} stopOpacity="0.26" />
              <stop offset="1" stopColor={tempColor(bottom)} stopOpacity="0" />
            </linearGradient>
          </defs>
          {hours.map((hour, i) => {
            const p = hour.precipitationProbability ?? 0;
            if (p < 10) return null;
            const w = (W / (n - 1)) * 0.56;
            const h = (p / 100) * (H - 6);
            return <rect key={i} className="nova-w-hours-rain" x={points[i]![0] - w / 2} y={H - h} width={w} height={h} rx="1" style={{ opacity: 0.12 + (p / 100) * 0.3 }} />;
          })}
          <path d={`${line} L${points[n - 1]![0]} ${H} L${points[0]![0]} ${H} Z`} fill={`url(#${id}-fill)`} />
          <path d={line} fill="none" stroke={`url(#${id}-line)`} strokeWidth="2.2" strokeLinecap="round" vectorEffect="non-scaling-stroke" />
        </svg>
        {marks.map((i) => (
          <span key={`t${i}`} className="nova-w-hours-temp" style={{ left: `${xPct(i)}%`, top: `${(yOf(temps[i]!) / H) * 46 + 12}px` }} data-on={hover === null || undefined}>
            {Math.round(temps[i]!)}°
          </span>
        ))}
        {marks.map((i) => (
          <i key={`d${i}`} className="nova-w-hours-dot" style={{ left: `${xPct(i)}%`, top: `${(yOf(temps[i]!) / H) * 46 + 16}px` }} aria-hidden />
        ))}
        {hover !== null && (
          <>
            <span className="nova-w-hours-cursor" style={{ left: `${xPct(hover)}%` }} aria-hidden />
            <i className="nova-w-hours-dot" data-hover style={{ left: `${xPct(hover)}%`, top: `${(yOf(temps[hover]!) / H) * 46 + 16}px`, background: tempColor(toCelsius(temps[hover]!, unit)) }} aria-hidden />
          </>
        )}
        {marks.map((i) => {
          const hour = hours[i]!;
          const Icon = describeDockWeather(hour.weatherCode, hour.isDay).icon;
          return (
            <span key={`i${i}`} className="nova-w-hours-icon" data-kind={weatherKind(hour.weatherCode, hour.isDay)} style={{ left: `${xPct(i)}%` }}>
              <Icon size={14} />
            </span>
          );
        })}
        {marks.map((i) => (
          <span key={`h${i}`} className="nova-w-hours-hour" data-now={i === 0 || undefined} data-day={(i > 0 && hourOf(hours[i]!) === 0) || undefined} style={{ left: `${xPct(i)}%` }}>
            {labelOf(i)}
          </span>
        ))}
      </div>
    </div>
  );
}

/** Rain in the next hour, with the next two hours' quarters as little bars. */
function RainLine({ forecast, now }: { forecast: Forecast; now: number }) {
  const outlook = rainOutlook(forecast, now);
  if (!outlook) return null;
  const offset = forecast.utcOffsetSeconds ?? 0;
  const quarters = (forecast.minutely ?? []).filter((q) => q.atMs > now).slice(0, 8);
  const wet = outlook.kind !== "dry";
  const Icon = outlook.snow && wet ? Snowflake : Umbrella;
  return (
    <div className="nova-w-rain" data-wet={wet || undefined}>
      <Icon size={14} />
      <span>{rainText(outlook, offset, now)}</span>
      {quarters.length >= 4 && quarters.some((q) => q.precipitation > 0) && (
        <span className="nova-w-rain-bars" title="Die nächsten zwei Stunden in Viertelstunden" aria-hidden>
          {quarters.map((q) => (
            <i key={q.atMs} style={{ height: `${Math.max(12, Math.min(100, (q.precipitation / 1.2) * 100))}%` }} data-wet={q.precipitation >= WET_MM || undefined} />
          ))}
        </span>
      )}
    </div>
  );
}

function WeatherCard({ preview }: DockWidgetProps) {
  const { place, data, failed } = useWeather(preview);
  const minute = useNow(60_000);
  if (!place) {
    return (
      <div className="nova-w-card">
        <CardHead icon={CloudSun} title="Wetter" />
        <p className="nova-w-empty">Für das Wetter braucht NOVA deinen Ort.</p>
        <Btn tone="primary" wide onClick={() => openLive(preview)}>
          <MapPin size={14} /> Ort in den Live-Infos wählen
        </Btn>
      </div>
    );
  }
  const now = data?.current;
  const described = now ? describeDockWeather(now.weatherCode, now.isDay) : null;
  const days = data?.daily.slice(0, 7) ?? [];
  const low = Math.min(...days.map((d) => d.min));
  const high = Math.max(...days.map((d) => d.max));
  const span = Math.max(1, high - low);
  const hours = upcomingHours(data?.hourly, minute);
  const today = days[0];
  return (
    <div className="nova-w-card nova-w-weather-card">
      <CardHead icon={MapPin} title={place.name}>
        {data && <span className="nova-w-weather-age">{new Date(data.fetchedAtMs).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })}</span>}
      </CardHead>
      {now && described ? (
        <div className="nova-w-weather-now" data-kind={weatherKind(now.weatherCode, now.isDay)}>
          <described.icon size={42} strokeWidth={1.6} />
          <b>{Math.round(now.temperature)}°</b>
          <span className="nova-w-stack">
            <span>{described.label}</span>
            <span className="nova-w-small nova-w-weather-feel">
              gefühlt {Math.round(now.apparentTemperature)}° · <Droplets size={11} /> {Math.round(now.humidity)} % · <Wind size={11} /> {Math.round(now.windSpeed)} {data?.windUnit}
            </span>
          </span>
          {today && (
            <span className="nova-w-stack nova-w-weather-hilo">
              <span>↑ {Math.round(today.max)}°</span>
              <span>↓ {Math.round(today.min)}°</span>
            </span>
          )}
        </div>
      ) : (
        <p className="nova-w-empty">{failed ? "Das Wetter ist gerade nicht zu bekommen." : "Einen Moment …"}</p>
      )}
      {data && <RainLine forecast={data} now={minute} />}
      {data && hours.length >= 2 && <HourlyChart hours={hours} offset={data.utcOffsetSeconds ?? 0} unit={data.temperatureUnit} nowTemperature={now?.temperature ?? null} now={minute} />}
      <ul className="nova-w-days">
        {days.map((day, i) => {
          const DayIcon = describeDockWeather(day.weatherCode).icon;
          return (
            <li key={day.date}>
              <span className="nova-w-days-name">{weekday(day.date, i)}</span>
              <DayIcon size={15} />
              <span className="nova-w-days-rain">{day.precipitationProbability !== null && day.precipitationProbability >= 20 ? `${day.precipitationProbability} %` : ""}</span>
              <span className="nova-w-days-min">{Math.round(day.min)}°</span>
              <span className="nova-w-days-range" aria-hidden>
                <i style={{ left: `${((day.min - low) / span) * 100}%`, right: `${((high - day.max) / span) * 100}%` }} />
              </span>
              <span className="nova-w-days-max">{Math.round(day.max)}°</span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

export const weatherWidget = defineWidget<Record<string, unknown>>({
  kind: "weather",
  name: "Wetter",
  description: "Jetzt, Stunde für Stunde und die nächsten sieben Tage – mit Regen in der nächsten Stunde.",
  category: "info",
  icon: CloudSun,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "temperatur regen vorhersage sonne stündlich schnee schirm",
  cardWidth: 300,
  network: true,
  Tile: WeatherTile,
  Card: WeatherCard,
});

// ---------------------------------------------------------------------------
// Sonne & Mond (berechnet, ohne Internet)
// ---------------------------------------------------------------------------

const rad = Math.PI / 180;

/** Sunrise and sunset at a place on the day of `date` (the sunrise equation); null in polar day or night. */
export function sunTimes(date: Date, latitude: number, longitude: number): { rise: number | null; set: number | null; noon: number } {
  const noon = Date.UTC(date.getFullYear(), date.getMonth(), date.getDate(), 12);
  const n = Math.round(noon / DAY + 2440587.5 - 2451545.0);
  const meanNoon = n - longitude / 360;
  const anomaly = (357.5291 + 0.98560028 * meanNoon) % 360;
  const center = 1.9148 * Math.sin(anomaly * rad) + 0.02 * Math.sin(2 * anomaly * rad) + 0.0003 * Math.sin(3 * anomaly * rad);
  const ecliptic = (anomaly + center + 180 + 102.9372) % 360;
  const transit = 2451545.0 + meanNoon + 0.0053 * Math.sin(anomaly * rad) - 0.0069 * Math.sin(2 * ecliptic * rad);
  const declination = Math.asin(Math.sin(ecliptic * rad) * Math.sin(23.4397 * rad));
  const cosHour = (Math.sin(-0.833 * rad) - Math.sin(latitude * rad) * Math.sin(declination)) / (Math.cos(latitude * rad) * Math.cos(declination));
  const toMs = (julian: number) => (julian - 2440587.5) * DAY;
  if (cosHour < -1 || cosHour > 1) return { rise: null, set: null, noon: toMs(transit) };
  const hour = Math.acos(cosHour) / rad;
  return { rise: toMs(transit - hour / 360), set: toMs(transit + hour / 360), noon: toMs(transit) };
}

const SYNODIC = 29.530588853;

/** How far the moon is through its cycle (0 new, 0.5 full) and how much of it is lit. */
export function moonPhase(at: number): { phase: number; lit: number; name: string; toFull: number } {
  const julian = at / DAY + 2440587.5;
  const age = (((julian - 2451550.26) % SYNODIC) + SYNODIC) % SYNODIC;
  const phase = age / SYNODIC;
  const lit = (1 - Math.cos(2 * Math.PI * phase)) / 2;
  const name =
    phase < 0.03 || phase > 0.97
      ? "Neumond"
      : phase < 0.22
        ? "Zunehmende Sichel"
        : phase < 0.28
          ? "Erstes Viertel"
          : phase < 0.47
            ? "Zunehmender Mond"
            : phase < 0.53
              ? "Vollmond"
              : phase < 0.72
                ? "Abnehmender Mond"
                : phase < 0.78
                  ? "Letztes Viertel"
                  : "Abnehmende Sichel";
  const toFull = ((0.5 - phase + 1) % 1) * SYNODIC;
  return { phase, lit, name, toFull };
}

/** The lit part of the moon at `phase`, for a disc of radius 10 around 12,12. */
export function moonPath(phase: number): string {
  const waxing = phase < 0.5;
  const k = Math.cos(2 * Math.PI * phase);
  const rx = Math.abs(k) * 10;
  const outer = waxing ? 1 : 0;
  const terminator = k > 0 ? (waxing ? 0 : 1) : waxing ? 1 : 0;
  return `M12 2 A10 10 0 0 ${outer} 12 22 A${rx.toFixed(2)} 10 0 0 ${terminator} 12 2 Z`;
}

function MoonDisc({ phase, size }: { phase: number; size: string }) {
  return (
    <svg className="nova-w-moon" viewBox="0 0 24 24" style={{ width: size, height: size }} aria-hidden>
      <circle cx="12" cy="12" r="10" className="nova-w-moon-dark" />
      <path d={moonPath(phase)} className="nova-w-moon-lit" />
    </svg>
  );
}

const clock = (ms: number | null) => (ms === null ? "–" : new Date(ms).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" }));
const hoursText = (ms: number) => {
  const minutes = Math.round(ms / 60_000);
  return `${Math.floor(minutes / 60)} Std. ${minutes % 60} Min.`;
};

function useSky() {
  const settings = useWeatherPlace();
  const place = settings.data?.place ?? null;
  const now = useNow(60_000);
  const sun = place ? sunTimes(new Date(now), place.latitude, place.longitude) : null;
  const up = sun?.rise !== null && sun?.rise !== undefined && sun.set !== null && now >= sun.rise && now < sun.set;
  return { place, now, sun, up, moon: moonPhase(now) };
}

function SkyTile({ size }: DockWidgetProps) {
  const { place, now, sun, up, moon } = useSky();
  const tomorrow = place && sun?.set !== null && sun && now >= (sun.set ?? 0) ? sunTimes(new Date(now + DAY), place.latitude, place.longitude) : null;
  const next = !sun ? null : up ? { label: "Untergang", at: sun.set } : sun.rise !== null && now < sun.rise ? { label: "Aufgang", at: sun.rise } : { label: "Aufgang", at: tomorrow?.rise ?? null };
  const progress = up && sun?.rise && sun.set ? (now - sun.rise) / (sun.set - sun.rise) : 0;
  return (
    <TileBox className="nova-w-sky" data-night={!up || undefined}>
      {up ? (
        <span className="nova-w-sun" style={{ "--sun": progress.toFixed(3) } as CSSProperties}>
          <i />
        </span>
      ) : (
        <MoonDisc phase={moon.phase} size="2em" />
      )}
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{place ? clock(next?.at ?? null) : "–"}</b>
          <span className="nova-w-small">{place ? next?.label : "Ort wählen"}</span>
        </span>
      )}
      {size === "l" && sun?.rise && sun.set && <span className="nova-w-small nova-w-sky-len">{hoursText(sun.set - sun.rise)} hell</span>}
    </TileBox>
  );
}

function SkyCard({ preview }: DockWidgetProps) {
  const { place, now, sun, up, moon } = useSky();
  if (!place || !sun) {
    return (
      <div className="nova-w-card">
        <CardHead icon={Sunrise} title="Sonne & Mond" />
        <p className="nova-w-empty">Sonnenauf- und -untergang rechnet NOVA für deinen Ort aus – ganz ohne Internet.</p>
        <Btn tone="primary" wide onClick={() => openLive(preview)}>
          <MapPin size={14} /> Ort in den Live-Infos wählen
        </Btn>
      </div>
    );
  }
  const length = sun.rise !== null && sun.set !== null ? sun.set - sun.rise : null;
  const t = sun.rise !== null && sun.set !== null ? Math.min(1, Math.max(0, (now - sun.rise) / (sun.set - sun.rise))) : 0.5;
  const x = 12 + t * 176;
  const y = 74 - Math.sin(t * Math.PI) * 58;
  return (
    <div className="nova-w-card nova-w-sky-card">
      <CardHead icon={Sunrise} title={`Sonne & Mond · ${place.name}`} />
      <svg className="nova-w-arc" viewBox="0 0 200 92" aria-hidden>
        <defs>
          <linearGradient id="nova-w-arc-sky" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#fbbf24" stopOpacity="0.22" />
            <stop offset="1" stopColor="#fbbf24" stopOpacity="0" />
          </linearGradient>
        </defs>
        <path d="M12 74 Q100 -42 188 74" fill="url(#nova-w-arc-sky)" stroke="rgb(255 255 255 / 0.25)" strokeDasharray="3 4" />
        <line x1="4" y1="74" x2="196" y2="74" stroke="rgb(255 255 255 / 0.25)" />
        {up && <circle cx={x} cy={y} r="7" className="nova-w-arc-sun" />}
      </svg>
      <div className="nova-w-sky-times">
        <span>
          <Sunrise size={14} /> {clock(sun.rise)}
        </span>
        <span className="nova-w-small">{length !== null ? `${hoursText(length)} Tag` : "Polartag oder -nacht"}</span>
        <span>
          <Sunset size={14} /> {clock(sun.set)}
        </span>
      </div>
      <p className="nova-w-foot">{up && sun.set ? `Noch ${hoursText(sun.set - now)} hell.` : sun.rise && now < sun.rise ? `Aufgang in ${hoursText(sun.rise - now)}.` : "Die Sonne ist untergegangen."}</p>
      <div className="nova-w-moon-row">
        <MoonDisc phase={moon.phase} size="44px" />
        <span className="nova-w-stack">
          <b>{moon.name}</b>
          <span className="nova-w-small">
            {Math.round(moon.lit * 100)} % beleuchtet · {moon.name === "Vollmond" ? "heute Vollmond" : `Vollmond in ${Math.round(moon.toFull)} T.`}
          </span>
        </span>
        <Moon size={14} className="nova-w-moon-mark" aria-hidden />
      </div>
    </div>
  );
}

export const skyWidget = defineWidget<Record<string, unknown>>({
  kind: "sky",
  name: "Sonne & Mond",
  description: "Sonnenauf- und -untergang am Bogen und die Mondphase – berechnet, ohne Internet.",
  category: "info",
  icon: Sunrise,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "sonnenaufgang sonnenuntergang mondphase vollmond tageslicht",
  cardWidth: 290,
  Tile: SkyTile,
  Card: SkyCard,
});
