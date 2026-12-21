import { Disc3, Music2, Pause, Play, RotateCcw, RotateCw, SkipBack, SkipForward, Timer } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { type MediaState } from "@/features/media/api";
import { type Media, useMedia } from "@/features/island/hooks";
import { callNative, isDesktop } from "@/lib/native";
import { Btn, CardHead, Chips, Ring, TileBox } from "../../kit";
import { formatSpan, useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { playedAt } from "../media";
import "./seekbar-artwork.css";

const clamp01 = (v: number) => Math.min(1, Math.max(0, Number.isFinite(v) ? v : 0));

/** For the gallery's pictures and the studio: a song that is never played. */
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

/** What plays right now (Windows' media session); in a picture a sample. */
function useSong(preview: boolean): Media {
  const live = useMedia(!preview && isDesktop());
  return preview ? { state: { ...SAMPLE_TRACK, sampledAtMs: Date.now() }, artwork: null } : live;
}

function control(action: "toggle" | "next" | "previous", preview: boolean) {
  if (!preview && isDesktop()) void callNative("media_control", { action }).catch(() => {});
}

/** The cover, or while there is none a soft colour with a note. */
function Cover({ src, sample }: { src: string | null; sample?: boolean }) {
  return src ? <img src={src} alt="" draggable={false} /> : <span className="pk-seekbar-artwork-blank" data-sample={sample || undefined}>{<Music2 size="38%" strokeWidth={1.8} />}</span>;
}

// ---------------------------------------------------------------------------
// Song-Fortschritt
// ---------------------------------------------------------------------------

interface SeekConfig {
  /** The tile counts down what is left instead of up. */
  remaining: boolean;
}

function SeekTile({ size, preview, config }: DockWidgetProps<SeekConfig>) {
  const { state } = useSong(preview);
  const playing = state?.status === "playing";
  // Once a second, and only while a song runs: the tile is a clock then.
  const now = useNow(1000, playing && !preview);
  const position = playedAt(state, now);
  const duration = state?.durationMs ?? null;
  const timeline = position !== null && duration ? { position, duration } : null;
  const progress = timeline ? clamp01(timeline.position / timeline.duration) : 0;
  const label = timeline ? (config.remaining ? `−${formatSpan(timeline.duration - timeline.position)}` : formatSpan(timeline.position)) : "–:––";
  const total = timeline ? formatSpan(timeline.duration) : "";
  const idle = !state;

  if (size === "l") {
    return (
      <TileBox className="pk-seekbar-artwork-seek pk-seekbar-artwork-seek-l" tone={idle ? "idle" : undefined}>
        <span className="pk-seekbar-artwork-seek-top">
          <b className="nova-w-mid">{state?.title ?? "Nichts läuft"}</b>
          {state?.artist && <span className="nova-w-small">{state.artist}</span>}
        </span>
        <span className="pk-seekbar-artwork-line" data-playing={playing || undefined} aria-hidden>
          <i style={{ transform: `scaleX(${progress.toFixed(4)})` }} />
        </span>
        <span className="pk-seekbar-artwork-times">
          <span>{label}</span>
          <span>{timeline ? (config.remaining ? total : `−${formatSpan(timeline.duration - timeline.position)}`) : ""}</span>
        </span>
      </TileBox>
    );
  }

  const small = timeline && timeline.duration >= 3_600_000 ? `${Math.round(progress * 100)}%` : label;
  return (
    <TileBox tone={idle ? "idle" : undefined}>
      <Ring value={progress} size={size === "s" ? 3.05 : 2.8} width={3.4}>
        {idle ? <Timer size="1.15em" /> : <span className="pk-seekbar-artwork-ring-time">{size === "s" ? small : `${Math.round(progress * 100)}%`}</span>}
      </Ring>
      {size === "m" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{idle ? "–" : label}</b>
          <span className="nova-w-small">{idle ? "Song-Fortschritt" : timeline ? `von ${total}` : "Läuft"}</span>
        </span>
      )}
    </TileBox>
  );
}

