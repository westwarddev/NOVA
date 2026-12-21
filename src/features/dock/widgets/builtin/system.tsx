import { useQuery } from "@tanstack/react-query";
import { Activity, ArrowDown, ArrowUp, Cpu, Fan, Gauge, HardDrive, MemoryStick, Network, Power, Thermometer, Usb } from "lucide-react";
import { type CSSProperties, useEffect, useState } from "react";
import { create } from "zustand";
import { type ProcessEntry, type ProcessList, type TemperatureSensor, useStorageVolumes, useSystemInfo, useSystemSnapshot } from "@/features/system/api";
import { type MetricSample, primaryGpuUsage, useMetricHistory } from "@/features/system/history";
import { formatBytesDe, formatFrequencyDe, prettifyCpuBrand, ratioPercent } from "@/lib/format";
import { callNative } from "@/lib/native";
import { useDockApps } from "../context";
import { CardHead, Chips, loadColor, Ring, Spark, TileBox } from "../kit";
import { defineWidget, type DockWidgetProps } from "../types";
import { mixerName } from "./media";
import "./system.css";

/** "1,2 MB/s", "380 KB/s" — throughput the way a download shows it. */
export function formatRate(bytesPerSecond: number | null | undefined, short = false): string {
  if (bytesPerSecond === null || bytesPerSecond === undefined || !Number.isFinite(bytesPerSecond)) return "–";
  const units = short ? ["B", "K", "M", "G"] : ["B/s", "KB/s", "MB/s", "GB/s"];
  let value = Math.max(0, bytesPerSecond);
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  const text = value >= 100 || unit === 0 ? Math.round(value).toString() : value.toFixed(1).replace(".", ",");
  return short ? `${text}${units[unit]}` : `${text} ${units[unit]}`;
}

const last = (samples: readonly MetricSample[], take = 60) => samples.slice(-take);

// ---------------------------------------------------------------------------
// Temperatures: Windows' sensors (often none on a desktop) and the graphics card's driver
// ---------------------------------------------------------------------------

/** The processor's temperature among Windows' sensors (the hottest that isn't a disk, a
 * battery or a graphics card); null where Windows tells none. */
export function cpuTemperature(sensors: readonly TemperatureSensor[] | undefined): number | null {
  const fit = (sensors ?? []).filter((s) => Number.isFinite(s.celsius) && s.celsius > 0 && !/gpu|graphics|nvme|ssd|disk|drive|battery|akku/i.test(s.label));
  const named = fit.filter((s) => /cpu|core|package|tctl|tdie|k10|processor/i.test(s.label));
  const pool = named.length ? named : fit;
  return pool.length ? Math.max(...pool.map((s) => s.celsius)) : null;
}

function useCpuTemperature(enabled: boolean): number | null {
  const sensors = useQuery({ queryKey: ["dock", "temperatures"], queryFn: () => callNative<TemperatureSensor[]>("system_temperatures"), enabled, refetchInterval: 15_000, staleTime: 10_000, retry: false });
  return cpuTemperature(sensors.data);
}

/** Mirrors `GpuSensors` in src-tauri/src/dock/procs.rs. */
interface GpuSensors {
  name: string;
  celsius: number | null;
  fanRpm: number | null;
}

function useGpuSensors(enabled: boolean) {
  return useQuery({ queryKey: ["dock", "gpu-sensors"], queryFn: () => callNative<GpuSensors[]>("dock_gpu_sensors"), enabled, refetchInterval: 4000, retry: false });
}

/** A temperature's colour: calm, warm, hot. */
export function heatColor(celsius: number): string {
  if (celsius >= 85) return "#f87171";
  if (celsius >= 70) return "#fbbf24";
  return "#4ade80";
}

const degrees = (celsius: number) => `${Math.round(celsius)} °C`;

// ---------------------------------------------------------------------------
// The programs that work hardest, and "Beenden"
// ---------------------------------------------------------------------------

/** One program: all its processes together ("chrome" with its 23 helpers). */
export interface ProgramLoad {
  name: string;
  label: string;
  pids: number[];
  cpu: number;
  memory: number;
}

const PROGRAM_NAMES: Record<string, string> = {
  system: "System",
  "memory compression": "Speicherkomprimierung",
  registry: "Registrierung",
  dwm: "Desktopfenster-Manager",
  explorer: "Explorer",
  svchost: "Windows-Dienste",
  msmpeng: "Microsoft Defender",
  searchhost: "Windows-Suche",
};

export const programStem = (name: string) =>
  name
    .trim()
    .toLowerCase()
    .replace(/\.exe$/, "");
export const programLabel = (stem: string) => PROGRAM_NAMES[stem] ?? mixerName(stem);

