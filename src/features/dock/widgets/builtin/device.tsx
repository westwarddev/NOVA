import { BatteryMedium, Laptop, Power, Settings2, Wifi } from "lucide-react";
import { BatteryLevel, PlugIcon, wifiArcs, WifiLevel, WiredLevel } from "@/components/icons";
import { useSystemInfo, useSystemSnapshot } from "@/features/system/api";
import { callNative } from "@/lib/native";
import { formatBytesDe, prettifyCpuBrand } from "@/lib/format";
import type { DockSystem } from "../../types";
import { useDockSystem } from "../context";
import { Btn, CardHead, TileBox } from "../kit";
import { defineWidget, type DockWidgetProps } from "../types";
import { formatRate } from "./system";

const openSystem = (part: "network" | "battery" | "sound", preview: boolean) => {
  if (!preview) void callNative("dock_system_open", { part }).catch(() => {});
};

/** "3 T. 4 Std.", "5 Std. 12 Min.", "8 Min." */
export function uptimeText(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds)) return "–";
  const days = Math.floor(seconds / 86_400);
  const hours = Math.floor((seconds % 86_400) / 3_600);
  const minutes = Math.floor((seconds % 3_600) / 60);
  if (days > 0) return `${days} T. ${hours} Std.`;
  if (hours > 0) return `${hours} Std. ${minutes} Min.`;
  return `${minutes} Min.`;
}

// ---------------------------------------------------------------------------
// PC-Info
// ---------------------------------------------------------------------------

function PcTile({ size }: DockWidgetProps) {
  const snapshot = useSystemSnapshot();
  const uptime = snapshot.data?.uptimeSeconds ?? null;
  const short = uptime === null ? "–" : uptime >= 86_400 ? `${Math.floor(uptime / 86_400)}T` : `${Math.floor(uptime / 3_600)}h`;
  return (
    <TileBox className="nova-w-pc">
      <span className="nova-w-stack nova-w-pc-s">
        <Power size="1.05em" />
        <b>{short}</b>
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{uptimeText(uptime)}</b>
          <span className="nova-w-small">läuft seit</span>
        </span>
      )}
    </TileBox>
  );
}

