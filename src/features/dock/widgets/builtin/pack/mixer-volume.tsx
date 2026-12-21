import { useQuery } from "@tanstack/react-query";
import { SlidersVertical, Volume2, VolumeX } from "lucide-react";
import { useRef, useState, type CSSProperties, type ReactNode, type WheelEvent } from "react";
import { VolumeLevel } from "@/components/icons";
import { callNative, isDesktop } from "@/lib/native";
import { useDockApps } from "../../context";
import { CardHead, Chips, Ring, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import { TileButton, useLatestSender } from "../extra";
import { mixerName } from "../media";
import "./mixer-volume.css";

// Lautstärke (the big slider, the mute button, the mouse wheel) and Lautstärkemixer (one slider
// per program). Rust: media_volume / media_volume_set and media_mixer / media_mixer_set. A picture
// (`preview`) shows sample data and calls nothing native.

interface VolumeState {
  level: number;
  muted: boolean;
}
interface MixerApp {
  name: string;
  level: number;
  muted: boolean;
}
interface Change {
  level?: number;
  muted?: boolean;
}

const clamp01 = (value: number) => Math.min(1, Math.max(0, Number.isFinite(value) ? value : 0));
const percent = (level: number) => Math.round(clamp01(level) * 100);
const live = (preview: boolean) => !preview && isDesktop();

const SAMPLE_VOLUME: VolumeState = { level: 0.62, muted: false };
const SAMPLE_APPS: MixerApp[] = [
  { name: "spotify", level: 0.8, muted: false },
  { name: "chrome", level: 0.55, muted: false },
  { name: "discord", level: 1, muted: true },
  { name: "system sounds", level: 0.4, muted: false },
];

/** The system volume: Windows' reading, a change made here shown at once. */
function useMasterVolume(preview: boolean, fast: boolean) {
  const query = useQuery({ queryKey: ["dock", "pk-volume"], queryFn: () => callNative<VolumeState>("media_volume"), enabled: live(preview), refetchInterval: fast ? 2500 : 10_000, retry: false });
  const [mine, setMine] = useState<(Change & { at: number }) | null>(null);
  const send = useLatestSender<VolumeState>((_, state) => callNative("media_volume_set", { level: state.level, muted: state.muted }));
  const base = preview ? SAMPLE_VOLUME : (query.data ?? null);
  const fresh = mine && (preview || Date.now() - mine.at < 2500) ? mine : null;
  const volume: VolumeState | null = base ? { level: fresh?.level ?? base.level, muted: fresh?.muted ?? base.muted } : null;
  const change = (patch: Change) => {
    if (!volume) return;
    const next: VolumeState = { level: patch.level !== undefined ? clamp01(patch.level) : volume.level, muted: patch.muted ?? volume.muted };
    setMine({ level: next.level, muted: next.muted, at: Date.now() });
    if (live(preview)) send("volume", next);
  };
  return { volume, change, failed: !preview && query.isError };
}

const STEPS: readonly { value: number; label: string }[] = [
  { value: 2, label: "2 %" },
  { value: 5, label: "5 %" },
  { value: 10, label: "10 %" },
];
const PRESETS: readonly { value: number; label: string }[] = [
  { value: 0, label: "0" },
  { value: 25, label: "25" },
  { value: 50, label: "50" },
  { value: 75, label: "75" },
  { value: 100, label: "100" },
];

interface VolumeConfig {
  step: number;
}
const stepOf = (config: VolumeConfig) => (STEPS.some((s) => s.value === config.step) ? config.step : 5) / 100;

/** The wheel over something: up is louder. */
function wheelChange(event: WheelEvent, volume: VolumeState, step: number, change: (patch: Change) => void) {
  event.stopPropagation();
  change({ level: volume.level + (event.deltaY < 0 ? step : -step), ...(volume.muted ? { muted: false } : {}) });
}

// ===========================================================================
// Lautstärke
// ===========================================================================

function VolumeTile({ preview, size, config }: DockWidgetProps<VolumeConfig>) {
  const { volume, change } = useMasterVolume(preview, false);
  const step = stepOf(config);
  const level = volume ? percent(volume.level) : null;
  const muted = volume?.muted ?? false;
  return (
    <TileBox className="pk-mixer-volume-tile" tone={muted ? "idle" : undefined}>
      <span className="nova-w-fill" onWheel={(event) => !preview && volume && wheelChange(event, volume, step, change)}>
        <Ring value={volume && !muted ? volume.level : 0} size={size === "s" ? 3.05 : 2.9} width={3.2}>
          <VolumeLevel level={volume?.level ?? 0} muted={muted} size={17} />
        </Ring>
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-mid">{level === null ? "–" : muted ? "stumm" : `${level} %`}</b>
            <span className="nova-w-small">Lautstärke</span>
          </span>
        )}
        {size === "l" && volume && (
          <TileButton preview={preview} label={muted ? "Ton an" : "Stumm"} className="pk-mixer-volume-tilemute" onClick={() => change({ muted: !muted })}>
            {muted ? <VolumeX size="1.1em" /> : <Volume2 size="1.1em" />}
          </TileButton>
        )}
      </span>
    </TileBox>
  );
}