/** The song's position: a line to drag, where the player lets it. */
function Track({ position, duration, canSeek, onSeek }: { position: number; duration: number; canSeek: boolean; onSeek: (ms: number) => void }) {
  const rail = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const at = (clientX: number) => {
    const box = rail.current?.getBoundingClientRect();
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
    <div className="pk-seekbar-artwork-track" data-can={canSeek || undefined} data-dragging={drag !== null || undefined}>
      <div
        ref={rail}
        className="pk-seekbar-artwork-hit"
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
        <span className="pk-seekbar-artwork-rail">
          <i style={{ width: percent }} />
        </span>
        {canSeek && <b style={{ left: percent }} />}
      </div>
    </div>
  );
}

function SeekCard({ preview, config, setConfig }: DockWidgetProps<SeekConfig>) {
  const { state, artwork } = useSong(preview);
  const playing = state?.status === "playing";
  const now = useNow(500, playing && !preview);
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
    if (!state || !canSeek || !duration) return;
    const to = Math.min(duration, Math.max(0, Math.round(ms)));
    setJump({ to, at: Date.now(), title: state.title });
    if (!preview && isDesktop()) void callNative("media_seek", { positionMs: to }).catch(() => setJump(null));
  };
  const timeline = position !== null && duration ? { position, duration } : null;
  return (
    <div className="nova-w-card pk-seekbar-artwork-card">
      <CardHead icon={Timer} title="Song-Fortschritt" />
      {state ? (
        <>
          <div className="pk-seekbar-artwork-now">
            <span className="pk-seekbar-artwork-thumb" data-playing={playing || undefined}>
              <Cover src={artwork} sample={preview} />
            </span>
            <span className="nova-w-stack">
              <b className="nova-w-mid">{state.title}</b>
              <span className="nova-w-small">{[state.artist, state.album].filter(Boolean).join(" · ")}</span>
            </span>
          </div>
          {timeline ? (
            <div className="pk-seekbar-artwork-clock">
              <b>{formatSpan(timeline.position)}</b>
              <span>von {formatSpan(timeline.duration)}</span>
              <span className="pk-seekbar-artwork-left">−{formatSpan(Math.max(0, timeline.duration - timeline.position))}</span>
              <Track position={timeline.position} duration={timeline.duration} canSeek={canSeek} onSeek={seek} />
            </div>
          ) : (
            <p className="nova-w-empty">Dieser Player meldet keine Laufzeit, zum Beispiel bei einem Livestream.</p>
          )}
          <div className="nova-w-row nova-w-row-center">
            <Btn label="10 Sekunden zurück" round disabled={!canSeek} onClick={() => position !== null && seek(position - 10_000)}>
              <RotateCcw size={15} />
            </Btn>
            <Btn label="Voriger Titel" round disabled={!state.canPrevious} onClick={() => control("previous", preview)}>
              <SkipBack size={16} fill="currentColor" />
            </Btn>
            <Btn tone="primary" round label={playing ? "Pause" : "Abspielen"} disabled={!state.canPlayPause} onClick={() => control("toggle", preview)}>
              {playing ? <Pause size={18} fill="currentColor" /> : <Play size={18} fill="currentColor" />}
            </Btn>
            <Btn label="Nächster Titel" round disabled={!state.canNext} onClick={() => control("next", preview)}>
              <SkipForward size={16} fill="currentColor" />
            </Btn>
            <Btn label="10 Sekunden vor" round disabled={!canSeek} onClick={() => position !== null && seek(position + 10_000)}>
              <RotateCw size={15} />
            </Btn>
          </div>
          <Chips
            label="Zeit in der Kachel"
            value={config.remaining ? "remaining" : "elapsed"}
            options={[
              { value: "elapsed", label: "Vergangen" },
              { value: "remaining", label: "Verbleibend" },
            ]}
            onChange={(value) => setConfig({ remaining: value === "remaining" })}
          />
          <p className="nova-w-foot">{canSeek ? "Zieh die Linie oder nutz die Pfeiltasten (±5 s)." : "Dieser Player lässt kein Springen zu."}</p>
        </>
      ) : (
        <p className="nova-w-empty">Gerade spielt nichts. Starte Musik, ein Video oder einen Podcast – hier springst du dann zu jeder Stelle.</p>
      )}
    </div>
  );
}

