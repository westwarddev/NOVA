import { useQuery } from "@tanstack/react-query";
import { Activity, ArrowDown, ArrowDownUp, ArrowUp, Radar, RotateCcw } from "lucide-react";
import type { CSSProperties } from "react";
import { create } from "zustand";
import type { SystemSnapshot } from "@/features/system/api";
import { formatBytesDe } from "@/lib/format";
import { callNative, isDesktop } from "@/lib/native";
import { Btn, CardHead, Chips, Spark, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./ping-netspeed.css";

// Ping-Monitor and Netzwerk-Tempo. Both read what the dock window already offers
// (dock_ping, system_snapshot); a picture (`preview`) shows sample data and calls nothing.

// ===========================================================================
// Ping-Monitor
// ===========================================================================

/** Mirrors `PingResult` in src-tauri/src/dock/ping.rs. */
interface PingAnswer {
  bestMs: number | null;
  hosts: { name: string; address: string; ms: number | null }[];
  atMs: number;
}

type PingHost = "best" | "Cloudflare" | "Google" | "Quad9";

interface PingConfig {
  /** Whose answer the tile shows: the fastest, or one of the three. */
  host: PingHost;
}

const PING_HOSTS: readonly { value: PingHost; label: string }[] = [
  { value: "best", label: "Schnellster" },
  { value: "Cloudflare", label: "Cloudflare" },
  { value: "Google", label: "Google" },
  { value: "Quad9", label: "Quad9" },
];

interface PingSample {
  at: number;
  best: number | null;
  hosts: { name: string; ms: number | null }[];
}

const PING_KEEP = 60;

/** The last measurements, shared by the tile and the card (not kept: a fresh start is fine). */
const usePingStore = create<{ samples: PingSample[] }>(() => ({ samples: [] }));

function recordPing(answer: PingAnswer) {
  usePingStore.setState((state) => {
    if (state.samples.at(-1)?.at === answer.atMs) return state;
    const sample: PingSample = { at: answer.atMs, best: answer.bestMs, hosts: answer.hosts.map((h) => ({ name: h.name, ms: h.ms })) };
    return { samples: [...state.samples, sample].slice(-PING_KEEP) };
  });
}

/** The latency of one sample for the chosen host (null: no answer). */
function pingOf(sample: PingSample, host: PingHost): number | null {
  if (host === "best") return sample.best;
  return sample.hosts.find((h) => h.name === host)?.ms ?? null;
}

function pingQuality(ms: number | null): { label: string; color: string; bars: number } {
  if (ms === null) return { label: "Keine Antwort", color: "#f87171", bars: 0 };
  if (ms < 30) return { label: "Blitzschnell", color: "#4ade80", bars: 4 };
  if (ms < 60) return { label: "Gut", color: "#a3e635", bars: 3 };
  if (ms < 100) return { label: "Geht so", color: "#fbbf24", bars: 2 };
  if (ms < 150) return { label: "Zäh", color: "#fb923c", bars: 1 };
  return { label: "Sehr hoch", color: "#f87171", bars: 1 };
}

function pingStats(values: readonly (number | null)[]): { average: number | null; min: number | null; max: number | null; jitter: number | null; loss: number } {
  if (!values.length) return { average: null, min: null, max: null, jitter: null, loss: 0 };
  const answered = values.filter((ms): ms is number => ms !== null);
  const jumps = answered.slice(1).map((ms, i) => Math.abs(ms - (answered[i] ?? ms)));
  return {
    average: answered.length ? answered.reduce((a, b) => a + b, 0) / answered.length : null,
    min: answered.length ? Math.min(...answered) : null,
    max: answered.length ? Math.max(...answered) : null,
    jitter: jumps.length ? jumps.reduce((a, b) => a + b, 0) / jumps.length : null,
    loss: Math.round(((values.length - answered.length) / values.length) * 100),
  };
}

const ms0 = (ms: number | null) => (ms === null ? "–" : `${Math.round(ms)} ms`);

const SAMPLE_PING_VALUES = [16, 15, 17, 15, 22, 16, 15, 14, 18, 16, 15, 31, 17, 15, 16, 15, 14, 16, 15, 16, 17, 15, 14, 16, 15, 19, 16, 15, 16, 16];
const SAMPLE_PING: readonly PingSample[] = SAMPLE_PING_VALUES.map((ms, i) => ({
  at: i,
  best: ms,
  hosts: [
    { name: "Cloudflare", ms },
    { name: "Google", ms: ms + 2 },
    { name: "Quad9", ms: ms + 1 },
  ],
}));

function usePingFeed(every: number, preview: boolean) {
  const enabled = !preview && isDesktop();
  const query = useQuery({
    queryKey: ["pk-ping-netspeed", "ping"],
    queryFn: async () => {
      const answer = await callNative<PingAnswer>("dock_ping");
      recordPing(answer);
      return answer;
    },
    enabled,
    refetchInterval: every,
    refetchIntervalInBackground: false,
    retry: false,
  });
  const kept = usePingStore((s) => s.samples);
  const samples: readonly PingSample[] = preview ? SAMPLE_PING : kept;
  return { samples, error: enabled && query.isError, waiting: !preview && samples.length === 0 };
}

function PingBars({ level, color }: { level: number; color: string }) {
  return (
    <span className="pk-ping-netspeed-bars" style={{ "--q": color } as CSSProperties} aria-hidden>
      {[1, 2, 3, 4].map((bar) => (
        <i key={bar} data-on={bar <= level || undefined} />
      ))}
    </span>
  );
}

function PingTile({ size, config, preview }: DockWidgetProps<PingConfig>) {
  const { samples, waiting } = usePingFeed(10_000, preview);
  const latest = samples.at(-1);
  const ms = latest ? pingOf(latest, config.host) : null;
  const quality = pingQuality(ms);
  const style = { "--q": quality.color } as CSSProperties;
  if (size === "s") {
    return (
      <TileBox className="pk-ping-netspeed-tile" style={style}>
        <span className="pk-ping-netspeed-s">
          <b>{waiting ? "…" : ms === null ? "–" : Math.round(ms)}</b>
          <span>ms</span>
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox className="pk-ping-netspeed-tile" style={style}>
      <PingBars level={waiting ? 0 : quality.bars} color={quality.color} />
      <span className="nova-w-stack">
        <b className="nova-w-big pk-ping-netspeed-value">{waiting ? "…" : ms === null ? "offline" : ms0(ms)}</b>
        <span className="nova-w-small">{waiting ? "Ping" : quality.label}</span>
      </span>
      {size === "l" && <Spark className="nova-w-tile-spark" values={samples.slice(-24).map((s) => pingOf(s, config.host))} color={quality.color} height={30} />}
    </TileBox>
  );
}

function PingCard({ config, setConfig, preview }: DockWidgetProps<PingConfig>) {
  const { samples, error, waiting } = usePingFeed(2000, preview);
  const latest = samples.at(-1);
  const values = samples.map((s) => pingOf(s, config.host));
  const ms = latest ? pingOf(latest, config.host) : null;
  const quality = pingQuality(ms);
  const stats = pingStats(values);
  const shown = values.slice(-30);
  const top = Math.max(60, ...shown.map((v) => v ?? 0));
  return (
    <div className="nova-w-card pk-ping-netspeed-card" style={{ "--q": quality.color } as CSSProperties}>
      <CardHead icon={Activity} title="Ping-Monitor" />
      <div className="pk-ping-netspeed-hero">
        <div className="pk-ping-netspeed-heroline">
          <b>{waiting ? "…" : ms === null ? "offline" : ms0(ms)}</b>
          {!waiting && (
            <span className="pk-ping-netspeed-label">
              <PingBars level={quality.bars} color={quality.color} />
              {quality.label}
            </span>
          )}
        </div>
        <div className="pk-ping-netspeed-history" aria-label="Verlauf">
          {Array.from({ length: Math.max(0, 30 - shown.length) }, (_, i) => (
            <i key={`e${i}`} data-empty />
          ))}
          {shown.map((value, i) => (
            <i
              key={i}
              data-lost={value === null || undefined}
              title={value === null ? "keine Antwort" : ms0(value)}
              style={value === null ? undefined : ({ height: `${Math.max(8, (value / top) * 100)}%`, background: pingQuality(value).color } as CSSProperties)}
            />
          ))}
        </div>
        <div className="pk-ping-netspeed-facts">
          <span>
            Ø <b>{ms0(stats.average)}</b>
          </span>
          <span>
            Min <b>{ms0(stats.min)}</b>
          </span>
          <span>
            Max <b>{ms0(stats.max)}</b>
          </span>
          <span>
            Schwankung <b>{ms0(stats.jitter)}</b>
          </span>
          <span>
            Verlust <b data-bad={stats.loss > 0 || undefined}>{stats.loss} %</b>
          </span>
        </div>
      </div>
      {latest && (
        <ul className="pk-ping-netspeed-hosts" aria-label="Ziele">
          {latest.hosts.map((host) => {
            const q = pingQuality(host.ms);
            return (
              <li key={host.name}>
                <button type="button" data-on={config.host === host.name || undefined} onClick={() => setConfig({ host: host.name as PingHost })} title={`Kachel zeigt ${host.name}`}>
                  <span>{host.name}</span>
                  <span className="pk-ping-netspeed-meter" aria-hidden>
                    <i style={{ width: `${host.ms === null ? 0 : Math.min(100, Math.max(6, (host.ms / 150) * 100))}%`, background: q.color }} />
                  </span>
                  <b style={{ color: q.color }}>{ms0(host.ms)}</b>
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <div className="pk-ping-netspeed-pick">
        <span>Kachel zeigt</span>
        <Chips label="Ziel der Kachel" value={config.host} options={PING_HOSTS} onChange={(host) => setConfig({ host })} />
      </div>
      {error && <p className="nova-w-foot">Der Ping lässt sich gerade nicht messen.</p>}
      {!error && <p className="nova-w-foot">Gemessen wird, wie lange eine Verbindung zu öffentlichen Servern braucht.</p>}
    </div>
  );
}

export const pingWidget = defineWidget<PingConfig>({
  kind: "ping",
  name: "Ping-Monitor",
  description: "Wie schnell das Internet antwortet: Ping, Schwankung und Verlust im Verlauf.",
  category: "system",
  icon: Radar,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { host: "best" },
  keywords: "ping latenz lag internet verbindung zocken gaming schwankung jitter paketverlust server",
  cardWidth: 310,
  network: true,
  Tile: PingTile,
  Card: PingCard,
});

// ===========================================================================
// Netzwerk-Tempo
// ===========================================================================

type SpeedUnit = "bytes" | "bits";

interface SpeedConfig {
  /** MB/s like a download, or Mbit/s like a contract. */
  unit: SpeedUnit;
}

interface SpeedSample {
  t: number;
  rx: number;
  tx: number;
}

interface SpeedStore {
  samples: SpeedSample[];
  peakRx: number;
  peakTx: number;
  /** The totals at the first sample: what this session adds to. */
  base: { rx: number; tx: number } | null;
  totalRx: number;
  totalTx: number;
  resetPeak: () => void;
}

const SPEED_KEEP = 60;

const useSpeedStore = create<SpeedStore>((set) => ({
  samples: [],
  peakRx: 0,
  peakTx: 0,
  base: null,
  totalRx: 0,
  totalTx: 0,
  resetPeak: () => set((s) => ({ peakRx: s.samples.at(-1)?.rx ?? 0, peakTx: s.samples.at(-1)?.tx ?? 0 })),
}));

function recordSpeed(snapshot: SystemSnapshot) {
  const net = snapshot.network;
  if (!net) return;
  useSpeedStore.setState((state) => {
    if (state.samples.at(-1)?.t === snapshot.timestampMs) return state;
    const sample: SpeedSample = { t: snapshot.timestampMs, rx: net.rxPerSec, tx: net.txPerSec };
    return {
      samples: [...state.samples, sample].slice(-SPEED_KEEP),
      peakRx: Math.max(state.peakRx, sample.rx),
      peakTx: Math.max(state.peakTx, sample.tx),
      base: state.base ?? { rx: net.totalRx, tx: net.totalTx },
      totalRx: net.totalRx,
      totalTx: net.totalTx,
    };
  });
}

/** "12,3 MB/s" or "98 Mbit/s": `short` drops the "/s" for a small tile. */
function speedParts(bytesPerSecond: number | null | undefined, unit: SpeedUnit): { value: string; unit: string; short: string } {
  if (bytesPerSecond === null || bytesPerSecond === undefined || !Number.isFinite(bytesPerSecond)) return { value: "–", unit: unit === "bits" ? "Mbit/s" : "MB/s", short: unit === "bits" ? "Mb" : "M" };
  const bits = unit === "bits";
  const base = bits ? 1000 : 1024;
  const names = bits ? ["bit/s", "kbit/s", "Mbit/s", "Gbit/s"] : ["B/s", "KB/s", "MB/s", "GB/s"];
  const shorts = bits ? ["b", "k", "M", "G"] : ["B", "K", "M", "G"];
  let value = Math.max(0, bytesPerSecond) * (bits ? 8 : 1);
  let step = 0;
  while (value >= 1000 && step < names.length - 1) {
    value /= base;
    step++;
  }
  const text = value >= 100 || step === 0 ? Math.round(value).toString() : value.toFixed(1).replace(".", ",");
  return { value: text, unit: names[step] ?? "", short: shorts[step] ?? "" };
}

const speedText = (bytesPerSecond: number | null | undefined, unit: SpeedUnit) => {
  const parts = speedParts(bytesPerSecond, unit);
  return parts.value === "–" ? "–" : `${parts.value} ${parts.unit}`;
};

const DOWN_COLOR = "#38bdf8";
const UP_COLOR = "#a78bfa";

const SAMPLE_SPEED: readonly SpeedSample[] = Array.from({ length: 40 }, (_, i) => ({
  t: i,
  rx: Math.max(0, 2_400_000 + Math.sin(i / 3) * 1_800_000 + (i % 7) * 150_000),
  tx: Math.max(0, 180_000 + Math.cos(i / 2) * 120_000),
}));

function useSpeedFeed(every: number, preview: boolean) {
  const enabled = !preview && isDesktop();
  const query = useQuery({
    queryKey: ["pk-ping-netspeed", "speed"],
    queryFn: async () => {
      const snapshot = await callNative<SystemSnapshot>("system_snapshot");
      recordSpeed(snapshot);
      return snapshot;
    },
    enabled,
    refetchInterval: every,
    refetchIntervalInBackground: false,
    retry: false,
  });
  const store = useSpeedStore();
  const samples: readonly SpeedSample[] = preview ? SAMPLE_SPEED : store.samples;
  const latest = samples.at(-1) ?? null;
  return {
    samples,
    latest,
    peakRx: preview ? 5_900_000 : store.peakRx,
    peakTx: preview ? 310_000 : store.peakTx,
    gotRx: preview ? 1_840_000_000 : store.base ? Math.max(0, store.totalRx - store.base.rx) : 0,
    gotTx: preview ? 96_000_000 : store.base ? Math.max(0, store.totalTx - store.base.tx) : 0,
    error: enabled && query.isError,
    resetPeak: store.resetPeak,
  };
}

function SpeedTile({ size, config, preview }: DockWidgetProps<SpeedConfig>) {
  const { samples, latest } = useSpeedFeed(3000, preview);
  const down = speedParts(latest?.rx, config.unit);
  const up = speedParts(latest?.tx, config.unit);
  if (size === "s") {
    return (
      <TileBox className="pk-ping-netspeed-speed">
        <span className="pk-ping-netspeed-s2">
          <span data-dir="down">
            <ArrowDown size="0.8em" strokeWidth={2.8} />
            <b>{down.value === "–" ? "–" : `${down.value}${down.short}`}</b>
          </span>
          <span data-dir="up">
            <ArrowUp size="0.8em" strokeWidth={2.8} />
            <b>{up.value === "–" ? "–" : `${up.value}${up.short}`}</b>
          </span>
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox className="pk-ping-netspeed-speed">
      <span className="nova-w-stack">
        <span className="pk-ping-netspeed-line" data-dir="down">
          <ArrowDown size="0.95em" strokeWidth={2.6} />
          {speedText(latest?.rx, config.unit)}
        </span>
        <span className="pk-ping-netspeed-line" data-dir="up">
          <ArrowUp size="0.95em" strokeWidth={2.6} />
          {speedText(latest?.tx, config.unit)}
        </span>
      </span>
      {size === "l" && (
        <span className="pk-ping-netspeed-sparks">
          <Spark values={samples.slice(-30).map((s) => s.rx)} color={DOWN_COLOR} height={14} />
          <Spark values={samples.slice(-30).map((s) => s.tx)} color={UP_COLOR} height={14} />
        </span>
      )}
    </TileBox>
  );
}

function SpeedCard({ config, setConfig, preview }: DockWidgetProps<SpeedConfig>) {
  const feed = useSpeedFeed(1000, preview);
  const recent = feed.samples.slice(-60);
  const rxTop = Math.max(1_000_000, feed.peakRx);
  const txTop = Math.max(100_000, feed.peakTx);
  return (
    <div className="nova-w-card pk-ping-netspeed-card">
      <CardHead icon={ArrowDownUp} title="Netzwerk-Tempo">
        {!preview && (
          <Btn tone="ghost" round label="Spitzenwerte zurücksetzen" onClick={feed.resetPeak}>
            <RotateCcw size={13} />
          </Btn>
        )}
      </CardHead>
      <div className="pk-ping-netspeed-pair">
        <div style={{ "--c": DOWN_COLOR } as CSSProperties}>
          <span className="pk-ping-netspeed-line" data-dir="down">
            <ArrowDown size={13} strokeWidth={2.6} /> Herunterladen
          </span>
          <b>{speedText(feed.latest?.rx, config.unit)}</b>
          <Spark values={recent.map((s) => s.rx)} max={rxTop} color={DOWN_COLOR} height={40} />
          <span className="pk-ping-netspeed-note">Spitze {speedText(feed.peakRx, config.unit)}</span>
        </div>
        <div style={{ "--c": UP_COLOR } as CSSProperties}>
          <span className="pk-ping-netspeed-line" data-dir="up">
            <ArrowUp size={13} strokeWidth={2.6} /> Hochladen
          </span>
          <b>{speedText(feed.latest?.tx, config.unit)}</b>
          <Spark values={recent.map((s) => s.tx)} max={txTop} color={UP_COLOR} height={40} />
          <span className="pk-ping-netspeed-note">Spitze {speedText(feed.peakTx, config.unit)}</span>
        </div>
      </div>
      <div className="pk-ping-netspeed-totals">
        <span>Seit dem Start dieser Kachel</span>
        <b>
          <ArrowDown size={12} strokeWidth={2.6} style={{ color: DOWN_COLOR }} /> {formatBytesDe(feed.gotRx)}
        </b>
        <b>
          <ArrowUp size={12} strokeWidth={2.6} style={{ color: UP_COLOR }} /> {formatBytesDe(feed.gotTx)}
        </b>
      </div>
      <div className="pk-ping-netspeed-pick">
        <span>Einheit</span>
        <Chips
          label="Einheit"
          value={config.unit}
          options={[
            { value: "bytes", label: "MB/s" },
            { value: "bits", label: "Mbit/s" },
          ]}
          onChange={(unit) => setConfig({ unit })}
        />
      </div>
      {feed.error && <p className="nova-w-foot">Das Netzwerk lässt sich gerade nicht auslesen.</p>}
      {!feed.error && !feed.latest && !preview && <p className="nova-w-foot">Warte auf die ersten Werte …</p>}
    </div>
  );
}

export const netspeedWidget = defineWidget<SpeedConfig>({
  kind: "netspeed",
  name: "Netzwerk-Tempo",
  description: "Download und Upload jetzt, als kleiner Verlauf und mit Spitzenwerten.",
  category: "system",
  icon: ArrowDownUp,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { unit: "bytes" },
  keywords: "netzwerk tempo geschwindigkeit download upload internet bandbreite mbit megabit wlan datenrate traffic",
  cardWidth: 310,
  Tile: SpeedTile,
  Card: SpeedCard,
});
