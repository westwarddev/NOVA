import { useQuery } from "@tanstack/react-query";
import { Cpu, Fan, Flame, Gauge, HardDrive, Thermometer, type LucideIcon } from "lucide-react";
import { useEffect, useState, type CSSProperties } from "react";
import type { TemperatureSensor } from "@/features/system/api";
import { callNative, isDesktop } from "@/lib/native";
import { Btn, CardHead, Chips, Ring, Spark, Stepper, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import { cpuTemperature, heatColor } from "../system";
import "./temps-hotspot.css";

// ===========================================================================
// What both widgets read: the processor and the drives (Windows' sensors, often few on a
// desktop) and the graphics card (its driver). The same questions the CPU and GPU widgets
// ask, so the answers are shared.
// ===========================================================================

/** Mirrors `GpuSensors` in src-tauri/src/dock/procs.rs. */
interface GpuSensors {
  name: string;
  celsius: number | null;
  fanRpm: number | null;
}

interface Reading {
  id: string;
  label: string;
  kind: "cpu" | "gpu" | "drive";
  celsius: number;
  /** A second line: the card's name, its fan. */
  detail: string | null;
}

const KIND_ICON: Record<Reading["kind"], LucideIcon> = { cpu: Cpu, gpu: Gauge, drive: HardDrive };

const SAMPLE_READINGS: Reading[] = [
  { id: "cpu", label: "Prozessor", kind: "cpu", celsius: 52, detail: null },
  { id: "gpu-0", label: "Grafikkarte", kind: "gpu", celsius: 71, detail: "Radeon RX 6600 · 1.180 U/min" },
  { id: "drive-0", label: "Laufwerk", kind: "drive", celsius: 41, detail: "NVMe SSD" },
];
const SAMPLE_TRAIL = [48, 49, 52, 55, 61, 66, 64, 68, 70, 69, 72, 71, 70, 71];

const DRIVE_SENSOR = /nvme|ssd|disk|drive|hdd|laufwerk|storage/i;

const rounded = (celsius: number) => Math.round(celsius);

function readingsOf(sensors: readonly TemperatureSensor[] | undefined, gpus: readonly GpuSensors[] | undefined): Reading[] {
  const list: Reading[] = [];
  const cpu = cpuTemperature(sensors);
  if (cpu !== null) list.push({ id: "cpu", label: "Prozessor", kind: "cpu", celsius: cpu, detail: null });
  const cards = (gpus ?? []).filter((g) => g.celsius !== null && Number.isFinite(g.celsius) && g.celsius > 0);
  cards.forEach((card, i) => {
    const fan = card.fanRpm ? `${card.fanRpm.toLocaleString("de-DE")} U/min` : null;
    list.push({ id: `gpu-${i}`, label: cards.length > 1 ? `Grafikkarte ${i + 1}` : "Grafikkarte", kind: "gpu", celsius: card.celsius ?? 0, detail: [card.name, fan].filter(Boolean).join(" · ") || null });
  });
  (sensors ?? [])
    .filter((s) => Number.isFinite(s.celsius) && s.celsius > 0 && DRIVE_SENSOR.test(s.label) && !/gpu|graphics/i.test(s.label))
    .forEach((s, i) => list.push({ id: `drive-${i}`, label: "Laufwerk", kind: "drive", celsius: s.celsius, detail: s.label.trim() || null }));
  return list;
}

const hottest = (readings: readonly Reading[]): Reading | null => readings.reduce<Reading | null>((top, r) => (top === null || r.celsius > top.celsius ? r : top), null);

function useHeat(preview: boolean, open: boolean) {
  const live = !preview && isDesktop();
  const sensors = useQuery({ queryKey: ["dock", "temperatures"], queryFn: () => callNative<TemperatureSensor[]>("system_temperatures"), enabled: live, refetchInterval: open ? 5000 : 15_000, staleTime: 4000, retry: false });
  const gpus = useQuery({ queryKey: ["dock", "gpu-sensors"], queryFn: () => callNative<GpuSensors[]>("dock_gpu_sensors"), enabled: live, refetchInterval: open ? 4000 : 15_000, staleTime: 3000, retry: false });
  const readings = preview ? SAMPLE_READINGS : readingsOf(sensors.data, gpus.data);
  return { readings, loading: live && (sensors.isLoading || gpus.isLoading), stamp: Math.max(sensors.dataUpdatedAt, gpus.dataUpdatedAt) };
}

/** The last readings of the hottest part, kept only while the card is open. */
function useTrail(value: number | null, stamp: number, keep: boolean): number[] {
  const [trail, setTrail] = useState<number[]>([]);
  useEffect(() => {
    if (!keep || value === null) return;
    setTrail((now) => [...now.slice(-39), value]);
  }, [stamp, value, keep]);
  return trail;
}

const clamp01 = (value: number) => Math.min(1, Math.max(0, Number.isFinite(value) ? value : 0));
/** Where a temperature sits on the 20–100 °C scale, in percent. */
const scaleAt = (celsius: number) => clamp01((celsius - 20) / 80) * 100;

type Unit = "c" | "f";
const UNIT_OPTIONS = [
  { value: "c" as const, label: "°C" },
  { value: "f" as const, label: "°F" },
];
const inUnit = (celsius: number, unit: Unit) => (unit === "f" ? (celsius * 9) / 5 + 32 : celsius);
const degrees = (celsius: number, unit: Unit) => `${rounded(inUnit(celsius, unit))} °${unit === "f" ? "F" : "C"}`;
const tag = (celsius: number, unit: Unit) => `${rounded(inUnit(celsius, unit))}°`;

/** Every part with its bar: the same list in both cards. */
function ReadingList({ readings, unit, colorOf }: { readings: readonly Reading[]; unit: Unit; colorOf: (celsius: number) => string }) {
  return (
    <ul className="pk-temps-hotspot-list">
      {readings.map((reading) => {
        const Icon = reading.kind === "gpu" && reading.detail?.includes("U/min") ? Fan : KIND_ICON[reading.kind];
        const color = colorOf(reading.celsius);
        return (
          <li key={reading.id} style={{ "--pk-c": color, "--at": `${scaleAt(reading.celsius).toFixed(0)}%` } as CSSProperties}>
            <Icon size={14} aria-hidden />
            <span className="pk-temps-hotspot-name">
              {reading.label}
              {reading.detail && <small title={reading.detail}>{reading.detail}</small>}
            </span>
            <span className="pk-temps-hotspot-meter" aria-hidden>
              <i />
            </span>
            <b style={{ color }}>{degrees(reading.celsius, unit)}</b>
          </li>
        );
      })}
    </ul>
  );
}

const NO_SENSORS = "Windows meldet auf diesem PC keine Temperaturen. Die Grafikkarte verrät meist ihre eigene, sonst bleibt es leer.";

// ===========================================================================
// Temperaturen
// ===========================================================================

interface TempsConfig {
  unit: Unit;
}

const unitOf = (config: Partial<TempsConfig>): Unit => (config.unit === "f" ? "f" : "c");

function TempsTile({ preview, size, config }: DockWidgetProps<TempsConfig>) {
  const { readings, loading } = useHeat(preview, false);
  const unit = unitOf(config);
  const top = hottest(readings);
  if (!top) {
    return (
      <TileBox className="pk-temps-hotspot-tile" tone="idle">
        <Ring value={0} size={size === "s" ? 3 : 2.9}>
          <Thermometer size="1.1em" className="pk-temps-hotspot-icon" />
        </Ring>
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-big">–</b>
            <span className="nova-w-small">{loading ? "Ich messe …" : "Keine Sensoren"}</span>
          </span>
        )}
      </TileBox>
    );
  }
  const color = heatColor(top.celsius);
  return (
    <TileBox className="pk-temps-hotspot-tile" style={{ "--pk-c": color } as CSSProperties}>
      <Ring value={scaleAt(top.celsius) / 100} color={color} size={size === "s" ? 3 : 2.9}>
        {size === "s" ? <b className="nova-w-num nova-w-num-small">{tag(top.celsius, unit)}</b> : <Thermometer size="1.1em" className="pk-temps-hotspot-icon" />}
      </Ring>
      {size === "m" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{degrees(top.celsius, unit)}</b>
          <span className="nova-w-small">{top.label}</span>
        </span>
      )}
      {size === "l" && (
        <span className="pk-temps-hotspot-rows">
          {readings.slice(0, 3).map((reading) => (
            <span key={reading.id} style={{ "--pk-c": heatColor(reading.celsius) } as CSSProperties}>
              <i />
              <em>{reading.kind === "cpu" ? "CPU" : reading.kind === "gpu" ? "GPU" : "SSD"}</em>
              <b>{tag(reading.celsius, unit)}</b>
            </span>
          ))}
        </span>
      )}
    </TileBox>
  );
}

