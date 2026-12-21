import { HardDrive, type LucideIcon, MemoryStick } from "lucide-react";
import { ChipIcon, SystemIcon } from "@/components/icons";
import { RingGauge } from "@/components/ui/Meter";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { type StorageVolume, useStorageVolumes, useSystemInfo, useSystemSnapshot } from "@/features/system/api";
import { useMetricHistory } from "@/features/system/history";
import { formatBytesDe, formatFrequencyDe, ratioPercent } from "@/lib/format";
import { useWidgetConfig } from "../config";
import { WidgetFrame } from "../WidgetFrame";

/** How many of the latest samples the little lines show. */
const LINE_SAMPLES = 40;

/** The drive Windows runs from (C: as a rule), else the first fixed one. */
export function windowsDrive(volumes: readonly StorageVolume[]): StorageVolume | null {
  const fixed = volumes.filter((volume) => !volume.removable);
  return fixed.find((volume) => /^c:/i.test(volume.mountPoint)) ?? fixed[0] ?? null;
}

/** How a value (0..100) went lately, as an SVG path inside width × height; null with fewer than two values. */
export function sparkPath(values: readonly number[], width: number, height: number): string | null {
  if (values.length < 2) return null;
  const step = width / (values.length - 1);
  return values
    .map((value, index) => {
      const y = height - (Math.min(100, Math.max(0, value)) / 100) * height;
      return `${index === 0 ? "M" : "L"}${(index * step).toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

/**
 * Systemübersicht: processor, memory and the Windows drive side by side, each as a thin ring
 * with what it means in words, and a little line of how it went lately where there is one.
 * The same data the single widgets show; three of them in one calm tile.
 */
export function SystemOverviewWidget() {
  const { showLines } = useWidgetConfig<{ showLines: boolean }>();
  const snapshot = useSystemSnapshot();
  const { data: info } = useSystemInfo();
  const { data: volumes } = useStorageVolumes();
  const samples = useMetricHistory((s) => s.samples);
  const recent = samples.slice(-LINE_SAMPLES);
  const drive = volumes ? windowsDrive(volumes) : null;

  return (
    <WidgetFrame title="Systemübersicht" icon={SystemIcon} live={snapshot.isSuccess}>
      {snapshot.error ? (
        <StatusMessage error={snapshot.error} subject="die Systemdaten" onRetry={() => void snapshot.refetch()} compact />
      ) : snapshot.isPending ? (
        <div className="grid h-full grid-cols-3 gap-6">
          {[0, 1, 2].map((index) => (
            <div key={index} className="flex items-center gap-3">
              <Skeleton className="size-16 rounded-full" />
              <div className="flex-1 space-y-2">
                <Skeleton className="h-3" />
                <Skeleton className="h-3 w-2/3" />
              </div>
            </div>
          ))}
        </div>
      ) : (
        <ul className="@container grid h-full grid-cols-3 divide-x divide-line" aria-label="Systemübersicht">
          <Gauge
            icon={ChipIcon}
            label="Prozessor"
            percent={snapshot.data.cpuUsage}
            detail={[info?.physicalCores ? `${info.physicalCores} Kerne` : null, snapshot.data.cpuFrequencyMhz ? formatFrequencyDe(snapshot.data.cpuFrequencyMhz) : null].filter(Boolean).join(" · ") || "Auslastung"}
            line={showLines ? recent.map((sample) => sample.cpu) : null}
          />
          <Gauge
            icon={MemoryStick}
            label="Arbeitsspeicher"
            percent={ratioPercent(snapshot.data.memoryUsed, snapshot.data.memoryTotal)}
            detail={`${formatBytesDe(snapshot.data.memoryUsed)} von ${formatBytesDe(snapshot.data.memoryTotal)}`}
            line={showLines ? recent.map((sample) => sample.memory) : null}
          />
          <Gauge
            icon={HardDrive}
            label="Windows-Laufwerk"
            percent={drive ? ratioPercent(drive.totalBytes - drive.availableBytes, drive.totalBytes) : 0}
            detail={drive ? `${formatBytesDe(drive.totalBytes - drive.availableBytes)} von ${formatBytesDe(drive.totalBytes)}` : "Wird gelesen …"}
            line={null}
          />
        </ul>
      )}
    </WidgetFrame>
  );
}

function Gauge({ icon: Icon, label, percent, detail, line }: { icon: LucideIcon; label: string; percent: number; detail: string; line: number[] | null }) {
  const path = line ? sparkPath(line, 100, 24) : null;
  return (
    // Narrow tiles put the words under the ring, so nothing has to be cut off.
    <li className="flex min-w-0 items-center gap-3 px-4 first:pl-0 last:pr-0 @max-[640px]:flex-col @max-[640px]:justify-center @max-[640px]:gap-2 @max-[640px]:text-center">
      <RingGauge percent={percent} label={`${label}: ${Math.round(percent)} Prozent`} size={64} thickness={5}>
        <span className="flex items-baseline text-fg tabular-nums">
          <span className="text-[19px] leading-none font-light tracking-tight">{Math.round(percent)}</span>
          <span className="ml-px text-[10px] text-fg-subtle">%</span>
        </span>
      </RingGauge>
      <div className="min-w-0 flex-1 @max-[640px]:w-full @max-[640px]:flex-none">
        <p className="flex items-center gap-1.5 truncate text-[12.5px] font-medium text-fg-muted @max-[640px]:justify-center">
          <Icon size={13} strokeWidth={1.8} aria-hidden className="shrink-0 text-fg-subtle" />
          {label}
        </p>
        <p className="mt-0.5 truncate text-[11.5px] text-fg-subtle tabular-nums" title={detail}>
          {detail}
        </p>
        {path && (
          <svg viewBox="0 0 100 24" preserveAspectRatio="none" aria-hidden className="mt-2 h-6 w-full overflow-visible @max-[640px]:hidden">
            <path d={path} fill="none" strokeWidth={1.5} vectorEffect="non-scaling-stroke" className="stroke-accent/70" strokeLinejoin="round" strokeLinecap="round" />
          </svg>
        )}
      </div>
    </li>
  );
}
