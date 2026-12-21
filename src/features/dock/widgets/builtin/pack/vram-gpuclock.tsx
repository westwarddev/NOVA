import { useQuery } from "@tanstack/react-query";
import { Fan, Gauge, MemoryStick, Thermometer } from "lucide-react";
import { type CSSProperties } from "react";
import { create } from "zustand";
import { type GpuSample, type SystemSnapshot } from "@/features/system/api";
import { formatBytesDe } from "@/lib/format";
import { callNative, isDesktop } from "@/lib/native";
import { CardHead, Chips, loadColor, Ring, Spark, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./vram-gpuclock.css";

// Two graphics-card widgets. Grafikspeicher: the video memory in use (system_snapshot's gpus).
// GPU-Lüfter: fan, temperature and load (dock_gpu_sensors + system_snapshot). The driver tells
// no clock speed or power draw through any dock command, so those are not shown. A picture
// (`preview`) shows sample data and calls nothing.

const GB = 1024 ** 3;

/** Mirrors `GpuSensors` in src-tauri/src/dock/procs.rs. */
interface GpuSensors {
  name: string;
  celsius: number | null;
  fanRpm: number | null;
}

const live = (preview: boolean) => !preview && isDesktop();

// ---------------------------------------------------------------------------
// Shared reading: one snapshot query for both widgets, a short memory history
// ---------------------------------------------------------------------------

const useVramLog = create<{ samples: number[]; add: (percent: number) => void }>((set) => ({
  samples: [],
  add: (percent) => set((state) => ({ samples: [...state.samples, percent].slice(-60) })),
}));

/** The card with the most video memory (the discrete one over a shared-memory chip). */
export function pickVramCard(gpus: readonly GpuSample[]): GpuSample | null {
  const withMemory = gpus.filter((g) => (g.memoryTotal ?? 0) > 0);
  return [...withMemory].sort((a, b) => (b.memoryTotal ?? 0) - (a.memoryTotal ?? 0))[0] ?? null;
}

const vramPercent = (gpu: GpuSample): number => {
  const total = gpu.memoryTotal ?? 0;
  return total > 0 ? Math.min(100, Math.max(0, ((gpu.memoryUsed ?? 0) / total) * 100)) : 0;
};

const SAMPLE_GPU: GpuSample = { name: "NVIDIA GeForce RTX 4060", vendor: "NVIDIA", usage: 42, memoryUsed: 5.2 * GB, memoryTotal: 8 * GB };
const SAMPLE_LOG = [38, 40, 44, 52, 55, 58, 61, 63, 64, 66, 65, 65];
const SAMPLE_SENSOR: GpuSensors = { name: SAMPLE_GPU.name, celsius: 58, fanRpm: 1340 };

function useGpuSnapshot(preview: boolean): GpuSample[] {
  const on = live(preview);
  const query = useQuery({
    queryKey: ["dock", "pack", "gpu-snapshot"],
    queryFn: async () => {
      const snapshot = await callNative<SystemSnapshot>("system_snapshot");
      const card = pickVramCard(snapshot.gpus ?? []);
      if (card) useVramLog.getState().add(vramPercent(card));
      return snapshot;
    },
    enabled: on,
    refetchInterval: 5000,
    staleTime: 3000,
    retry: false,
  });
  return preview ? [SAMPLE_GPU] : (query.data?.gpus ?? []);
}

function useGpuSensors(preview: boolean): GpuSensors[] {
  const query = useQuery({ queryKey: ["dock", "gpu-sensors"], queryFn: () => callNative<GpuSensors[]>("dock_gpu_sensors"), enabled: live(preview), refetchInterval: 5000, retry: false });
  return preview ? [SAMPLE_SENSOR] : (query.data ?? []);
}

// ---------------------------------------------------------------------------
// Grafikspeicher
// ---------------------------------------------------------------------------

type VramShow = "used" | "free";
interface VramConfig {
  show: VramShow;
}

const SHOW_OPTIONS: readonly { value: VramShow; label: string }[] = [
  { value: "used", label: "Belegt" },
  { value: "free", label: "Frei" },
];

function useVram(preview: boolean) {
  const gpus = useGpuSnapshot(preview);
  const log = useVramLog((s) => s.samples);
  const card = pickVramCard(gpus);
  return { gpus, card, log: preview ? SAMPLE_LOG : log };
}

function VramTile({ size, config, preview }: DockWidgetProps<VramConfig>) {
  const { card, log } = useVram(preview);
  const free = config.show === "free";
  const percent = card ? vramPercent(card) : null;
  const color = loadColor(percent ?? 0);
  const total = card?.memoryTotal ?? 0;
  const used = card?.memoryUsed ?? 0;
  const shown = percent === null ? null : free ? 100 - percent : percent;
  return (
    <TileBox className="nova-w-gauge">
      <Ring value={(percent ?? 0) / 100} color={color} size={size === "s" ? 3 : 2.9}>
        {size === "s" ? <b className="nova-w-num nova-w-num-small">{shown === null ? "–" : Math.round(shown)}</b> : <MemoryStick size="1.1em" />}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{card ? formatBytesDe(free ? Math.max(0, total - used) : used) : "–"}</b>
          <span className="nova-w-small">{card ? `VRAM ${free ? "frei" : "belegt"} · ${Math.round(percent ?? 0)} %` : "VRAM"}</span>
        </span>
      )}
      {size === "l" && <Spark className="nova-w-tile-spark" values={log.slice(-40)} max={100} color={color} height={30} />}
    </TileBox>
  );
}