function TempsCard({ preview, config, setConfig }: DockWidgetProps<TempsConfig>) {
  const { readings, loading, stamp } = useHeat(preview, true);
  const unit = unitOf(config);
  const top = hottest(readings);
  const live = useTrail(top?.celsius ?? null, stamp, !preview);
  const trail = preview ? SAMPLE_TRAIL : live;
  const color = top ? heatColor(top.celsius) : "var(--dock-accent)";
  return (
    <div className="nova-w-card pk-temps-hotspot-card">
      <CardHead icon={Thermometer} title="Temperaturen" />
      {top ? (
        <>
          <div className="pk-temps-hotspot-top" style={{ color }}>
            <b>{rounded(inUnit(top.celsius, unit))}</b>
            <span>{unit === "f" ? "°F" : "°C"}</span>
            <em>am wärmsten: {top.label}</em>
          </div>
          <Spark values={trail} max={100} color={color} height={40} />
          <ReadingList readings={readings} unit={unit} colorOf={heatColor} />
        </>
      ) : (
        <p className="nova-w-empty">{loading ? "Ich lese die Sensoren …" : NO_SENSORS}</p>
      )}
      <Chips label="Einheit" value={unit} options={UNIT_OPTIONS} onChange={(value) => setConfig({ unit: value })} />
      <p className="nova-w-foot">Live, alle paar Sekunden. Ab 70 °C wird es warm, ab 85 °C heiß.</p>
    </div>
  );
}