function PcCard(_: DockWidgetProps) {
  const info = useSystemInfo();
  const snapshot = useSystemSnapshot();
  const rows: [string, string][] = [
    ["Läuft seit", uptimeText(snapshot.data?.uptimeSeconds)],
    ["Name", info.data?.hostName ?? "–"],
    ["System", info.data ? [info.data.osName, info.data.osVersion].filter(Boolean).join(" ") || "Windows" : "–"],
    ["Prozessor", info.data?.cpuBrand ? prettifyCpuBrand(info.data.cpuBrand) : "–"],
    ["Kerne", info.data ? `${info.data.physicalCores ?? info.data.logicalCores} Kerne, ${info.data.logicalCores} Threads` : "–"],
    ["Arbeitsspeicher", info.data ? formatBytesDe(info.data.totalMemory, 0) : "–"],
  ];
  return (
    <div className="nova-w-card">
      <CardHead icon={Laptop} title="Dieser PC" />
      <dl className="nova-w-facts">
        {rows.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

export const pcWidget = defineWidget<Record<string, unknown>>({
  kind: "pc",
  name: "Dieser PC",
  description: "Wie lange der PC schon läuft, dazu Name, System, Prozessor und Speicher.",
  category: "system",
  icon: Laptop,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "uptime laufzeit system info computer",
  cardWidth: 300,
  Tile: PcTile,
  Card: PcCard,
});

// ---------------------------------------------------------------------------
// Verbindung
// ---------------------------------------------------------------------------

function NetworkSymbol({ net, size }: { net: DockSystem["network"] | undefined; size: number | string }) {
  if (net?.kind === "wired") return <WiredLevel internet={net.internet} size={size} />;
  return <WifiLevel arcs={wifiArcs(net ? net.bars : 0)} off={!net || net.kind === "none"} internet={net?.internet} size={size} />;
}

function ConnectionTile({ size }: DockWidgetProps) {
  const system = useDockSystem();
  const net = system?.network;
  const online = Boolean(net && net.kind !== "none" && net.internet);
  return (
    <TileBox className="nova-w-conn" tone={online ? undefined : "off"}>
      <NetworkSymbol net={net} size="1.55em" />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{net?.kind === "none" || !net ? "Offline" : (net.name ?? (net.kind === "wired" ? "Kabel" : "WLAN"))}</b>
          <span className="nova-w-small">{online ? "mit dem Internet" : net && net.kind !== "none" ? "ohne Internet" : "keine Verbindung"}</span>
        </span>
      )}
    </TileBox>
  );
}

function ConnectionCard({ preview }: DockWidgetProps) {
  const system = useDockSystem();
  const snapshot = useSystemSnapshot();
  const net = system?.network;
  const rates = snapshot.data?.network ?? null;
  return (
    <div className="nova-w-card">
      <CardHead icon={Wifi} title="Verbindung" />
      <div className="nova-w-conn-hero">
        <NetworkSymbol net={net} size={34} />
        <span className="nova-w-stack">
          <b>{net?.kind === "none" || !net ? "Keine Verbindung" : (net.name ?? (net.kind === "wired" ? "Kabelverbindung" : "WLAN"))}</b>
          <span className="nova-w-small">{net && net.kind !== "none" ? (net.internet ? "Verbunden mit dem Internet" : "Verbunden, aber ohne Internet") : "Weder WLAN noch Kabel"}</span>
        </span>
      </div>
      <dl className="nova-w-facts">
        <div>
          <dt>Art</dt>
          <dd>{net?.kind === "wired" ? "Kabel (Ethernet)" : net?.kind === "wifi" ? `WLAN${net.bars !== null ? `, ${net.bars} von 4 Balken` : ""}` : "–"}</dd>
        </div>
        <div>
          <dt>Gerade</dt>
          <dd>{rates ? `↓ ${formatRate(rates.rxPerSec)}  ↑ ${formatRate(rates.txPerSec)}` : "–"}</dd>
        </div>
      </dl>
      <Btn onClick={() => openSystem("network", preview)}>
        <Settings2 size={14} /> Netzwerkeinstellungen
      </Btn>
    </div>
  );
}

export const connectionWidget = defineWidget<Record<string, unknown>>({
  kind: "connection",
  name: "Verbindung",
  description: "WLAN oder Kabel, wie stark, und ob das Internet wirklich da ist.",
  category: "system",
  icon: Wifi,
  sizes: ["s", "m"],
  defaultSize: "m",
  defaults: {},
  keywords: "wlan wifi internet netzwerk signal online",
  cardWidth: 290,
  Tile: ConnectionTile,
  Card: ConnectionCard,
});

// ---------------------------------------------------------------------------
// Akku
// ---------------------------------------------------------------------------

function BatteryTile({ size }: DockWidgetProps) {
  const battery = useDockSystem()?.battery ?? null;
  return (
    <TileBox className="nova-w-battery" tone={battery ? undefined : "off"}>
      {battery ? <BatteryLevel percent={battery.percent} charging={battery.charging} size="1.65em" /> : <PlugIcon size="1.4em" />}
      {size === "s" ? (
        battery && <b className="nova-w-battery-s">{battery.percent}</b>
      ) : (
        <span className="nova-w-stack">
          <b className="nova-w-big">{battery ? `${battery.percent} %` : "–"}</b>
          <span className="nova-w-small">{battery ? (battery.charging ? "lädt" : "Akku") : "kein Akku"}</span>
        </span>
      )}
    </TileBox>
  );
}

function BatteryCard({ preview }: DockWidgetProps) {
  const battery = useDockSystem()?.battery ?? null;
  return (
    <div className="nova-w-card">
      <CardHead icon={BatteryMedium} title="Akku" />
      {battery ? (
        <>
          <div className="nova-w-battery-hero">
            <BatteryLevel percent={battery.percent} charging={battery.charging} size={58} />
            <b className="nova-w-huge">{battery.percent} %</b>
          </div>
          <p className="nova-w-foot">{battery.charging ? "Am Strom, er lädt." : battery.percent <= 15 ? "Fast leer – Zeit fürs Ladekabel." : "Läuft mit Akku."}</p>
        </>
      ) : (
        <p className="nova-w-empty">Dieser PC hat keinen Akku – er hängt immer am Strom.</p>
      )}
      <Btn onClick={() => openSystem("battery", preview)}>
        <Settings2 size={14} /> Energieeinstellungen
      </Btn>
    </div>
  );
}

export const batteryWidget = defineWidget<Record<string, unknown>>({
  kind: "battery",
  name: "Akku",
  description: "Wie voll der Akku ist und ob er lädt – für Laptops.",
  category: "system",
  icon: BatteryMedium,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "batterie laden laptop strom energie",
  cardWidth: 260,
  Tile: BatteryTile,
  Card: BatteryCard,
});