function vramHint(percent: number): { text: string; color: string } {
  if (percent >= 90) return { text: "Fast voll. Schließ Programme oder senk die Texturen, sonst ruckelt es.", color: "#f87171" };
  if (percent >= 75) return { text: "Gut gefüllt, aber noch okay.", color: "#fbbf24" };
  return { text: "Genug Luft im Grafikspeicher.", color: "#4ade80" };
}

function VramCard({ config, setConfig, preview }: DockWidgetProps<VramConfig>) {
  const { gpus, card, log } = useVram(preview);
  const others = gpus.filter((g) => g !== card && (g.memoryTotal ?? 0) > 0);
  if (!card) {
    return (
      <div className="nova-w-card">
        <CardHead icon={MemoryStick} title="Grafikspeicher" />
        <p className="pk-vram-gpuclock-empty">{gpus.length ? "Dein Grafiktreiber meldet keinen Grafikspeicher." : "Noch keine Werte. Einen Moment …"}</p>
      </div>
    );
  }
  const total = card.memoryTotal ?? 0;
  const used = card.memoryUsed ?? 0;
  const percent = vramPercent(card);
  const color = loadColor(percent);
  const free = config.show === "free";
  const hint = vramHint(percent);
  return (
    <div className="nova-w-card">
      <CardHead icon={MemoryStick} title="Grafikspeicher">
        <span>{formatBytesDe(total, 0)}</span>
      </CardHead>
      <div className="nova-w-metric">
        <b style={{ color }}>{Math.round(free ? 100 - percent : percent)}</b>
        <span>%</span>
        <span className="nova-w-metric-note">{card.name}</span>
      </div>
      <div className="nova-w-bar" aria-hidden>
        <i style={{ width: `${percent}%`, background: color }} />
      </div>
      <Spark values={log.slice(-60)} max={100} color={color} height={44} />
      <div className="pk-vram-gpuclock-stats">
        <span>
          <small>Belegt</small>
          <b>{formatBytesDe(used)}</b>
        </span>
        <span>
          <small>Frei</small>
          <b>{formatBytesDe(Math.max(0, total - used))}</b>
        </span>
        <span>
          <small>Gesamt</small>
          <b>{formatBytesDe(total, 0)}</b>
        </span>
      </div>
      <p className="pk-vram-gpuclock-hint" style={{ "--tone": hint.color } as CSSProperties}>
        <i aria-hidden />
        {hint.text}
      </p>
      {others.length > 0 && (
        <div className="pk-vram-gpuclock-others">
          {others.map((gpu, i) => (
            <div key={`${gpu.name}-${i}`} className="nova-w-line">
              <span>{gpu.name}</span>
              <b>
                {formatBytesDe(gpu.memoryUsed ?? 0)} / {formatBytesDe(gpu.memoryTotal ?? 0, 0)}
              </b>
            </div>
          ))}
        </div>
      )}
      <div>
        <p className="pk-vram-gpuclock-label">Kachel zeigt</p>
        <Chips label="Kachel zeigt" value={free ? "free" : "used"} options={SHOW_OPTIONS} onChange={(show) => setConfig({ show })} />
      </div>
    </div>
  );
}