function VolumeCard({ preview, config, setConfig }: DockWidgetProps<VolumeConfig>) {
  const { volume, change, failed } = useMasterVolume(preview, true);
  const step = stepOf(config);
  const level = volume ? percent(volume.level) : 0;
  const muted = volume?.muted ?? false;
  return (
    <div className="nova-w-card pk-mixer-volume-card" onWheel={(event) => !preview && volume && wheelChange(event, volume, step, change)}>
      <CardHead icon={Volume2} title="Lautstärke" />
      {!volume ? (
        <p className="nova-w-empty">{failed ? "Windows antwortet gerade nicht." : "Einen Moment …"}</p>
      ) : (
        <>
          <div className="pk-mixer-volume-hero">
            <button type="button" className="pk-mixer-volume-bigmute" data-on={muted || undefined} aria-pressed={muted} aria-label={muted ? "Ton an" : "Stumm"} title={muted ? "Ton an" : "Stumm"} onClick={() => change({ muted: !muted })}>
              <VolumeLevel level={volume.level} muted={muted} size={26} />
            </button>
            <span className="pk-mixer-volume-number" data-muted={muted || undefined}>
              <b>{muted ? "stumm" : level}</b>
              {!muted && <span>%</span>}
            </span>
          </div>
          <input
            type="range"
            className="pk-mixer-volume-big"
            min={0}
            max={100}
            value={level}
            data-muted={muted || undefined}
            aria-label="Lautstärke"
            style={{ "--fill": `${muted ? 0 : level}%` } as CSSProperties}
            onChange={(event) => change({ level: Number(event.target.value) / 100, ...(muted ? { muted: false } : {}) })}
          />
          <Chips label="Lautstärke direkt wählen" value={PRESETS.some((p) => p.value === level) ? level : null} options={PRESETS} onChange={(value) => change({ level: value / 100, ...(muted ? { muted: false } : {}) })} />
        </>
      )}
      <div className="pk-mixer-volume-settings">
        <span>Mausrad-Schritt</span>
        <Chips label="Mausrad-Schritt" value={Math.round(step * 100)} options={STEPS} onChange={(value) => setConfig({ step: value })} />
      </div>
      <p className="nova-w-foot">Mausrad auf der Kachel oder hier stellt die Lautstärke.</p>
    </div>
  );
}

export const volumeWidget = defineWidget<VolumeConfig>({
  kind: "volume",
  name: "Lautstärke",
  description: "Großer Regler, Stumm-Knopf und Mausrad für die Lautstärke deines PCs.",
  category: "media",
  icon: Volume2,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { step: 5 },
  keywords: "lautstärke volume ton sound laut leise stumm mute regler mausrad lautsprecher audio",
  cardWidth: 290,
  Tile: VolumeTile,
  Card: VolumeCard,
});

