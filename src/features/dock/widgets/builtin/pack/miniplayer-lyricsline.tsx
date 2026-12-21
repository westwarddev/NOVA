import { useQuery } from "@tanstack/react-query";
import { MicVocal, Music2, Pause, Play, SkipBack, SkipForward } from "lucide-react";
import { type CSSProperties, type MouseEvent, type ReactNode } from "react";
import { currentLine, type LyricLine, type MediaState } from "@/features/media/api";
import { type Media, useMedia } from "@/features/island/hooks";
import { callNative } from "@/lib/native";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { formatSpan, useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { playedAt } from "../media";
import "./miniplayer-lyricsline.css";

const P = "pk-miniplayer-lyricsline";
const clamp01 = (v: number) => Math.min(1, Math.max(0, Number.isFinite(v) ? v : 0));

/** For the gallery's pictures while nothing plays. */
const SAMPLE: MediaState = {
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

const SAMPLE_LINES: LyricLine[] = ["Die Stadt schläft langsam ein", "Ein Licht noch auf dem Dach", "Wir tanzen durch die Sommernacht", "Bis der Morgen uns erreicht", "Und niemand schaut auf die Uhr"].map((text, i) => ({ atMs: 70_000 + i * 6_000, text }));

/** What plays; in a picture with nothing playing, a sample. */
function usePlaying(preview: boolean): Media {
  const live = useMedia(!preview);
  return preview && !live.state ? { state: { ...SAMPLE, sampledAtMs: Date.now() }, artwork: null } : live;
}

function control(action: "toggle" | "next" | "previous", preview: boolean) {
  if (!preview) void callNative("media_control", { action }).catch(() => {});
}

/** A button inside a tile: it doesn't open the card. In a picture only its look. */
function TileButton({ preview, label, main, onClick, children }: { preview: boolean; label: string; main?: boolean; onClick: () => void; children: ReactNode }) {
  if (preview)
    return (
      <span className={`${P}-tilebtn`} data-main={main || undefined}>
        {children}
      </span>
    );
  return (
    <button
      type="button"
      className={`${P}-tilebtn`}
      data-main={main || undefined}
      aria-label={label}
      title={label}
      onClick={(event: MouseEvent) => {
        event.stopPropagation();
        onClick();
      }}
    >
      {children}
    </button>
  );
}

// ---------------------------------------------------------------------------
// Mini-Player
// ---------------------------------------------------------------------------

interface MiniConfig {
  cover: "an" | "aus";
}

function Cover({ media, playing, badge }: { media: Media; playing: boolean; badge: boolean }) {
  return (
    <span className={`${P}-cover`}>
      {media.artwork ? <img src={media.artwork} alt="" draggable={false} /> : <Music2 size="1.3em" />}
      {badge && media.state && <span className={`${P}-badge`}>{playing ? <Pause size="0.7em" fill="currentColor" /> : <Play size="0.7em" fill="currentColor" />}</span>}
    </span>
  );
}

function MiniTile({ size, preview, config }: DockWidgetProps<MiniConfig>) {
  const media = usePlaying(preview);
  const state = media.state;
  const playing = state?.status === "playing";
  const position = playedAt(state, Date.now());
  const progress = position !== null && state?.durationMs ? clamp01(position / state.durationMs) : null;
  const showCover = size === "s" || config.cover !== "aus";
  return (
    <TileBox tone={state ? undefined : "idle"}>
      {showCover && <Cover media={media} playing={playing} badge={size === "s"} />}
      {size !== "s" && (
        <span className={`nova-w-stack ${P}-text`}>
          <b className="nova-w-mid">{state?.title ?? "Nichts läuft"}</b>
          <span className="nova-w-small">{state?.artist || (state ? "" : "Gerade ist es still")}</span>
        </span>
      )}
      {size !== "s" && state && (
        <span className={`${P}-buttons`}>
          {size === "l" && state.canPrevious && (
            <TileButton preview={preview} label="Voriger Titel" onClick={() => control("previous", preview)}>
              <SkipBack size="1em" fill="currentColor" />
            </TileButton>
          )}
          <TileButton preview={preview} label={playing ? "Pause" : "Abspielen"} main onClick={() => control("toggle", preview)}>
            {playing ? <Pause size="1em" fill="currentColor" /> : <Play size="1em" fill="currentColor" />}
          </TileButton>
          {size === "l" && state.canNext && (
            <TileButton preview={preview} label="Nächster Titel" onClick={() => control("next", preview)}>
              <SkipForward size="1em" fill="currentColor" />
            </TileButton>
          )}
        </span>
      )}
      {size !== "s" && progress !== null && <span key={state?.title} className={`${P}-line`} data-playing={playing || undefined} style={{ "--p": progress.toFixed(4) } as CSSProperties} aria-hidden />}
    </TileBox>
  );
}

function MiniCard({ preview, config, setConfig }: DockWidgetProps<MiniConfig>) {
  const media = usePlaying(preview);
  const state = media.state;
  const playing = state?.status === "playing";
  const now = useNow(1000, playing && !preview);
  const position = playedAt(state, now);
  const duration = state?.durationMs ?? null;
  const progress = position !== null && duration ? clamp01(position / duration) : 0;
  return (
    <div className={`${P}-card`}>
      <CardHead icon={Music2} title="Mini-Player" />
      {state ? (
        <>
          <div className={`${P}-hero`}>
            {config.cover !== "aus" && <span className={`${P}-art`}>{media.artwork ? <img src={media.artwork} alt="" draggable={false} /> : <Music2 size={26} />}</span>}
            <span className={`${P}-title`}>
              <b>{state.title}</b>
              <span>{state.artist || state.album || "Unbekannter Künstler"}</span>
            </span>
          </div>
          {duration !== null && position !== null && (
            <>
              <div className={`${P}-bar`} aria-hidden>
                <i style={{ width: `${(progress * 100).toFixed(1)}%` }} />
              </div>
              <div className={`${P}-times`}>
                <span>{formatSpan(position)}</span>
                <span>{formatSpan(duration)}</span>
              </div>
            </>
          )}
          <div className={`${P}-row`}>
            <Btn round label="Voriger Titel" disabled={!state.canPrevious} onClick={() => control("previous", preview)}>
              <SkipBack size={16} fill="currentColor" />
            </Btn>
            <Btn round tone="primary" label={playing ? "Pause" : "Abspielen"} disabled={!state.canPlayPause} onClick={() => control("toggle", preview)}>
              {playing ? <Pause size={16} fill="currentColor" /> : <Play size={16} fill="currentColor" />}
              {playing ? "Pause" : "Abspielen"}
            </Btn>
            <Btn round label="Nächster Titel" disabled={!state.canNext} onClick={() => control("next", preview)}>
              <SkipForward size={16} fill="currentColor" />
            </Btn>
          </div>
        </>
      ) : (
        <p className={`${P}-note`}>Es läuft nichts. Starte Musik, ein Video oder einen Podcast – hier erscheint es dann.</p>
      )}
      <Chips<"an" | "aus"> label="Cover" value={config.cover} options={[{ value: "an", label: "Cover an" }, { value: "aus", label: "Cover aus" }]} onChange={(cover) => setConfig({ cover })} />
    </div>
  );
}

export const miniPlayerWidget = defineWidget<MiniConfig>({
  kind: "miniplayer",
  name: "Mini-Player kompakt",
  description: "Titel, Künstler und Play, Pause, Weiter – klein und direkt in der Leiste.",
  category: "media",
  icon: Music2,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { cover: "an" },
  keywords: "musik spotify song titel play pause weiter zurück skip player medien cover youtube podcast",
  cardWidth: 290,
  Tile: MiniTile,
  Card: MiniCard,
});

// ---------------------------------------------------------------------------
// Songtext-Zeile
// ---------------------------------------------------------------------------

interface LyricsConfig {
  next: "an" | "aus";
}

interface LyricsNow {
  media: Media;
  lines: LyricLine[];
  synced: boolean;
  /** The current line's index (-1: before the first). */
  index: number;
  loading: boolean;
}

/** The song's text from LRCLIB, and where in it the song is. Asked only for a real song. */
function useLyricsNow(preview: boolean, tick: number): LyricsNow {
  const media = usePlaying(preview);
  const state = media.state;
  const query = useQuery({
    queryKey: ["dock", "lyrics", state?.title ?? "", state?.artist ?? ""],
    queryFn: () => callNative<LyricLine[]>("media_lyrics", { title: state?.title ?? "", artist: state?.artist ?? "", durationMs: state?.durationMs ?? null }),
    enabled: !preview && !!state && state.title !== "",
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 30 * 60_000,
    retry: false,
  });
  const lines = preview ? SAMPLE_LINES : (query.data ?? []);
  const synced = lines.length > 0 && lines[0]!.atMs !== null;
  const playing = state?.status === "playing";
  const now = useNow(tick, !preview && synced && playing);
  const position = playedAt(state, preview ? Date.now() : now);
  const index = synced && position !== null ? currentLine(lines, position) : -1;
  return { media, lines, synced, index, loading: !preview && query.isLoading };
}

const lineText = (line: LyricLine | undefined) => line?.text.trim() || "♪";

function LyricsTile({ size, preview, config }: DockWidgetProps<LyricsConfig>) {
  const { media, lines, synced, index, loading } = useLyricsNow(preview, 1000);
  const state = media.state;
  const current = index >= 0 ? lines[index] : undefined;
  const upcoming = index + 1 < lines.length ? lines[index + 1] : undefined;
  let body: ReactNode;
  if (!state) body = <span className={`${P}-note-tile`}>Nichts läuft</span>;
  else if (loading) body = <span className={`${P}-note-tile`}>Suche Songtext …</span>;
  else if (!lines.length) body = <span className={`${P}-note-tile`}>Kein Songtext für {state.title}</span>;
  else if (!synced) body = <span className={`${P}-note-tile`}>Songtext ohne Zeitmarken</span>;
  else {
    const withNext = size === "l" && config.next !== "aus" && upcoming !== undefined;
    body = (
      <span key={index} className={`${P}-now`} data-two={withNext || undefined}>
        <b>{index < 0 ? "♪" : lineText(current)}</b>
        {withNext && <span>{lineText(upcoming)}</span>}
      </span>
    );
  }
  return (
    <TileBox tone={state && lines.length ? undefined : "idle"}>
      <MicVocal size="1.4em" style={{ flex: "none", color: "var(--dock-accent)" }} aria-hidden />
      {size !== "s" && body}
    </TileBox>
  );
}

function LyricsCard({ preview, config, setConfig }: DockWidgetProps<LyricsConfig>) {
  const { media, lines, synced, index, loading } = useLyricsNow(preview, 500);
  const state = media.state;
  const seek = (ms: number | null) => {
    if (!preview && ms !== null) void callNative("media_seek", { positionMs: Math.round(ms) }).catch(() => {});
  };
  let body: ReactNode;
  if (!state) body = <p className={`${P}-note`}>Es läuft nichts. Sobald ein Lied spielt, siehst du hier die aktuelle Zeile.</p>;
  else if (loading) body = <p className={`${P}-note`}>Suche den Songtext …</p>;
  else if (!lines.length) body = <p className={`${P}-note`}>Für diesen Titel gibt es keinen Songtext in der freien Datenbank LRCLIB.</p>;
  else if (!synced) body = <p className={`${P}-note`}>Dieser Songtext hat keine Zeitmarken, die Zeile kann nicht mitlaufen.</p>;
  else {
    const from = Math.max(0, Math.min(index - 2, lines.length - 5));
    const shown = lines.slice(from, from + 5);
    body = (
      <div className={`${P}-lines`}>
        {shown.map((line, k) => {
          const i = from + k;
          const props = { "data-current": i === index || undefined, "data-far": Math.abs(i - index) > 1 || undefined };
          return state.canSeek && !preview ? (
            <button key={i} type="button" {...props} onClick={() => seek(line.atMs)}>
              {lineText(line)}
            </button>
          ) : (
            <p key={i} {...props}>
              {lineText(line)}
            </p>
          );
        })}
      </div>
    );
  }
  return (
    <div className={`${P}-card`}>
      <CardHead icon={MicVocal} title="Songtext-Zeile">
        {state ? `${state.title}${state.artist ? ` · ${state.artist}` : ""}` : null}
      </CardHead>
      {body}
      <Chips<"an" | "aus"> label="Nächste Zeile in der Leiste" value={config.next} options={[{ value: "an", label: "Nächste Zeile zeigen" }, { value: "aus", label: "Nur aktuelle" }]} onChange={(next) => setConfig({ next })} />
    </div>
  );
}

export const lyricsLineWidget = defineWidget<LyricsConfig>({
  kind: "lyricsline",
  name: "Songtext-Zeile",
  description: "Die Zeile des Liedtexts, die gerade gesungen wird – direkt in der Leiste.",
  category: "media",
  icon: MicVocal,
  sizes: ["s", "m", "l"],
  defaultSize: "l",
  defaults: { next: "an" },
  keywords: "songtext lyrics text lied karaoke zeile mitsingen musik spotify lrclib untertitel",
  cardWidth: 300,
  Tile: LyricsTile,
  Card: LyricsCard,
});