export const seekbarWidget = defineWidget<SeekConfig>({
  kind: "seekbar",
  name: "Song-Fortschritt",
  description: "Wie weit das laufende Lied ist – mit Ring in der Kachel und Springen an jede Stelle.",
  category: "media",
  icon: Timer,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { remaining: false },
  keywords: "musik song lied fortschritt position spulen springen zeit restzeit laufzeit spotify player seek",
  cardWidth: 300,
  Tile: SeekTile,
  Card: SeekCard,
});

// ---------------------------------------------------------------------------
// Cover
// ---------------------------------------------------------------------------

interface ArtworkConfig {
  /** Title and artist over the cover in the wider tiles. */
  caption: boolean;
}

function ArtworkTile({ size, preview, config }: DockWidgetProps<ArtworkConfig>) {
  const { state, artwork } = useSong(preview);
  const caption: ReactNode =
    size !== "s" && config.caption && state ? (
      <span className="pk-seekbar-artwork-caption">
        <b>{state.title}</b>
        {state.artist && <span>{state.artist}</span>}
      </span>
    ) : null;
  return (
    <TileBox className="pk-seekbar-artwork-tile" tone={state ? undefined : "idle"}>
      <span className="pk-seekbar-artwork-fill" data-playing={state?.status === "playing" || undefined}>
        <Cover src={artwork} sample={preview} />
      </span>
      {caption}
    </TileBox>
  );
}

function ArtworkCard({ preview, config, setConfig }: DockWidgetProps<ArtworkConfig>) {
  const { state, artwork } = useSong(preview);
  const playing = state?.status === "playing";
  return (
    <div className="nova-w-card pk-seekbar-artwork-card pk-seekbar-artwork-art-card">
      {artwork && <span className="pk-seekbar-artwork-backdrop" style={{ backgroundImage: `url("${artwork}")` } as CSSProperties} aria-hidden />}
      <CardHead icon={Disc3} title="Cover" />
      {state ? (
        <>
          <button type="button" className="pk-seekbar-artwork-big" data-playing={playing || undefined} aria-label={playing ? "Pause" : "Abspielen"} disabled={!state.canPlayPause} onClick={() => control("toggle", preview)}>
            <Cover src={artwork} sample={preview} />
            <span className="pk-seekbar-artwork-big-state">{playing ? <Pause size={26} fill="currentColor" /> : <Play size={26} fill="currentColor" />}</span>
          </button>
          <div className="pk-seekbar-artwork-meta">
            <b>{state.title}</b>
            <span>{state.artist}</span>
            {state.album && <span className="pk-seekbar-artwork-album">{state.album}</span>}
          </div>
          <div className="nova-w-row nova-w-row-center">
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
          <Chips
            label="Titel auf der Kachel"
            value={config.caption ? "on" : "off"}
            options={[
              { value: "on", label: "Titel zeigen" },
              { value: "off", label: "Nur Cover" },
            ]}
            onChange={(value) => setConfig({ caption: value === "on" })}
          />
          {!artwork && !preview && <p className="nova-w-foot">Dieser Player liefert kein Cover.</p>}
        </>
      ) : (
        <p className="nova-w-empty">Gerade spielt nichts. Sobald ein Lied läuft, siehst du hier sein Cover groß.</p>
      )}
    </div>
  );
}

export const artworkWidget = defineWidget<ArtworkConfig>({
  kind: "artwork",
  name: "Cover",
  description: "Das Albumcover des laufenden Lieds, groß in der Kachel und in der Karte.",
  category: "media",
  icon: Disc3,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { caption: true },
  keywords: "musik album cover albumcover bild spotify song lied artwork plattencover player",
  cardWidth: 300,
  Tile: ArtworkTile,
  Card: ArtworkCard,
});
