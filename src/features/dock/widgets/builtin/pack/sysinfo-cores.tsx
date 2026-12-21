import { useQuery } from "@tanstack/react-query";
import { AppWindow, Check, Clock, Copy, Cpu, Gauge, Laptop, MemoryStick, MonitorCog } from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { type CSSProperties, useEffect, useState } from "react";
import { type SystemInfo, type SystemSnapshot } from "@/features/system/api";
import { formatBytesDe, formatFrequencyDe, prettifyCpuBrand } from "@/lib/format";
import { callNative, isDesktop } from "@/lib/native";
import { Btn, CardHead, Chips, loadColor, Spark, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./sysinfo-cores.css";

// ===========================================================================
// Shared: the snapshot and what is read from it
// ===========================================================================

const SAMPLE_CORES: readonly number[] = [34, 12, 58, 7, 71, 20, 43, 9, 26, 15, 64, 31, 5, 48, 22, 38];

const SAMPLE_SNAPSHOT: SystemSnapshot = {
  timestampMs: 0,
  cpuUsage: 32,
  cpuPerCore: [...SAMPLE_CORES],
  cpuFrequencyMhz: 3800,
  memoryUsed: 14 * 1024 ** 3,
  memoryTotal: 32 * 1024 ** 3,
  swapUsed: 0,
  swapTotal: 0,
  uptimeSeconds: 3 * 86_400 + 5 * 3600,
  gpus: [{ name: "NVIDIA GeForce RTX 4070", vendor: "NVIDIA", usage: 12, memoryUsed: 2 * 1024 ** 3, memoryTotal: 12 * 1024 ** 3 }],
  network: null,
};

const SAMPLE_INFO: SystemInfo = {
  osName: "Windows 11 Pro",
  osVersion: "11 (26200)",
  kernelVersion: "26200",
  hostName: "NOVA-PC",
  arch: "x86_64",
  cpuBrand: "AMD Ryzen 7 5800X 8-Core Processor",
  physicalCores: 8,
  logicalCores: 16,
  totalMemory: 32 * 1024 ** 3,
  userName: null,
};

function useSnapshot(preview: boolean, every: number): SystemSnapshot | undefined {
  const query = useQuery({
    queryKey: ["dock", "pk-snapshot", every],
    queryFn: () => callNative<SystemSnapshot>("system_snapshot"),
    enabled: !preview && isDesktop(),
    refetchInterval: every,
    retry: false,
  });
  return preview ? SAMPLE_SNAPSHOT : query.data;
}

function useInfo(preview: boolean): SystemInfo | undefined {
  const query = useQuery({
    queryKey: ["dock", "pk-info"],
    queryFn: () => callNative<SystemInfo>("system_info"),
    enabled: !preview && isDesktop(),
    staleTime: Number.POSITIVE_INFINITY,
    retry: false,
  });
  return preview ? SAMPLE_INFO : query.data;
}

const mean = (values: readonly number[]) => (values.length ? values.reduce((a, b) => a + b, 0) / values.length : 0);

// ===========================================================================
// PC-Steckbrief
// ===========================================================================

/** "AMD Ryzen 7 5800X 8-Core Processor" becomes "AMD Ryzen 7 5800X". */
export function shortCpu(brand: string | null | undefined): string {
  if (!brand) return "Prozessor";
  const short = prettifyCpuBrand(brand)
    .replace(/\s+\d+-Core(\s+Processor)?$/i, "")
    .replace(/\s+Processor$/i, "")
    .trim();
  return short || brand;
}

const shortGpu = (name: string) =>
  name
    .replace(/\((R|TM)\)/gi, "")
    .replace(/^NVIDIA\s+/i, "")
    .replace(/\s+/g, " ")
    .trim();

function uptimeText(seconds: number | null | undefined): string | null {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) return null;
  const minutes = Math.floor(seconds / 60);
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  if (days > 0) return `${days} ${days === 1 ? "Tag" : "Tage"}${hours ? ` ${hours} Std.` : ""}`;
  if (hours > 0) return `${hours} Std.${minutes % 60 ? ` ${minutes % 60} Min.` : ""}`;
  return `${minutes} Min.`;
}

interface Spec {
  id: string;
  label: string;
  icon: LucideIcon;
  value: string;
  sub: string | null;
}