export const tempsWidget = defineWidget<TempsConfig>({
  kind: "temps",
  name: "Temperaturen",
  description: "Wie warm Prozessor, Grafikkarte und Laufwerke gerade sind – mit Verlauf und Lüfter.",
  category: "system",
  icon: Thermometer,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { unit: "c" },
  keywords: "temperatur temperaturen hitze warm heiß cpu gpu ssd laufwerk lüfter kühlung grad celsius fahrenheit sensor thermometer",
  cardWidth: 320,
  Tile: TempsTile,
  Card: TempsCard,
});

// ===========================================================================
// Hitze-Ampel
// ===========================================================================

type Level = "cool" | "warm" | "hot";

interface HotspotConfig {
  /** From here on the PC is warm (°C). */
  warm: number;
  /** From here on it is hot (°C). */
  hot: number;
}

const DEFAULT_LIMITS: HotspotConfig = { warm: 65, hot: 80 };

const LEVELS: Record<Level, { word: string; color: string; line: string }> = {
  cool: { word: "Kühl", color: "#4ade80", line: "Alles entspannt. Dein PC hat genug Luft." },
  warm: { word: "Warm", color: "#fbbf24", line: "Dein PC arbeitet spürbar. Lass die Lüftungsschlitze frei." },
  hot: { word: "Heiß", color: "#f87171", line: "Dein PC läuft heiß. Gönn ihm eine Pause und schau nach den Lüftern." },
};

function limitsOf(config: Partial<HotspotConfig>): HotspotConfig {
  const pick = (value: unknown, fallback: number) => (typeof value === "number" && Number.isFinite(value) ? Math.round(value) : fallback);
  const warm = Math.min(90, Math.max(40, pick(config.warm, DEFAULT_LIMITS.warm)));
  const hot = Math.min(100, Math.max(warm + 5, pick(config.hot, DEFAULT_LIMITS.hot)));
  return { warm, hot };
}

const levelOf = (celsius: number, limits: HotspotConfig): Level => (celsius >= limits.hot ? "hot" : celsius >= limits.warm ? "warm" : "cool");