/** Processes as programs, by their program file's name. */
export function groupPrograms(processes: readonly ProcessEntry[]): ProgramLoad[] {
  const programs = new Map<string, ProgramLoad>();
  for (const process of processes) {
    const name = programStem(process.name);
    if (!name || name === "idle" || name === "system idle process") continue;
    const program = programs.get(name) ?? { name, label: programLabel(name), pids: [], cpu: 0, memory: 0 };
    program.pids.push(process.pid);
    program.cpu += process.cpu;
    program.memory += process.memory;
    programs.set(name, program);
  }
  return [...programs.values()];
}

export function topPrograms(programs: readonly ProgramLoad[], by: "cpu" | "memory", take = 4): ProgramLoad[] {
  return [...programs].sort((a, b) => (by === "cpu" ? b.cpu - a.cpu || b.memory - a.memory : b.memory - a.memory)).slice(0, take);
}

/** What the dock never offers to end: Windows' core and shell, NOVA (Rust says no again). */
const KEEP = new Set([
  "system",
  "registry",
  "secure system",
  "memory compression",
  "smss",
  "csrss",
  "wininit",
  "winlogon",
  "services",
  "lsass",
  "lsaiso",
  "svchost",
  "dwm",
  "fontdrvhost",
  "sihost",
  "ctfmon",
  "msmpeng",
  "nissrv",
  "securityhealthservice",
  "mssense",
  "msedgewebview2",
  "applicationframehost",
  "explorer",
  "startmenuexperiencehost",
  "shellexperiencehost",
  "shellhost",
  "searchhost",
  "searchapp",
  "textinputhost",
  "lockapp",
  "logonui",
  "userinit",
  "taskhostw",
  "runtimebroker",
  "audiodg",
  "spoolsv",
  "wudfhost",
  "dashost",
]);
export const canEnd = (stem: string) => !KEEP.has(stem) && !stem.startsWith("nova");

/** Mirrors `EndReport` in src-tauri/src/dock/procs.rs. */
export interface EndReport {
  ended: number;
  gone: number;
  refused: number;
  reason: "protected" | "critical" | "foreign" | "denied" | null;
}

/** What "Beenden" did, in a sentence. */
export function endText(label: string, report: EndReport): { text: string; ok: boolean } {
  if (report.ended > 0 && report.refused === 0) return { text: `${label} ist beendet.`, ok: true };
  if (report.ended > 0) return { text: `${label} ist beendet – ${report.refused === 1 ? "ein Teil lief" : `${report.refused} Teile liefen`} weiter.`, ok: false };
  if (report.refused === 0) return { text: `${label} war schon beendet.`, ok: true };
  switch (report.reason) {
    case "protected":
      return { text: `${label} gehört zu Windows oder NOVA und bleibt an.`, ok: false };
    case "critical":
      return { text: `Windows braucht ${label} – das bleibt an.`, ok: false };
    case "foreign":
      return { text: `${label} läuft unter einem anderen Benutzer – das beendet NOVA nicht.`, ok: false };
    default:
      return { text: `Windows lässt ${label} nicht beenden – es läuft mit Adminrechten.`, ok: false };
  }
}

interface SeenProcesses extends ProcessList {
  /** When the list was read: Rust ends only what started before. */
  seenAt: number;
}

function useProcessList(enabled: boolean) {
  return useQuery({
    queryKey: ["dock", "processes"],
    queryFn: async (): Promise<SeenProcesses> => ({ ...(await callNative<ProcessList>("system_processes")), seenAt: Date.now() }),
    enabled,
    // The first answer has no CPU shares yet (they need two readings): the second comes soon.
    refetchInterval: (query) => (query.state.data?.measuring ? 900 : 2500),
    retry: false,
  });
}

const SAMPLE_PROCESSES: SeenProcesses = {
  measuring: false,
  seenAt: 0,
  processes: [
    { pid: 101, name: "chrome.exe", cpu: 6.4, memory: 1_420_000_000 },
    { pid: 102, name: "chrome.exe", cpu: 2.1, memory: 610_000_000 },
    { pid: 201, name: "Code.exe", cpu: 3.6, memory: 940_000_000 },
    { pid: 301, name: "Spotify.exe", cpu: 1.2, memory: 380_000_000 },
    { pid: 401, name: "Discord.exe", cpu: 0.8, memory: 520_000_000 },
    { pid: 4, name: "System", cpu: 0.5, memory: 9_000_000 },
  ],
};

function ProgramMark({ program }: { program: ProgramLoad }) {
  const apps = useDockApps();
  const label = program.label.toLowerCase();
  const app = apps.find((a) => typeof a.icon === "string" && (a.name.toLowerCase().includes(label) || label.includes(a.name.toLowerCase())));
  return <span className="nova-w-procs-mark">{app && typeof app.icon === "string" ? <img src={app.icon} alt="" draggable={false} /> : program.label.charAt(0)}</span>;
}