function buildSpecs(info: SystemInfo | undefined, snapshot: SystemSnapshot | undefined): Spec[] {
  const specs: Spec[] = [];
  if (info) {
    const cores = info.physicalCores ?? info.logicalCores;
    const speed = snapshot?.cpuFrequencyMhz ? `, ${formatFrequencyDe(snapshot.cpuFrequencyMhz)}` : "";
    specs.push({ id: "cpu", label: "Prozessor", icon: Cpu, value: info.cpuBrand ? prettifyCpuBrand(info.cpuBrand) : "Unbekannt", sub: `${cores} Kerne, ${info.logicalCores} Threads${speed}` });
  }
  const gpus = snapshot?.gpus ?? [];
  gpus.forEach((gpu, i) => {
    specs.push({ id: `gpu-${i}`, label: gpus.length > 1 ? `Grafik ${i + 1}` : "Grafik", icon: Gauge, value: shortGpu(gpu.name), sub: gpu.memoryTotal ? `${formatBytesDe(gpu.memoryTotal, 0)} Grafikspeicher` : null });
  });
  const memory = info?.totalMemory ?? snapshot?.memoryTotal;
  if (memory) specs.push({ id: "ram", label: "Arbeitsspeicher", icon: MemoryStick, value: formatBytesDe(memory, 0), sub: snapshot ? `${formatBytesDe(snapshot.memoryUsed)} belegt` : null });
  if (info) {
    specs.push({ id: "os", label: "Windows", icon: AppWindow, value: info.osName ?? "Windows", sub: [info.osVersion ? `Version ${info.osVersion}` : null, /64|aarch/i.test(info.arch) ? "64 Bit" : info.arch].filter(Boolean).join(", ") || null });
    if (info.hostName) specs.push({ id: "host", label: "Gerätename", icon: Laptop, value: info.hostName, sub: null });
  }
  const up = uptimeText(snapshot?.uptimeSeconds);
  if (up) specs.push({ id: "up", label: "Läuft seit", icon: Clock, value: up, sub: null });
  return specs;
}

const specLine = (spec: Spec) => `${spec.label}: ${spec.value}${spec.sub ? ` (${spec.sub})` : ""}`;

async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

function SysinfoTile({ preview, size }: DockWidgetProps) {
  const info = useInfo(preview);
  const snapshot = useSnapshot(preview, 30_000);
  const memory = info?.totalMemory ?? snapshot?.memoryTotal ?? 0;
  const ram = memory ? formatBytesDe(memory, 0) : "–";
  if (size === "s") {
    return (
      <TileBox className="pk-sysinfo-cores-tile-col">
        <Cpu size="1.45em" strokeWidth={2.1} style={{ color: "var(--dock-accent)" }} aria-hidden />
        <b className="pk-sysinfo-cores-tile-ram">{ram}</b>
      </TileBox>
    );
  }
  const gpu = snapshot?.gpus[0];
  const threads = info ? `${info.logicalCores} Threads` : "";
  return (
    <TileBox>
      <span className="pk-sysinfo-cores-glyph">
        <Cpu size="1.3em" strokeWidth={2.1} />
      </span>
      <span className="pk-sysinfo-cores-lines">
        <b>{shortCpu(info?.cpuBrand)}</b>
        <span>{[ram, threads].filter(Boolean).join(" · ")}</span>
        {size === "l" && <span>{gpu ? shortGpu(gpu.name) : (info?.osName ?? "")}</span>}
      </span>
    </TileBox>
  );
}