export const vramWidget = defineWidget<VramConfig>({
  kind: "vram",
  name: "Grafikspeicher",
  description: "Wie voll der Speicher deiner Grafikkarte ist: live, im Verlauf und mit Warnung, bevor Spiele ruckeln.",
  category: "system",
  icon: MemoryStick,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { show: "used" },
  keywords: "vram grafikspeicher grafikkarte gpu speicher video memory gaming texturen belegt frei",
  cardWidth: 300,
  Tile: VramTile,
  Card: VramCard,
});

// ---------------------------------------------------------------------------
// GPU-Lüfter: fan, temperature, load
// ---------------------------------------------------------------------------

type ClockMain = "fan" | "temp" | "load";
interface ClockConfig {
  main: ClockMain;
}

const MAIN_OPTIONS: readonly { value: ClockMain; label: string }[] = [
  { value: "fan", label: "Lüfter" },
  { value: "temp", label: "Temperatur" },
  { value: "load", label: "Last" },
];

const FAN_TOP = 3500;

function heat(celsius: number): string {
  if (celsius >= 85) return "#f87171";
  if (celsius >= 70) return "#fbbf24";
  return "#4ade80";
}

/** How a fan sounds, by its speed. */
export function fanLevel(rpm: number | null): { label: string; color: string } {
  if (!rpm) return { label: "Steht still", color: "#4ade80" };
  if (rpm < 1100) return { label: "Leise", color: "#4ade80" };
  if (rpm < 2000) return { label: "Mittel", color: "var(--dock-accent)" };
  if (rpm < 3000) return { label: "Laut", color: "#fbbf24" };
  return { label: "Sehr laut", color: "#f87171" };
}

const rpmText = (rpm: number) => rpm.toLocaleString("de-DE");
const shortRpm = (rpm: number) => (rpm >= 1000 ? `${(rpm / 1000).toFixed(1).replace(".", ",")}k` : String(rpm));

function useGpuClock(preview: boolean) {
  const gpus = useGpuSnapshot(preview);
  const sensors = useGpuSensors(preview);
  const primary = gpus[0] ?? null;
  const sensor = sensors.find((s) => s.name === primary?.name && (s.celsius !== null || s.fanRpm !== null)) ?? sensors.find((s) => s.celsius !== null || s.fanRpm !== null) ?? null;
  const usage = gpus.map((g) => g.usage).filter((u): u is number => u !== null);
  return {
    name: sensor?.name ?? primary?.name ?? null,
    celsius: sensor?.celsius ?? null,
    rpm: sensor?.fanRpm ?? null,
    load: usage.length ? Math.max(...usage) : null,
    known: sensor !== null,
  };
}

function ClockTile({ size, config, preview }: DockWidgetProps<ClockConfig>) {
  const { celsius, rpm, load, known } = useGpuClock(preview);
  const main: ClockMain = config.main === "temp" || config.main === "load" ? config.main : "fan";
  const level = fanLevel(rpm);
  let value: number | null;
  let color: string;
  let text: string;
  let note: string;
  if (main === "temp") {
    value = celsius === null ? null : celsius / 100;
    color = heat(celsius ?? 0);
    text = celsius === null ? "–" : `${Math.round(celsius)}°`;
    note = "GPU-Temperatur";
  } else if (main === "load") {
    value = load === null ? null : load / 100;
    color = loadColor(load ?? 0);
    text = load === null ? "–" : `${Math.round(load)}`;
    note = "GPU-Last";
  } else {
    value = known ? Math.min(1, (rpm ?? 0) / FAN_TOP) : null;
    color = level.color;
    text = !known ? "–" : rpm ? shortRpm(rpm) : "0";
    note = known ? (rpm ? `U/min · ${level.label}` : "Lüfter steht") : "GPU-Lüfter";
  }
  const Icon = main === "temp" ? Thermometer : main === "load" ? Gauge : Fan;
  return (
    <TileBox className="nova-w-gauge">
      <Ring value={value ?? 0} color={color} size={size === "s" ? 3 : 2.9}>
        {size === "s" ? <b className="nova-w-num nova-w-num-small">{text}</b> : <Icon size="1.1em" />}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{main === "fan" && rpm ? `${rpmText(rpm)}` : text}</b>
          <span className="nova-w-small">{note}</span>
        </span>
      )}
      {size === "l" && (
        <span className="pk-vram-gpuclock-mini" style={{ "--tone": heat(celsius ?? 0) } as CSSProperties} title={celsius === null ? undefined : `${Math.round(celsius)} °C`} aria-hidden>
          <i style={{ width: `${Math.min(100, Math.max(celsius === null ? 0 : 4, celsius ?? 0))}%` }} />
        </span>
      )}
    </TileBox>
  );
}

