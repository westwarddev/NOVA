import { useQuery } from "@tanstack/react-query";
import { CircleCheck, HardDrive, TriangleAlert, Usb } from "lucide-react";
import type { CSSProperties } from "react";
import { type StorageVolume, systemKeys } from "@/features/system/api";
import { formatBytesDe, ratioPercent } from "@/lib/format";
import { callNative, isDesktop } from "@/lib/native";
import { CardHead, Chips, loadColor, Ring, Stepper, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./diskrings-diskwarn.css";

// Two widgets on the drives (storage_volumes): every drive as a ring, and a warning when one is
// nearly full. A picture (`preview`) shows sample drives and calls nothing.

const GB = 1024 ** 3;

const SAMPLE_VOLUMES: readonly StorageVolume[] = [
  { name: "System", mountPoint: "C:\\", fileSystem: "NTFS", totalBytes: 953 * GB, availableBytes: 118 * GB, kind: "ssd", removable: false },
  { name: "Spiele", mountPoint: "D:\\", fileSystem: "NTFS", totalBytes: 1862 * GB, availableBytes: 1190 * GB, kind: "ssd", removable: false },
  { name: "Archiv", mountPoint: "E:\\", fileSystem: "NTFS", totalBytes: 3726 * GB, availableBytes: 2310 * GB, kind: "hdd", removable: false },
  { name: "Stick", mountPoint: "F:\\", fileSystem: "exFAT", totalBytes: 58 * GB, availableBytes: 14 * GB, kind: "unknown", removable: true },
];

interface DriveEntry {
  volume: StorageVolume;
  key: string;
  /** "C:" */
  letter: string;
  used: number;
  free: number;
  title: string;
}

function letterOf(mountPoint: string): string {
  const drive = /^([a-z]):/i.exec(mountPoint);
  return drive?.[1] ? `${drive[1].toUpperCase()}:` : mountPoint.replace(/[\\/]+$/, "") || "/";
}

function toEntries(volumes: readonly StorageVolume[] | undefined, removable: boolean): DriveEntry[] {
  return (volumes ?? [])
    .filter((v) => v.totalBytes > 0 && (removable || !v.removable))
    .map((volume) => {
      const letter = letterOf(volume.mountPoint);
      const used = ratioPercent(volume.totalBytes - volume.availableBytes, volume.totalBytes);
      return { volume, key: volume.mountPoint, letter, used, free: 100 - used, title: volume.name ? `${volume.name} (${letter})` : `Laufwerk ${letter}` };
    })
    .sort((a, b) => a.letter.localeCompare(b.letter));
}

/** The drives, asked every minute (the same list the Laufwerke widget reads). */
function useDrives(preview: boolean, removable: boolean): { entries: DriveEntry[]; ready: boolean } {
  const query = useQuery({
    queryKey: systemKeys.storage,
    queryFn: () => callNative<StorageVolume[]>("storage_volumes"),
    enabled: !preview && isDesktop(),
    refetchInterval: 60_000,
    refetchIntervalInBackground: false,
    retry: false,
  });
  const volumes = preview ? SAMPLE_VOLUMES : query.data;
  return { entries: toEntries(volumes, removable), ready: volumes !== undefined };
}

const pct = (value: number) => Math.round(value);

// ---------------------------------------------------------------------------
// Speicherplatz-Ringe
// ---------------------------------------------------------------------------

interface RingsConfig {
  show: "used" | "free";
  removable: boolean;
}

function ringValue(entry: DriveEntry, show: RingsConfig["show"]): number {
  return show === "free" ? entry.free : entry.used;
}

function RingsTile({ config, size, preview }: DockWidgetProps<RingsConfig>) {
  const { entries } = useDrives(preview, config.removable);
  if (entries.length === 0) {
    return (
      <TileBox tone="idle">
        <HardDrive size="1.5em" aria-hidden />
      </TileBox>
    );
  }
  if (size === "s") {
    const fullest = entries.reduce((a, b) => (b.used > a.used ? b : a));
    return (
      <TileBox>
        <Ring value={ringValue(fullest, config.show) / 100} color={loadColor(fullest.used)} size={3}>
          <b className="pk-diskrings-diskwarn-ringnum">{pct(ringValue(fullest, config.show))}</b>
        </Ring>
      </TileBox>
    );
  }
  const shown = entries.slice(0, size === "m" ? 2 : 4);
  const diameter = size === "m" ? 2.7 : 2.5;
  return (
    <TileBox className="pk-diskrings-diskwarn-tile">
      {shown.map((entry) => (
        <span key={entry.key} className="pk-diskrings-diskwarn-cell" title={`${entry.title}: ${pct(entry.used)} % belegt`}>
          <Ring value={ringValue(entry, config.show) / 100} color={loadColor(entry.used)} size={diameter}>
            <b className="pk-diskrings-diskwarn-ringnum">{entry.letter.slice(0, 2)}</b>
          </Ring>
        </span>
      ))}
    </TileBox>
  );
}

function RingsCard({ config, setConfig, preview }: DockWidgetProps<RingsConfig>) {
  const { entries, ready } = useDrives(preview, config.removable);
  return (
    <div className="nova-w-card">
      <CardHead icon={HardDrive} title="Speicherplatz" />
      {entries.length > 0 ? (
        <ul className="pk-diskrings-diskwarn-grid">
          {entries.map((entry) => (
            <li key={entry.key}>
              <Ring value={ringValue(entry, config.show) / 100} color={loadColor(entry.used)} size={5.2} width={3.2}>
                <span className="pk-diskrings-diskwarn-big">
                  {pct(ringValue(entry, config.show))}
                  <small> %</small>
                </span>
              </Ring>
              <span className="pk-diskrings-diskwarn-name">
                <b>{entry.title}</b>
                <span>
                  {formatBytesDe(entry.volume.availableBytes)} frei von {formatBytesDe(entry.volume.totalBytes, 0)}
                </span>
              </span>
            </li>
          ))}
        </ul>
      ) : (
        <span className="nova-w-small">{ready ? "Keine Laufwerke gefunden." : "Laufwerke werden gelesen …"}</span>
      )}
      <div className="pk-diskrings-diskwarn-options">
        <Chips<RingsConfig["show"]>
          label="Ring zeigt"
          value={config.show}
          options={[
            { value: "used", label: "Belegt" },
            { value: "free", label: "Frei" },
          ]}
          onChange={(show) => setConfig({ show })}
        />
        <Chips
          label="Wechseldatenträger"
          value={config.removable ? "yes" : "no"}
          options={[
            { value: "no", label: "Nur feste Laufwerke" },
            { value: "yes", label: "Mit USB-Sticks" },
          ]}
          onChange={(value) => setConfig({ removable: value === "yes" })}
        />
      </div>
    </div>
  );
}

export const diskRingsWidget = defineWidget<RingsConfig>({
  kind: "diskrings",
  name: "Speicherplatz-Ringe",
  description: "Jedes Laufwerk als Ring: sofort sehen, wo es eng wird.",
  category: "system",
  icon: HardDrive,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { show: "used", removable: false },
  keywords: "laufwerk festplatte ssd hdd speicher platz voll frei belegt ring usb datenträger",
  cardWidth: 372,
  Tile: RingsTile,
  Card: RingsCard,
});

// ---------------------------------------------------------------------------
// Laufwerks-Warner
// ---------------------------------------------------------------------------

interface WarnConfig {
  /** Warns from this share used (%). */
  threshold: number;
  /** Warns when less than this is free (GB); 0 = off. */
  minFreeGb: number;
  removable: boolean;
}

const WARN_COLOR = "#f87171";

function isFull(entry: DriveEntry, config: WarnConfig): boolean {
  return entry.used >= config.threshold || (config.minFreeGb > 0 && entry.volume.availableBytes < config.minFreeGb * GB);
}

function useWarn(preview: boolean, config: WarnConfig) {
  const { entries, ready } = useDrives(preview, config.removable);
  const full = entries.filter((e) => isFull(e, config)).sort((a, b) => b.used - a.used);
  const fullest = entries.reduce<DriveEntry | null>((a, b) => (a === null || b.used > a.used ? b : a), null);
  return { entries, ready, full, fullest };
}

function WarnTile({ config, size, preview }: DockWidgetProps<WarnConfig>) {
  const { entries, full, fullest } = useWarn(preview, config);
  const alert = full[0] ?? null;
  const lead = alert ?? fullest;
  const color = alert ? WARN_COLOR : "var(--dock-accent)";
  const Icon = alert ? TriangleAlert : entries.length ? CircleCheck : HardDrive;
  const title = alert ? (full.length > 1 ? `${full.length} Laufwerke voll` : `${alert.letter} fast voll`) : entries.length ? "Platz genug" : "Keine Laufwerke";
  const line = alert ? `nur noch ${formatBytesDe(alert.volume.availableBytes)} frei` : lead ? `${lead.letter} ${pct(lead.used)} % belegt` : "";
  return (
    <TileBox className="pk-diskrings-diskwarn-tile" tone={alert || !entries.length ? undefined : "idle"} {...(alert ? { style: { "--tile-bg": "linear-gradient(180deg, rgb(248 113 113 / 0.28), rgb(248 113 113 / 0.1))" } as CSSProperties } : {})}>
      <span className="pk-diskrings-diskwarn-glyph" style={{ "--c": color } as CSSProperties}>
        <Icon size="1.3em" strokeWidth={2.2} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{title}</b>
          <span className="nova-w-small">{line}</span>
        </span>
      )}
    </TileBox>
  );
}