function SysinfoCard({ preview }: DockWidgetProps) {
  const info = useInfo(preview);
  const snapshot = useSnapshot(preview, 30_000);
  const [copied, setCopied] = useState<string | null>(null);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(null), 1600);
    return () => clearTimeout(timer);
  }, [copied]);
  const specs = buildSpecs(info, snapshot);
  const copy = async (id: string, text: string) => {
    if (preview) return;
    if (await copyText(text)) setCopied(id);
  };
  return (
    <div className="nova-w-card pk-sysinfo-cores-card">
      <CardHead icon={MonitorCog} title="PC-Steckbrief">
        {specs.length > 0 && (
          <Btn tone="ghost" label="Alles kopieren" onClick={() => void copy("all", specs.map(specLine).join("\n"))}>
            {copied === "all" ? <Check size={13} /> : <Copy size={13} />}
            {copied === "all" ? "Kopiert" : "Alles"}
          </Btn>
        )}
      </CardHead>
      {specs.length === 0 ? (
        <p className="pk-sysinfo-cores-empty">Ich schaue mir deinen PC an …</p>
      ) : (
        <ul className="pk-sysinfo-cores-list">
          {specs.map((spec) => (
            <li key={spec.id}>
              <button type="button" className="pk-sysinfo-cores-row" data-done={copied === spec.id || undefined} title={`${spec.label} kopieren`} onClick={() => void copy(spec.id, spec.value)}>
                <span className="pk-sysinfo-cores-row-icon">
                  <spec.icon size={15} />
                </span>
                <span className="pk-sysinfo-cores-row-text">
                  <small>{spec.label}</small>
                  <b>{spec.value}</b>
                  {spec.sub && <span>{spec.sub}</span>}
                </span>
                <span className="pk-sysinfo-cores-row-copy" aria-hidden>
                  {copied === spec.id ? <Check size={13} /> : <Copy size={13} />}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      <p className="nova-w-foot">Tipp: Ein Klick auf eine Zeile kopiert sie, zum Beispiel für Support oder Foren.</p>
    </div>
  );
}

export const sysinfoWidget = defineWidget<Record<string, unknown>>({
  kind: "sysinfo",
  name: "PC-Steckbrief",
  description: "Prozessor, Grafikkarte, Arbeitsspeicher und Windows-Version deines PCs auf einen Blick, mit einem Klick kopiert.",
  category: "system",
  icon: MonitorCog,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "pc steckbrief systeminfo spezifikationen hardware prozessor cpu grafikkarte gpu ram speicher windows version build gerät rechner specs kopieren",
  cardWidth: 320,
  Tile: SysinfoTile,
  Card: SysinfoCard,
});

// ===========================================================================
// CPU-Kerne
// ===========================================================================

type CoresView = "bars" | "list";
interface CoresConfig {
  view: CoresView;
}

/** Many cores shown as at most `max` bars: neighbours are averaged. */
export function bucketCores(values: readonly number[], max: number): number[] {
  if (values.length <= max) return [...values];
  const per = values.length / max;
  const out: number[] = [];
  for (let i = 0; i < max; i++) out.push(mean(values.slice(Math.floor(i * per), Math.floor((i + 1) * per))));
  return out;
}

const clampPercent = (value: number) => (Number.isFinite(value) ? Math.min(100, Math.max(0, value)) : 0);

function CoresTile({ preview, size }: DockWidgetProps<CoresConfig>) {
  const snapshot = useSnapshot(preview, 3000);
  const cores = (snapshot?.cpuPerCore ?? []).map(clampPercent);
  const shown = bucketCores(cores, size === "s" ? 12 : size === "m" ? 16 : 24);
  const average = cores.length ? mean(cores) : null;
  const slots = shown.length || 8;
  return (
    <TileBox>
      <span className="pk-sysinfo-cores-bars" style={{ "--n": slots } as CSSProperties} role="img" aria-label="Last jedes Kerns">
        {(shown.length ? shown : Array.from({ length: slots }, () => 0)).map((value, i) => (
          <span key={i}>
            <i style={{ height: `${Math.max(6, value)}%`, background: loadColor(value) }} />
          </span>
        ))}
      </span>
      {size !== "s" && (
        <span className="pk-sysinfo-cores-tile-text">
          <b className="nova-w-big" style={{ color: average === null ? undefined : loadColor(average) }}>
            {average === null ? "–" : `${Math.round(average)} %`}
          </b>
          <span className="nova-w-small">{cores.length ? `${cores.length} Kerne` : "Kerne"}</span>
        </span>
      )}
    </TileBox>
  );
}

function CoresCard({ preview, config, setConfig }: DockWidgetProps<CoresConfig>) {
  const snapshot = useSnapshot(preview, 2000);
  const cores = (snapshot?.cpuPerCore ?? []).map(clampPercent);
  const average = cores.length ? mean(cores) : (snapshot?.cpuUsage ?? 0);
  const [history, setHistory] = useState<number[]>(() => (preview ? [18, 24, 31, 27, 40, 36, 29, 33, 45, 38, 32, 35] : []));
  const stamp = snapshot?.timestampMs ?? null;
  useEffect(() => {
    if (preview || stamp === null) return;
    setHistory((before) => [...before, average].slice(-40));
  }, [preview, stamp, average]);
  const view: CoresView = config.view === "list" ? "list" : "bars";
  let peak = 0;
  let calm = 0;
  cores.forEach((value, i) => {
    if (value > (cores[peak] ?? 0)) peak = i;
    if (value < (cores[calm] ?? 0)) calm = i;
  });
  const hasCores = cores.length > 0;
  return (
    <div className="nova-w-card pk-sysinfo-cores-card">
      <CardHead icon={Cpu} title="CPU-Kerne">
        {snapshot?.cpuFrequencyMhz ? <span>{formatFrequencyDe(snapshot.cpuFrequencyMhz)}</span> : null}
      </CardHead>
      <div className="nova-w-metric">
        <b style={{ color: loadColor(average) }}>{snapshot ? Math.round(average) : "–"}</b>
        <span>%</span>
        <span className="nova-w-metric-note">{hasCores ? `${cores.length} Kerne (Threads)` : "Gesamtlast"}</span>
      </div>
      <Spark values={history} max={100} color={loadColor(average)} height={34} />
      {hasCores ? (
        <>
          <div className="pk-sysinfo-cores-stats">
            <div className="pk-sysinfo-cores-stat">
              <small>Spitze</small>
              <b style={{ color: loadColor(cores[peak] ?? 0) }}>{Math.round(cores[peak] ?? 0)} %</b>
              <span>Kern {peak + 1}</span>
            </div>
            <div className="pk-sysinfo-cores-stat">
              <small>Ruhigster</small>
              <b>{Math.round(cores[calm] ?? 0)} %</b>
              <span>Kern {calm + 1}</span>
            </div>
            <div className="pk-sysinfo-cores-stat">
              <small>Unterschied</small>
              <b>{Math.round((cores[peak] ?? 0) - (cores[calm] ?? 0))} %</b>
              <span>{(cores[peak] ?? 0) - (cores[calm] ?? 0) > 50 ? "ungleich verteilt" : "gleichmäßig"}</span>
            </div>
          </div>
          <div className="pk-sysinfo-cores-viewhead">
            <span className="nova-w-small">Last je Kern</span>
            <Chips<CoresView>
              label="Ansicht"
              value={view}
              options={[
                { value: "bars", label: "Balken" },
                { value: "list", label: "Liste" },
              ]}
              onChange={(next) => setConfig({ view: next })}
            />
          </div>
          {view === "bars" ? (
            <div className="pk-sysinfo-cores-columns" style={{ "--n": cores.length } as CSSProperties} aria-label="Auslastung je Kern">
              {cores.map((value, i) => (
                <div key={i} className="pk-sysinfo-cores-col" data-hot={i === peak || undefined} title={`Kern ${i + 1}: ${Math.round(value)} %`}>
                  <span>
                    <i style={{ height: `${Math.max(3, value)}%`, background: loadColor(value) }} />
                  </span>
                  {cores.length <= 16 && <em>{i + 1}</em>}
                </div>
              ))}
            </div>
          ) : (
            <div className="pk-sysinfo-cores-grid" aria-label="Auslastung je Kern">
              {cores.map((value, i) => (
                <div key={i} className="pk-sysinfo-cores-line">
                  <em>K{i + 1}</em>
                  <span aria-hidden>
                    <i style={{ width: `${Math.max(3, value)}%`, background: loadColor(value) }} />
                  </span>
                  <b>{Math.round(value)}</b>
                </div>
              ))}
            </div>
          )}
        </>
      ) : (
        <p className="pk-sysinfo-cores-empty">{snapshot ? "Windows nennt gerade keine Werte je Kern." : "Ich messe kurz …"}</p>
      )}
      <p className="nova-w-foot">Live, alle zwei Sekunden</p>
    </div>
  );
}

export const coresWidget = defineWidget<CoresConfig>({
  kind: "cores",
  name: "CPU-Kerne",
  description: "Die Last jedes einzelnen Prozessorkerns als kleine Balken, im Dock und in der Karte mit Spitze und Verlauf.",
  category: "system",
  icon: Cpu,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { view: "bars" },
  keywords: "cpu kerne kern threads auslastung last balken prozessor einzelne cores auslastung verteilung gaming",
  cardWidth: 320,
  Tile: CoresTile,
  Card: CoresCard,
});