function ClockCard({ config, setConfig, preview }: DockWidgetProps<ClockConfig>) {
  const { name, celsius, rpm, load, known } = useGpuClock(preview);
  const main: ClockMain = config.main === "temp" || config.main === "load" ? config.main : "fan";
  const level = fanLevel(rpm);
  const spin = rpm ? Math.min(6, Math.max(0.5, 3000 / rpm)).toFixed(2) : "0";
  return (
    <div className="nova-w-card">
      <CardHead icon={Fan} title="GPU-Lüfter">
        {celsius !== null && (
          <span className="nova-w-heat" style={{ color: heat(celsius) }} title="Temperatur">
            <Thermometer size={12} />
            {Math.round(celsius)} °C
          </span>
        )}
      </CardHead>
      {!known ? (
        <p className="pk-vram-gpuclock-empty">{name ? "Dein Grafiktreiber meldet weder Lüfter noch Temperatur." : "Noch keine Werte. Einen Moment …"}</p>
      ) : (
        <>
          <div className="pk-vram-gpuclock-fanbox" style={{ "--tone": level.color } as CSSProperties}>
            <span className="pk-vram-gpuclock-plate">
              <span className="pk-vram-gpuclock-rotor" data-spin={rpm ? true : undefined} style={{ "--spin": `${spin}s` } as CSSProperties}>
                <Fan size={34} strokeWidth={1.8} aria-hidden />
              </span>
            </span>
            <span className="pk-vram-gpuclock-rpm">
              <b>{rpm ? rpmText(rpm) : "0"}</b>
              <span>
                U/min · <em>{level.label}</em>
              </span>
            </span>
          </div>
          <div className="pk-vram-gpuclock-rows">
            <span className="pk-vram-gpuclock-row" style={{ "--tone": heat(celsius ?? 0) } as CSSProperties}>
              <Thermometer size={13} aria-hidden />
              <span>Temperatur</span>
              <b>{celsius === null ? "–" : `${Math.round(celsius)} °C`}</b>
              <span className="nova-w-bar" aria-hidden>
                <i style={{ width: `${Math.min(100, Math.max(celsius === null ? 0 : 4, celsius ?? 0))}%` }} />
              </span>
            </span>
            <span className="pk-vram-gpuclock-row" style={{ "--tone": loadColor(load ?? 0) } as CSSProperties}>
              <Gauge size={13} aria-hidden />
              <span>Auslastung</span>
              <b>{load === null ? "–" : `${Math.round(load)} %`}</b>
              <span className="nova-w-bar" aria-hidden>
                <i style={{ width: `${load ?? 0}%` }} />
              </span>
            </span>
          </div>
        </>
      )}
      <div>
        <p className="pk-vram-gpuclock-label">Kachel zeigt</p>
        <Chips label="Kachel zeigt" value={main} options={MAIN_OPTIONS} onChange={(next) => setConfig({ main: next })} />
      </div>
      <p className="nova-w-foot">{name ? `${name}. Takt und Leistung nennt der Treiber nicht.` : "Der Treiber nennt Lüfter, Temperatur und Last."}</p>
    </div>
  );
}

export const gpuclockWidget = defineWidget<ClockConfig>({
  kind: "gpuclock",
  name: "GPU-Lüfter & Hitze",
  description: "Lüfterdrehzahl, Temperatur und Last deiner Grafikkarte. Der Lüfter dreht sich im Takt mit.",
  category: "system",
  icon: Fan,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { main: "fan" },
  keywords: "gpu lüfter fan drehzahl rpm takt temperatur hitze leistung grafikkarte kühlung laut leise",
  cardWidth: 300,
  Tile: ClockTile,
  Card: ClockCard,
});