// ===========================================================================
// Lautstärkemixer
// ===========================================================================

interface MixerConfig {
  sort: "name" | "level";
}
const SORTS = [
  { value: "name", label: "Name" },
  { value: "level", label: "Lautstärke" },
] as const;

/** The programs' own volumes. Changes go out one after another per program, merged; the slider shows them at once. */
function useMixerApps(preview: boolean, fast: boolean, sort: "name" | "level") {
  const query = useQuery({ queryKey: ["dock", "pk-mixer"], queryFn: () => callNative<MixerApp[]>("media_mixer"), enabled: live(preview), refetchInterval: fast ? 3000 : 8000, retry: false });
  const [changed, setChanged] = useState<Record<string, Change & { at: number }>>({});
  const queues = useRef(new Map<string, { busy: boolean; next: Change | null }>());
  const change = (name: string, patch: Change) => {
    setChanged((now) => ({ ...now, [name]: { ...now[name], ...patch, at: Date.now() } }));
    if (!live(preview)) return;
    const queue = queues.current.get(name) ?? { busy: false, next: null };
    queue.next = { ...queue.next, ...patch };
    queues.current.set(name, queue);
    if (queue.busy) return;
    queue.busy = true;
    void (async () => {
      while (queue.next) {
        const next = queue.next;
        queue.next = null;
        await callNative("media_mixer_set", { name, ...next }).catch(() => {});
      }
      queue.busy = false;
    })();
  };
  const list = (preview ? SAMPLE_APPS : (query.data ?? [])).map((app) => {
    const mine = changed[app.name];
    return mine && (preview || Date.now() - mine.at < 3500) ? { ...app, level: mine.level ?? app.level, muted: mine.muted ?? app.muted } : app;
  });
  const apps = [...list].sort((a, b) => {
    const system = Number(a.name === "system sounds") - Number(b.name === "system sounds");
    if (system !== 0) return system;
    return sort === "level" ? b.level - a.level : mixerName(a.name).localeCompare(mixerName(b.name), "de");
  });
  return { apps, loading: !preview && query.isLoading, failed: !preview && query.isError, change };
}

function AppMark({ name }: { name: string }) {
  const apps = useDockApps();
  if (name === "system sounds") {
    return (
      <span className="pk-mixer-volume-mark">
        <Volume2 size={14} />
      </span>
    );
  }
  const label = mixerName(name).toLowerCase();
  const app = apps.find((a) => typeof a.icon === "string" && (a.name.toLowerCase().includes(label) || label.includes(a.name.toLowerCase())));
  return <span className="pk-mixer-volume-mark">{app && typeof app.icon === "string" ? <img src={app.icon} alt="" draggable={false} /> : mixerName(name).charAt(0)}</span>;
}

function MixerRow({ name, label, level, muted, master, mark, onLevel, onMute }: { name: string; label: string; level: number; muted: boolean; master?: boolean; mark: ReactNode; onLevel: (level: number) => void; onMute: () => void }) {
  const pct = percent(level);
  return (
    <li className="pk-mixer-volume-row" data-muted={muted || undefined} data-master={master || undefined} data-app={name}>
      {mark}
      <span className="pk-mixer-volume-name" title={label}>
        {label}
      </span>
      <input type="range" className="pk-mixer-volume-range" min={0} max={100} value={pct} data-muted={muted || undefined} aria-label={`Lautstärke ${label}`} style={{ "--fill": `${muted ? 0 : pct}%` } as CSSProperties} onChange={(event) => onLevel(Number(event.target.value) / 100)} />
      <span className="pk-mixer-volume-pct">{muted ? "aus" : `${pct}`}</span>
      <button type="button" className="pk-mixer-volume-mute" data-on={muted || undefined} aria-pressed={muted} aria-label={muted ? `${label} wieder laut` : `${label} stumm`} title={muted ? "Ton an" : "Stumm"} onClick={onMute}>
        {muted ? <VolumeX size={14} /> : <Volume2 size={14} />}
      </button>
    </li>
  );
}