/** The three lamps: red on top in the bar, cool to hot from the left in the card. */
function Lamps({ level, wide }: { level: Level | null; wide?: boolean }) {
  const order: readonly Level[] = wide ? ["cool", "warm", "hot"] : ["hot", "warm", "cool"];
  return (
    <span className="pk-temps-hotspot-lamps" data-wide={wide || undefined} aria-hidden>
      {order.map((lamp) => (
        <i key={lamp} data-lamp={lamp} data-on={level === lamp || undefined} />
      ))}
    </span>
  );
}

function HotspotTile({ preview, size, config }: DockWidgetProps<HotspotConfig>) {
  const { readings, loading } = useHeat(preview, false);
  const limits = limitsOf(config);
  const top = hottest(readings);
  const level = top ? levelOf(top.celsius, limits) : null;
  const info = level ? LEVELS[level] : null;
  return (
    <TileBox className="pk-temps-hotspot-tile" tone={level ? undefined : "idle"} style={info ? ({ "--pk-c": info.color } as CSSProperties) : undefined}>
      <Lamps level={level} />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big" style={info ? { color: info.color } : undefined}>
            {info ? info.word : "–"}
          </b>
          <span className="nova-w-small">{top ? `${top.label} ${tag(top.celsius, "c")}` : loading ? "Ich messe …" : "Keine Sensoren"}</span>
        </span>
      )}
      {size === "l" && top && (
        <span className="pk-temps-hotspot-scale" aria-hidden style={{ "--at": `${scaleAt(top.celsius)}%` } as CSSProperties}>
          <i />
        </span>
      )}
    </TileBox>
  );
}

function HotspotCard({ preview, config, setConfig }: DockWidgetProps<HotspotConfig>) {
  const { readings, loading } = useHeat(preview, true);
  const limits = limitsOf(config);
  const top = hottest(readings);
  const level = top ? levelOf(top.celsius, limits) : null;
  const info = level ? LEVELS[level] : null;
  const colorOf = (celsius: number) => LEVELS[levelOf(celsius, limits)].color;
  const changed = limits.warm !== DEFAULT_LIMITS.warm || limits.hot !== DEFAULT_LIMITS.hot;
  return (
    <div className="nova-w-card pk-temps-hotspot-card">
      <CardHead icon={Flame} title="Hitze-Ampel">
        {top && info && <span style={{ color: info.color }}>{degrees(top.celsius, "c")}</span>}
      </CardHead>
      <div className="pk-temps-hotspot-light">
        <Lamps level={level} wide />
        <span className="pk-temps-hotspot-verdict">
          <b style={info ? { color: info.color } : undefined}>{info ? info.word : "Unbekannt"}</b>
          <span>{info ? info.line : loading ? "Ich lese die Sensoren …" : NO_SENSORS}</span>
        </span>
      </div>
      {top && info && <ReadingList readings={readings} unit="c" colorOf={colorOf} />}
      <div className="pk-temps-hotspot-limits">
        <div className="pk-temps-hotspot-limits-head">
          <span>Wann springt die Ampel um?</span>
          {changed && (
            <Btn tone="ghost" label="Grenzen zurücksetzen" onClick={() => setConfig({ ...DEFAULT_LIMITS })}>
              Zurücksetzen
            </Btn>
          )}
        </div>
        <Stepper label="Warm ab" value={limits.warm} min={40} max={limits.hot - 5} step={5} format={(v) => `${v} °C`} onChange={(warm) => setConfig({ warm, hot: limits.hot })} />
        <Stepper label="Heiß ab" value={limits.hot} min={limits.warm + 5} max={100} step={5} format={(v) => `${v} °C`} onChange={(hot) => setConfig({ warm: limits.warm, hot })} />
      </div>
    </div>
  );
}

export const hotspotWidget = defineWidget<HotspotConfig>({
  kind: "hotspot",
  name: "Hitze-Ampel",
  description: "Eine Ampel für deinen PC: kühl, warm oder heiß – auf einen Blick, mit eigenen Grenzen.",
  category: "system",
  icon: Flame,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { ...DEFAULT_LIMITS },
  keywords: "hitze ampel temperatur warm heiß kühl überhitzung überhitzt cpu gpu lüfter kühlung warnung grenze",
  cardWidth: 320,
  Tile: HotspotTile,
  Card: HotspotCard,
});