function WarnCard({ config, setConfig, preview }: DockWidgetProps<WarnConfig>) {
  const { entries, ready, full } = useWarn(preview, config);
  const alert = full.length > 0;
  const color = alert ? WARN_COLOR : "var(--dock-accent)";
  const Icon = alert ? TriangleAlert : CircleCheck;
  return (
    <div className="nova-w-card">
      <CardHead icon={HardDrive} title="Laufwerks-Warner" />
      <div className="pk-diskrings-diskwarn-state" style={{ "--c": color } as CSSProperties}>
        <Icon size={22} strokeWidth={2.1} aria-hidden />
        <span>
          <b>{alert ? (full.length > 1 ? `${full.length} Laufwerke fast voll` : `${full[0]?.title ?? "Laufwerk"} ist fast voll`) : ready ? "Alles im grünen Bereich" : "Laufwerke werden gelesen …"}</b>
          <span>{alert ? "Zeit zum Aufräumen." : `Warnung ab ${config.threshold} % belegt${config.minFreeGb > 0 ? ` oder unter ${config.minFreeGb} GB frei` : ""}.`}</span>
        </span>
      </div>
      {entries.length > 0 && (
        <ul className="pk-diskrings-diskwarn-rows">
          {entries.map((entry) => {
            const Glyph = entry.volume.removable ? Usb : HardDrive;
            const isAlert = isFull(entry, config);
            return (
              <li key={entry.key} data-full={isAlert || undefined}>
                <span className="pk-diskrings-diskwarn-rowhead">
                  <b>
                    <Glyph size={12} style={{ marginRight: 5, verticalAlign: "-1px" }} aria-hidden />
                    {entry.title}
                  </b>
                  <span>
                    {formatBytesDe(entry.volume.availableBytes)} frei · {pct(entry.used)} %
                  </span>
                </span>
                <span className="nova-w-bar pk-diskrings-diskwarn-meter" aria-hidden style={{ overflow: "visible" }}>
                  <i style={{ width: `${entry.used}%`, background: isAlert ? WARN_COLOR : loadColor(entry.used) }} />
                  <em className="pk-diskrings-diskwarn-mark" style={{ left: `${config.threshold}%` }} />
                </span>
              </li>
            );
          })}
        </ul>
      )}
      <div className="pk-diskrings-diskwarn-options">
        <Stepper label="Warnen ab" value={config.threshold} min={50} max={99} step={1} format={(v) => `${v} %`} onChange={(threshold) => setConfig({ threshold })} />
        <Stepper label="Oder unter" value={config.minFreeGb} min={0} max={500} step={10} format={(v) => (v === 0 ? "aus" : `${v} GB`)} onChange={(minFreeGb) => setConfig({ minFreeGb })} />
        <Chips
          label="Wechseldatenträger"
          value={config.removable ? "yes" : "no"}
          options={[
            { value: "no", label: "Nur feste Laufwerke" },
            { value: "yes", label: "Mit USB-Sticks" },
          ]}
          onChange={(value) => setConfig({ removable: value === "yes" })}
        />
      </div>
    </div>
  );
}

export const diskWarnWidget = defineWidget<WarnConfig>({
  kind: "diskwarn",
  name: "Laufwerks-Warner",
  description: "Warnt dich, wenn ein Laufwerk fast voll ist. Die Schwelle stellst du selbst ein.",
  category: "system",
  icon: TriangleAlert,
  sizes: ["s", "m"],
  defaultSize: "m",
  defaults: { threshold: 90, minFreeGb: 0, removable: false },
  keywords: "laufwerk festplatte speicher platz voll warnung warnen schwelle alarm ssd aufräumen",
  cardWidth: 320,
  Tile: WarnTile,
  Card: WarnCard,
});