function MixerTile({ preview, size, config }: DockWidgetProps<MixerConfig>) {
  const { apps, loading, failed } = useMixerApps(preview, false, config.sort === "level" ? "level" : "name");
  const shown = apps.slice(0, size === "s" ? 4 : 5);
  const noisy = apps.filter((app) => app.name !== "system sounds");
  const loudest = [...noisy].sort((a, b) => b.level - a.level)[0];
  const bars = shown.length ? shown : [];
  return (
    <TileBox className="pk-mixer-volume-tile">
      <span className="nova-w-fill">
        <span className={["pk-mixer-volume-bars", bars.length === 0 ? "pk-mixer-volume-bars-empty" : ""].filter(Boolean).join(" ")} aria-hidden>
          {bars.length === 0 ? [0.4, 0.7, 0.5].map((h) => <i key={h} style={{ height: `${h * 100}%` }} />) : bars.map((app) => <i key={app.name} data-muted={app.muted || undefined} style={{ height: `${Math.max(12, app.muted ? 30 : percent(app.level))}%` }} />)}
        </span>
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-mid">{failed ? "Mixer aus" : loading ? "…" : noisy.length === 0 ? "Stille" : `${noisy.length} ${noisy.length === 1 ? "App" : "Apps"}`}</b>
            <span className="nova-w-small">{size === "l" && loudest ? `${mixerName(loudest.name)} · ${percent(loudest.level)} %` : "Mixer"}</span>
          </span>
        )}
      </span>
    </TileBox>
  );
}

function MixerCard({ preview, config, setConfig }: DockWidgetProps<MixerConfig>) {
  const sort = config.sort === "level" ? "level" : "name";
  const { apps, loading, failed, change } = useMixerApps(preview, true, sort);
  const master = useMasterVolume(preview, true);
  return (
    <div className="nova-w-card pk-mixer-volume-card">
      <CardHead icon={SlidersVertical} title="Lautstärkemixer" />
      <ul className="pk-mixer-volume-list" aria-label="Lautstärke je Programm">
        {master.volume && (
          <MixerRow
            name="master"
            label="Gesamt"
            level={master.volume.level}
            muted={master.volume.muted}
            master
            mark={
              <span className="pk-mixer-volume-mark" data-master>
                <VolumeLevel level={master.volume.level} muted={master.volume.muted} size={15} />
              </span>
            }
            onLevel={(level) => master.change({ level, ...(master.volume?.muted ? { muted: false } : {}) })}
            onMute={() => master.change({ muted: !master.volume?.muted })}
          />
        )}
        {apps.map((app) => (
          <MixerRow key={app.name} name={app.name} label={mixerName(app.name)} level={app.level} muted={app.muted} mark={<AppMark name={app.name} />} onLevel={(level) => change(app.name, { level, ...(app.muted ? { muted: false } : {}) })} onMute={() => change(app.name, { muted: !app.muted })} />
        ))}
      </ul>
      {failed ? <p className="nova-w-empty">Der Mixer antwortet gerade nicht.</p> : loading ? <p className="nova-w-empty">Einen Moment …</p> : apps.length === 0 && <p className="nova-w-empty">Gerade macht kein Programm Ton.</p>}
      <div className="pk-mixer-volume-settings">
        <span>Sortieren nach</span>
        <Chips label="Sortierung" value={sort} options={SORTS} onChange={(value) => setConfig({ sort: value })} />
      </div>
    </div>
  );
}

export const mixerWidget = defineWidget<MixerConfig>({
  kind: "mixer",
  name: "Lautstärkemixer",
  description: "Die Lautstärke jeder App einzeln regeln – Spotify leiser, Discord lauter.",
  category: "media",
  icon: SlidersVertical,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { sort: "name" },
  keywords: "mixer lautstärke apps programme spotify discord chrome browser stumm mute regler leiser lauter ton sound pro app",
  cardWidth: 340,
  Tile: MixerTile,
  Card: MixerCard,
});