const cpuText = (cpu: number) => `${cpu < 10 ? cpu.toFixed(1).replace(".", ",") : Math.round(cpu)} %`;

/** The programs working hardest; "Beenden" asks first, then Rust checks everything again. */
function TopPrograms({ initial, preview, choose }: { initial: "cpu" | "memory"; preview: boolean; choose: boolean }) {
  const [by, setBy] = useState(initial);
  const list = useProcessList(!preview);
  const data = preview ? SAMPLE_PROCESSES : list.data;
  const programs = data ? topPrograms(groupPrograms(data.processes), by) : [];
  const [asking, setAsking] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [said, setSaid] = useState<{ text: string; ok: boolean } | null>(null);
  useEffect(() => {
    if (!said) return;
    const timer = setTimeout(() => setSaid(null), 6000);
    return () => clearTimeout(timer);
  }, [said]);
  const top = Math.max(...programs.map((p) => (by === "cpu" ? p.cpu : p.memory)), by === "cpu" ? 5 : 200_000_000);
  const end = async (program: ProgramLoad) => {
    if (preview || !data) return;
    setBusy(program.name);
    try {
      const report = await callNative<EndReport>("dock_process_end", { pids: program.pids.slice(0, 128), name: program.name, seenAtMs: data.seenAt });
      setSaid(endText(program.label, report));
    } catch {
      setSaid({ text: `${program.label} ließ sich gerade nicht beenden.`, ok: false });
    }
    setBusy(null);
    setAsking(null);
    void list.refetch();
  };
  return (
    <section className="nova-w-procs" aria-label="Programme, die am meisten arbeiten">
      <div className="nova-w-procs-head">
        <span>{by === "cpu" ? "Arbeiten am meisten" : "Brauchen am meisten"}</span>
        {choose && (
          <Chips
            label="Sortieren nach"
            value={by}
            options={[
              { value: "cpu", label: "CPU" },
              { value: "memory", label: "RAM" },
            ]}
            onChange={(value) => {
              setBy(value);
              setAsking(null);
            }}
          />
        )}
      </div>
      {!data ? (
        <p className="nova-w-procs-note">{list.isError ? "Die Programme lassen sich gerade nicht lesen." : "Einen Moment …"}</p>
      ) : data.measuring && by === "cpu" ? (
        <p className="nova-w-procs-note">NOVA misst kurz …</p>
      ) : (
        <ul>
          {programs.map((program) => {
            const value = by === "cpu" ? program.cpu : program.memory;
            const endable = canEnd(program.name);
            if (asking === program.name) {
              return (
                <li key={program.name} className="nova-w-procs-ask" role="alertdialog" aria-label={`${program.label} beenden?`}>
                  <span>
                    <b>{program.label}</b> wirklich beenden? Ungespeichertes darin geht verloren.
                  </span>
                  <span className="nova-w-procs-ask-buttons">
                    <button type="button" className="nova-w-procs-no" onClick={() => setAsking(null)} disabled={busy !== null}>
                      Abbrechen
                    </button>
                    <button type="button" className="nova-w-procs-yes" onClick={() => void end(program)} disabled={busy !== null}>
                      {busy === program.name ? "Beende …" : "Beenden"}
                    </button>
                  </span>
                </li>
              );
            }
            return (
              <li key={program.name}>
                <ProgramMark program={program} />
                <span className="nova-w-procs-name">
                  <span>
                    {program.label}
                    {program.pids.length > 1 && <em>×{program.pids.length}</em>}
                  </span>
                  <i style={{ "--w": `${Math.max(3, (value / top) * 100).toFixed(1)}%`, "--c": by === "cpu" ? loadColor(program.cpu * 2) : "#a78bfa" } as CSSProperties} aria-hidden />
                </span>
                <b>{by === "cpu" ? cpuText(program.cpu) : formatBytesDe(program.memory)}</b>
                {endable ? (
                  <button type="button" className="nova-w-procs-end" aria-label={`${program.label} beenden`} title="Beenden" onClick={() => setAsking(program.name)}>
                    <Power size={13} />
                  </button>
                ) : (
                  <span className="nova-w-procs-end" aria-hidden />
                )}
              </li>
            );
          })}
        </ul>
      )}
      {said && (
        <p className="nova-w-procs-said" data-ok={said.ok || undefined} role="status">
          {said.text}
        </p>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------
// Rings: processor, memory, graphics
// ---------------------------------------------------------------------------

interface GaugeSpec {
  label: string;
  short: string;
  icon: typeof Cpu;
  read: (snapshot: NonNullable<ReturnType<typeof useSystemSnapshot>["data"]>) => number | null;
  history: (sample: MetricSample) => number | null;
}

function GaugeTile({ spec, size }: { spec: GaugeSpec; size: DockWidgetProps["size"] }) {
  const snapshot = useSystemSnapshot();
  const samples = useMetricHistory((s) => s.samples);
  const value = snapshot.data ? spec.read(snapshot.data) : null;
  const shown = value === null ? 0 : value;
  const color = loadColor(shown);
  return (
    <TileBox className="nova-w-gauge">
      <Ring value={shown / 100} color={color} size={size === "s" ? 3 : 2.9}>
        {size === "s" ? <b className="nova-w-num nova-w-num-small">{value === null ? "–" : Math.round(value)}</b> : <spec.icon size="1.1em" />}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{value === null ? "–" : `${Math.round(value)} %`}</b>
          <span className="nova-w-small">{spec.short}</span>
        </span>
      )}
      {size === "l" && <Spark className="nova-w-tile-spark" values={last(samples, 40).map(spec.history)} max={100} color={color} height={30} />}
    </TileBox>
  );
}

const CPU: GaugeSpec = { label: "Prozessor", short: "CPU", icon: Cpu, read: (s) => s.cpuUsage, history: (s) => s.cpu };
const MEMORY: GaugeSpec = { label: "Arbeitsspeicher", short: "RAM", icon: MemoryStick, read: (s) => ratioPercent(s.memoryUsed, s.memoryTotal), history: (s) => s.memory };
const GPU: GaugeSpec = { label: "Grafikkarte", short: "GPU", icon: Gauge, read: (s) => primaryGpuUsage(s), history: (s) => s.gpu };

function CpuCard({ preview }: DockWidgetProps) {
  const snapshot = useSystemSnapshot();
  const info = useSystemInfo();
  const samples = useMetricHistory((s) => s.samples);
  const live = useCpuTemperature(!preview);
  const temperature = preview ? 52 : live;
  const data = snapshot.data;
  const value = data?.cpuUsage ?? 0;
  return (
    <div className="nova-w-card nova-w-cpu-card">
      <CardHead icon={Cpu} title="Prozessor">
        {data?.cpuFrequencyMhz ? <span>{formatFrequencyDe(data.cpuFrequencyMhz)}</span> : null}
        {temperature !== null && (
          <span className="nova-w-heat" style={{ color: heatColor(temperature) }} title="Temperatur">
            <Thermometer size={12} />
            {degrees(temperature)}
          </span>
        )}
      </CardHead>
      <div className="nova-w-metric">
        <b style={{ color: loadColor(value) }}>{data ? Math.round(value) : "–"}</b>
        <span>%</span>
        <span className="nova-w-metric-note">{info.data?.cpuBrand ? prettifyCpuBrand(info.data.cpuBrand) : "Auslastung"}</span>
      </div>
      <Spark values={last(samples, 90).map((s) => s.cpu)} max={100} color={loadColor(value)} height={42} />
      {data && data.cpuPerCore.length > 0 && (
        <div className="nova-w-cores" aria-label="Auslastung je Kern">
          {data.cpuPerCore.map((core, i) => (
            <span key={i} title={`Kern ${i + 1}: ${Math.round(core)} %`}>
              <i style={{ height: `${Math.max(4, core)}%`, background: loadColor(core) }} />
            </span>
          ))}
        </div>
      )}
      <TopPrograms initial="cpu" preview={preview} choose />
      <p className="nova-w-foot">{info.data ? `${info.data.physicalCores ?? info.data.logicalCores} Kerne, ${info.data.logicalCores} Threads` : "Live, alle zwei Sekunden"}</p>
    </div>
  );
}

function MemoryCard({ preview }: DockWidgetProps) {
  const snapshot = useSystemSnapshot();
  const samples = useMetricHistory((s) => s.samples);
  const data = snapshot.data;
  const percent = data ? ratioPercent(data.memoryUsed, data.memoryTotal) : 0;
  return (
    <div className="nova-w-card nova-w-memory-card">
      <CardHead icon={MemoryStick} title="Arbeitsspeicher" />
      <div className="nova-w-metric">
        <b style={{ color: loadColor(percent) }}>{data ? Math.round(percent) : "–"}</b>
        <span>%</span>
        <span className="nova-w-metric-note">{data ? `${formatBytesDe(data.memoryUsed)} von ${formatBytesDe(data.memoryTotal, 0)}` : "belegt"}</span>
      </div>
      <div className="nova-w-bar" aria-hidden>
        <i style={{ width: `${percent}%`, background: loadColor(percent) }} />
      </div>
      <Spark values={last(samples, 90).map((s) => s.memory)} max={100} color={loadColor(percent)} height={42} />
      <TopPrograms initial="memory" preview={preview} choose={false} />
      <p className="nova-w-foot">{data && data.swapTotal > 0 ? `Auslagerung: ${formatBytesDe(data.swapUsed)} von ${formatBytesDe(data.swapTotal, 0)}` : "Frei: " + (data ? formatBytesDe(Math.max(0, data.memoryTotal - data.memoryUsed)) : "–")}</p>
    </div>
  );
}

function GpuCard({ preview }: DockWidgetProps) {
  const snapshot = useSystemSnapshot();
  const samples = useMetricHistory((s) => s.samples);
  const sensors = useGpuSensors(!preview);
  const gpus = snapshot.data?.gpus ?? [];
  const usage = snapshot.data ? primaryGpuUsage(snapshot.data) : null;
  const read: GpuSensors[] = preview ? [{ name: gpus[0]?.name ?? "Grafikkarte", celsius: 54, fanRpm: 1180 }] : (sensors.data ?? []);
  // The card the usage is about, else the first that tells its temperature.
  const sensor = read.find((s) => s.name === gpus[0]?.name && s.celsius !== null) ?? read.find((s) => s.celsius !== null) ?? null;
  const celsius = sensor?.celsius ?? null;
  return (
    <div className="nova-w-card">
      <CardHead icon={Gauge} title="Grafikkarte">
        {celsius !== null && (
          <span className="nova-w-heat" style={{ color: heatColor(celsius) }} title="Temperatur">
            <Thermometer size={12} />
            {degrees(celsius)}
          </span>
        )}
      </CardHead>
      <div className="nova-w-metric">
        <b style={{ color: loadColor(usage ?? 0) }}>{usage === null ? "–" : Math.round(usage)}</b>
        <span>%</span>
        <span className="nova-w-metric-note">{gpus[0]?.name ?? "Keine Werte vom Treiber"}</span>
      </div>
      <Spark values={last(samples, 90).map((s) => s.gpu)} max={100} color={loadColor(usage ?? 0)} height={50} />
      {sensor && celsius !== null && (
        <div className="nova-w-gpu-heat">
          <span className="nova-w-gpu-heat-row">
            <Thermometer size={13} style={{ color: heatColor(celsius) }} />
            <span>Temperatur</span>
            <b>{degrees(celsius)}</b>
          </span>
          <span className="nova-w-gpu-scale" aria-hidden>
            <i style={{ width: `${Math.min(100, Math.max(4, celsius))}%`, background: heatColor(celsius) }} />
          </span>
          <span className="nova-w-gpu-heat-row" data-fan={sensor.fanRpm !== null || undefined}>
            <Fan size={13} className="nova-w-fan" style={{ "--spin": sensor.fanRpm ? `${Math.max(0.35, 900 / sensor.fanRpm).toFixed(2)}s` : "0s" } as CSSProperties} />
            <span>Lüfter</span>
            <b>{sensor.fanRpm ? `${sensor.fanRpm.toLocaleString("de-DE")} U/min` : "steht still"}</b>
          </span>
        </div>
      )}
      {gpus.map((gpu, i) =>
        gpu.memoryTotal ? (
          <div key={`${gpu.name}-${i}`} className="nova-w-line">
            <span>Grafikspeicher</span>
            <b>
              {formatBytesDe(gpu.memoryUsed ?? 0)} / {formatBytesDe(gpu.memoryTotal, 0)}
            </b>
          </div>
        ) : null,
      )}
    </div>
  );
}

export const cpuWidget = defineWidget<Record<string, unknown>>({
  kind: "cpu",
  name: "Prozessor",
  description: "Wie viel dein Prozessor arbeitet – mit Verlauf, jedem Kern und den Programmen, die am meisten ziehen.",
  category: "system",
  icon: Cpu,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "cpu auslastung leistung kerne temperatur programme beenden task manager",
  cardWidth: 310,
  Tile: ({ size }) => <GaugeTile spec={CPU} size={size} />,
  Card: CpuCard,
});

export const memoryWidget = defineWidget<Record<string, unknown>>({
  kind: "memory",
  name: "Arbeitsspeicher",
  description: "Belegter Arbeitsspeicher, live, im Verlauf und wer am meisten braucht.",
  category: "system",
  icon: MemoryStick,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "ram speicher memory programme beenden",
  cardWidth: 300,
  Tile: ({ size }) => <GaugeTile spec={MEMORY} size={size} />,
  Card: MemoryCard,
});

export const gpuWidget = defineWidget<Record<string, unknown>>({
  kind: "gpu",
  name: "Grafikkarte",
  description: "Auslastung, Temperatur, Lüfter und Grafikspeicher deiner GPU – fürs Spielen und Rendern.",
  category: "system",
  icon: Gauge,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "gpu grafik gaming vram temperatur lüfter",
  cardWidth: 290,
  Tile: ({ size }) => <GaugeTile spec={GPU} size={size} />,
  Card: GpuCard,
});

// ---------------------------------------------------------------------------
// Netzwerk, with the ping for gamers
// ---------------------------------------------------------------------------

/** Mirrors `PingResult` in src-tauri/src/dock/ping.rs. */
export interface PingResult {
  bestMs: number | null;
  hosts: { name: string; address: string; ms: number | null }[];
  atMs: number;
}
export interface PingSample {
  at: number;
  /** null: no answer. */
  ms: number | null;
}

/** The last measurements, shared by the tile and the card (not kept: a fresh start is fine). */
const usePingHistory = create<{ samples: PingSample[] }>(() => ({ samples: [] }));

/** One more measurement (one per second at most), the newest `keep`. */
export function addPing(samples: readonly PingSample[], sample: PingSample, keep = 40): PingSample[] {
  const before = samples.at(-1);
  if (before && Math.abs(sample.at - before.at) < 1000) return [...samples];
  return [...samples, sample].slice(-keep);
}

/** How a ping feels in a game. */
export function pingQuality(ms: number | null): { label: string; color: string; bars: number } {
  if (ms === null) return { label: "Keine Antwort", color: "#f87171", bars: 0 };
  if (ms < 30) return { label: "Super für Spiele", color: "#4ade80", bars: 4 };
  if (ms < 60) return { label: "Gut", color: "#a3e635", bars: 3 };
  if (ms < 100) return { label: "Geht so", color: "#fbbf24", bars: 2 };
  if (ms < 150) return { label: "Spürbar langsam", color: "#fb923c", bars: 1 };
  return { label: "Hoch", color: "#f87171", bars: 1 };
}

/** Jitter (the mean jump between answers), loss (share without answer, %), average. */
export function pingStats(samples: readonly PingSample[]): { jitter: number | null; loss: number; average: number | null } {
  if (!samples.length) return { jitter: null, loss: 0, average: null };
  const answered = samples.map((s) => s.ms).filter((ms): ms is number => ms !== null);
  const jumps = answered.slice(1).map((ms, i) => Math.abs(ms - answered[i]!));
  return {
    jitter: jumps.length ? jumps.reduce((a, b) => a + b, 0) / jumps.length : null,
    loss: Math.round(((samples.length - answered.length) / samples.length) * 100),
    average: answered.length ? answered.reduce((a, b) => a + b, 0) / answered.length : null,
  };
}

function usePing(every: number, enabled: boolean) {
  return useQuery({
    queryKey: ["dock", "ping"],
    queryFn: async () => {
      const result = await callNative<PingResult>("dock_ping");
      usePingHistory.setState((s) => ({ samples: addPing(s.samples, { at: result.atMs, ms: result.bestMs }) }));
      return result;
    },
    enabled,
    refetchInterval: every,
    retry: false,
  });
}

const SAMPLE_PINGS: PingSample[] = [16, 15, 17, 15, 22, 16, 15, 14, 18, 16, 15, 31, 17, 15, 16, 15, 14, 16, 15, 16].map((ms, i) => ({ at: i * 2000, ms }));
const SAMPLE_PING: PingResult = {
  bestMs: 16,
  hosts: [
    { name: "Cloudflare", address: "1.1.1.1", ms: 16 },
    { name: "Google", address: "8.8.8.8", ms: 18 },
    { name: "Quad9", address: "9.9.9.9", ms: 17 },
  ],
  atMs: 0,
};

function Bars({ level, color }: { level: number; color: string }) {
  return (
    <span className="nova-w-ping-bars" style={{ "--q": color } as CSSProperties} aria-hidden>
      {[1, 2, 3, 4].map((bar) => (
        <i key={bar} data-on={bar <= level || undefined} />
      ))}
    </span>
  );
}

/** The ping as little columns, the newest right; a missing answer as a red stroke on top. */
function PingHistory({ samples }: { samples: readonly PingSample[] }) {
  const shown = samples.slice(-30);
  const top = Math.max(60, ...shown.map((s) => s.ms ?? 0));
  return (
    <div className="nova-w-ping-history" aria-label="Verlauf">
      {Array.from({ length: 30 - shown.length }, (_, i) => (
        <i key={`e${i}`} data-empty />
      ))}
      {shown.map((sample) => (
        <i
          key={sample.at}
          data-lost={sample.ms === null || undefined}
          title={sample.ms === null ? "keine Antwort" : `${Math.round(sample.ms)} ms`}
          style={sample.ms === null ? undefined : ({ height: `${Math.max(8, (sample.ms / top) * 100)}%`, background: pingQuality(sample.ms).color } as CSSProperties)}
        />
      ))}
    </div>
  );
}

function PingPanel({ preview }: { preview: boolean }) {
  const ping = usePing(2000, !preview);
  const kept = usePingHistory((s) => s.samples);
  const samples = preview ? SAMPLE_PINGS : kept;
  const result = preview ? SAMPLE_PING : ping.data;
  const ms = result?.bestMs ?? null;
  const quality = pingQuality(ms);
  const stats = pingStats(samples.slice(-30));
  const waiting = !result;
  return (
    <div className="nova-w-ping" style={{ "--q": quality.color } as CSSProperties}>
      <div className="nova-w-ping-head">
        <span className="nova-w-net-line">
          <Activity size={13} strokeWidth={2.4} /> Ping
        </span>
        <b>{waiting ? "…" : ms === null ? "offline" : `${Math.round(ms)} ms`}</b>
        {!waiting && (
          <span className="nova-w-ping-label">
            <Bars level={quality.bars} color={quality.color} />
            {quality.label}
          </span>
        )}
      </div>
      <PingHistory samples={samples} />
      <div className="nova-w-ping-facts">
        <span>
          Schwankung <b>{stats.jitter === null ? "–" : `${Math.round(stats.jitter)} ms`}</b>
        </span>
        <span>
          Verlust <b data-bad={stats.loss > 0 || undefined}>{stats.loss} %</b>
        </span>
        {result && (
          <span className="nova-w-ping-hosts" title={result.hosts.map((h) => `${h.name} (${h.address}): ${h.ms === null ? "keine Antwort" : `${Math.round(h.ms)} ms`}`).join("\n")}>
            {result.hosts.map((h) => (h.ms === null ? "–" : Math.round(h.ms))).join(" · ")}
          </span>
        )}
      </div>
      {ping.isError && !preview && <p className="nova-w-foot">Der Ping lässt sich gerade nicht messen.</p>}
    </div>
  );
}

interface NetworkConfig {
  /** What the tile shows. */
  show: "rate" | "ping";
}

function PingTile({ size, preview }: { size: DockWidgetProps["size"]; preview: boolean }) {
  const ping = usePing(15_000, !preview);
  const kept = usePingHistory((s) => s.samples);
  const ms = preview ? 16 : (ping.data?.bestMs ?? null);
  const known = preview || ping.data !== undefined;
  const quality = pingQuality(ms);
  return (
    <TileBox className="nova-w-net nova-w-ping-tile" style={{ "--q": quality.color } as CSSProperties}>
      {size === "s" ? (
        <span className="nova-w-stack nova-w-ping-s">
          <b>{!known ? "…" : ms === null ? "–" : Math.round(ms)}</b>
          <span>ms</span>
        </span>
      ) : (
        <>
          <Bars level={known ? quality.bars : 0} color={quality.color} />
          <span className="nova-w-stack">
            <b className="nova-w-big">{!known ? "…" : ms === null ? "offline" : `${Math.round(ms)} ms`}</b>
            <span className="nova-w-small">{known ? quality.label : "Ping"}</span>
          </span>
          {size === "l" && <Spark className="nova-w-tile-spark" values={(preview ? SAMPLE_PINGS : kept).slice(-20).map((s) => s.ms)} color={quality.color} height={30} />}
        </>
      )}
    </TileBox>
  );
}

function NetworkTile({ size, config, preview }: DockWidgetProps<NetworkConfig>) {
  const snapshot = useSystemSnapshot();
  const samples = useMetricHistory((s) => s.samples);
  if (config.show === "ping") return <PingTile size={size} preview={preview} />;
  const net = snapshot.data?.network ?? null;
  if (size === "s") {
    return (
      <TileBox className="nova-w-net">
        <span className="nova-w-stack nova-w-net-s">
          <ArrowDown size="0.95em" strokeWidth={2.6} />
          <b>{formatRate(net?.rxPerSec, true)}</b>
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox className="nova-w-net">
      <span className="nova-w-stack">
        <span className="nova-w-net-line" data-dir="down">
          <ArrowDown size="0.95em" strokeWidth={2.6} />
          {formatRate(net?.rxPerSec)}
        </span>
        <span className="nova-w-net-line" data-dir="up">
          <ArrowUp size="0.95em" strokeWidth={2.6} />
          {formatRate(net?.txPerSec)}
        </span>
      </span>
      {size === "l" && <Spark className="nova-w-tile-spark" values={last(samples, 40).map((s) => s.rx)} color="#38bdf8" height={30} />}
    </TileBox>
  );
}

function NetworkCard({ config, setConfig, preview }: DockWidgetProps<NetworkConfig>) {
  const snapshot = useSystemSnapshot();
  const samples = useMetricHistory((s) => s.samples);
  const net = snapshot.data?.network ?? null;
  const recent = last(samples, 90);
  return (
    <div className="nova-w-card nova-w-network-card">
      <CardHead icon={Network} title="Netzwerk" />
      <div className="nova-w-net-pair">
        <div>
          <span className="nova-w-net-line" data-dir="down">
            <ArrowDown size={13} strokeWidth={2.6} /> Empfangen
          </span>
          <b>{formatRate(net?.rxPerSec)}</b>
          <Spark values={recent.map((s) => s.rx)} color="#38bdf8" height={36} />
        </div>
        <div>
          <span className="nova-w-net-line" data-dir="up">
            <ArrowUp size={13} strokeWidth={2.6} /> Gesendet
          </span>
          <b>{formatRate(net?.txPerSec)}</b>
          <Spark values={recent.map((s) => s.tx)} color="#a78bfa" height={36} />
        </div>
      </div>
      <PingPanel preview={preview} />
      <div className="nova-w-network-show">
        <span>In der Kachel</span>
        <Chips
          label="Die Kachel zeigt"
          value={config.show}
          options={[
            { value: "rate", label: "Tempo" },
            { value: "ping", label: "Ping" },
          ]}
          onChange={(show) => setConfig({ show })}
        />
      </div>
      <p className="nova-w-foot">{net ? `Seit dem Start: ${formatBytesDe(net.totalRx)} empfangen, ${formatBytesDe(net.totalTx)} gesendet` : "Kein Netzwerk gefunden"}</p>
    </div>
  );
}

export const networkWidget = defineWidget<NetworkConfig>({
  kind: "network",
  name: "Netzwerk",
  description: "Was herein- und hinausgeht, live – und dein Ping fürs Zocken.",
  category: "system",
  icon: Network,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { show: "rate" },
  keywords: "internet download upload geschwindigkeit wlan ping latenz gaming lag",
  cardWidth: 300,
  network: true,
  Tile: NetworkTile,
  Card: NetworkCard,
});

// ---------------------------------------------------------------------------
// Laufwerke
// ---------------------------------------------------------------------------

function DrivesTile({ size }: DockWidgetProps) {
  const volumes = useStorageVolumes();
  const main = volumes.data?.find((v) => /^c:/i.test(v.mountPoint)) ?? volumes.data?.[0];
  const used = main ? ratioPercent(main.totalBytes - main.availableBytes, main.totalBytes) : 0;
  const color = loadColor(used);
  return (
    <TileBox className="nova-w-drives">
      <Ring value={used / 100} color={color} size={size === "s" ? 3 : 2.9}>
        {size === "s" ? <b className="nova-w-num nova-w-num-small">{main ? main.mountPoint.slice(0, 1) : "–"}</b> : <HardDrive size="1.1em" />}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{main ? formatBytesDe(main.availableBytes, 0) : "–"}</b>
          <span className="nova-w-small">frei auf {main ? main.mountPoint.replace(/\\$/, "") : "C:"}</span>
        </span>
      )}
    </TileBox>
  );
}

function DrivesCard(_: DockWidgetProps) {
  const volumes = useStorageVolumes();
  return (
    <div className="nova-w-card">
      <CardHead icon={HardDrive} title="Laufwerke" />
      <ul className="nova-w-drive-list">
        {(volumes.data ?? []).map((volume) => {
          const used = ratioPercent(volume.totalBytes - volume.availableBytes, volume.totalBytes);
          const Icon = volume.removable ? Usb : HardDrive;
          return (
            <li key={volume.mountPoint}>
              <Icon size={16} aria-hidden />
              <span className="nova-w-stack">
                <b>
                  {volume.name || "Lokaler Datenträger"} ({volume.mountPoint.replace(/\\$/, "")})
                </b>
                <span className="nova-w-bar" aria-hidden>
                  <i style={{ width: `${used}%`, background: loadColor(used) }} />
                </span>
                <span className="nova-w-small">
                  {formatBytesDe(volume.availableBytes)} frei von {formatBytesDe(volume.totalBytes, 0)}
                  {volume.kind !== "unknown" ? ` · ${volume.kind.toUpperCase()}` : ""}
                </span>
              </span>
            </li>
          );
        })}
        {volumes.data?.length === 0 && <li className="nova-w-small">Keine Laufwerke gefunden.</li>}
      </ul>
    </div>
  );
}

export const drivesWidget = defineWidget<Record<string, unknown>>({
  kind: "drives",
  name: "Laufwerke",
  description: "Wie voll deine Laufwerke sind – C: im Ring, alle in der Karte.",
  category: "system",
  icon: HardDrive,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "festplatte ssd speicherplatz usb",
  cardWidth: 300,
  Tile: DrivesTile,
  Card: DrivesCard,
});
