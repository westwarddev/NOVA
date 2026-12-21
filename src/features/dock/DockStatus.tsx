import { type CSSProperties, type WheelEvent, useEffect, useRef, useState } from "react";
import { BatteryLevel, VolumeLevel, wifiArcs, WifiLevel, WiredLevel } from "@/components/icons";
import { DockTray, type TrayButton, type TrayItem } from "./DockTray";
import { keepInside } from "./keepInside";
import type { DockSystem } from "./types";

/** Which of Windows' pages a part of the corner opens. */
export type DockSystemPart = "network" | "sound" | "battery";

interface DockStatusProps {
  system: DockSystem;
  /** A picture (Design Studio): spans, no popover. */
  preview?: boolean;
  onVolume?: (change: { level?: number; muted?: boolean }) => void;
  onOpen?: (part: DockSystemPart) => void;
  /** The volume popover is open (the dock window must keep the pointer for it). */
  onBusy?: (busy: boolean) => void;
  /** Grows each time the pointer has left the dock: the popover closes. */
  pointerGone?: number;
  /** The notification area's icons (the real dock, when it stands in for the taskbar). */
  tray?: readonly TrayItem[];
  onTrayClick?: (id: string, button: TrayButton) => void;
  vertical?: boolean;
}

/** One step of the mouse wheel over the volume (0–1). */
const WHEEL_STEP = 0.04;

const percentOf = (level: number) => Math.round(Math.min(1, Math.max(0, level)) * 100);

/** The network: Wi-Fi arcs lit by the signal (0–5 bars), a screen on its cable, crossed out without any. */
function NetworkIcon({ network }: { network: DockSystem["network"] }) {
  if (network.kind === "wired") return <WiredLevel internet={network.internet} />;
  return <WifiLevel arcs={wifiArcs(network.bars)} off={network.kind === "none"} internet={network.internet} />;
}

function networkLabel(network: DockSystem["network"]): string {
  if (network.kind === "none") return "Nicht verbunden";
  const name = network.name ?? (network.kind === "wifi" ? "WLAN" : "Kabel");
  return network.internet ? `${name}, verbunden` : `${name}, kein Internet`;
}

/**
 * The dock's corner for what the taskbar showed at the bottom right: the network (opens
 * Windows' network list), the volume (a slider right here; the wheel turns it) and the
 * battery where there is one.
 */
/** The volume popover stays inside the window (it opens beside the corner, near the window's end). */
const keepPopInside = (popup: HTMLDivElement | null) => {
  if (popup) keepInside(popup);
};

export function DockStatus({ system, preview = false, onVolume, onOpen, onBusy, pointerGone = 0, tray, onTrayClick, vertical = false }: DockStatusProps) {
  const [trayBusy, setTrayBusy] = useState(false);
  const Press = preview ? "span" : "button";
  const press = preview ? {} : { type: "button" as const };
  const [open, setOpen] = useState(false);
  const [tip, setTip] = useState<string | null>(null);
  // While the slider moves, its own value counts (the system's comes every two seconds).
  const [level, setLevel] = useState<number | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const volume = system.volume ? { ...system.volume, level: level ?? system.volume.level } : null;

  useEffect(() => {
    setOpen(false);
    setTip(null);
  }, [pointerGone]);
  // Without a sound device there is no popover to keep open.
  const shownOpen = open && Boolean(system.volume) && !preview;
  useEffect(() => {
    onBusy?.(shownOpen || trayBusy);
  }, [shownOpen, trayBusy, onBusy]);
  // Gone while the popover was open (the corner switched off): the dock is no longer busy with it.
  useEffect(() => () => onBusy?.(false), [onBusy]);
  useEffect(() => {
    if (!open) return;
    const close = (event: Event) => {
      if (event instanceof KeyboardEvent ? event.key === "Escape" : !box.current?.contains(event.target as Node)) setOpen(false);
    };
    window.addEventListener("keydown", close);
    window.addEventListener("pointerdown", close, true);
    return () => {
      window.removeEventListener("keydown", close);
      window.removeEventListener("pointerdown", close, true);
    };
  }, [open]);

  // While the slider or the wheel moves, its own value counts; a moment after the last move the
  // system's again (whatever happened to the calls on the way).
  const settle = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => clearTimeout(settle.current ?? undefined), []);
  const setVolume = (next: number) => {
    const clamped = Math.min(1, Math.max(0, next));
    setLevel(clamped);
    clearTimeout(settle.current ?? undefined);
    settle.current = setTimeout(() => setLevel(null), 900);
    onVolume?.({ level: clamped, ...(volume?.muted && clamped > 0 ? { muted: false } : {}) });
  };
  const onWheel = (event: WheelEvent) => {
    if (!volume || preview) return;
    setVolume(volume.level + (event.deltaY < 0 ? WHEEL_STEP : -WHEEL_STEP));
  };

  const hover = (text: string) => ({ onPointerEnter: () => setTip(text), onPointerLeave: () => setTip(null) });

  return (
    <div ref={box} className="nova-dock-status" role="group" aria-label="Netzwerk, Lautstärke und Akku">
      {(preview || (tray && tray.length > 0)) && <DockTray items={tray ?? []} onClick={onTrayClick} vertical={vertical} preview={preview} onBusy={setTrayBusy} pointerGone={pointerGone} />}
      <Press {...press} className="nova-dock-sys" aria-label={`Netzwerk: ${networkLabel(system.network)}`} onClick={() => onOpen?.("network")} {...hover(networkLabel(system.network))}>
        <NetworkIcon network={system.network} />
      </Press>
      {volume && (
        <Press
          {...press}
          className="nova-dock-sys"
          data-open={shownOpen || undefined}
          aria-label={`Lautstärke ${volume.muted ? "stumm" : `${percentOf(volume.level)} %`}`}
          aria-expanded={preview ? undefined : shownOpen}
          onClick={() => {
            setTip(null);
            setOpen((now) => !now);
          }}
          onWheel={onWheel}
          {...hover(volume.muted ? "Stumm" : `Lautstärke ${percentOf(volume.level)} %`)}
        >
          <VolumeLevel level={volume.level} muted={volume.muted} />
        </Press>
      )}
      {system.battery && (
        <Press {...press} className="nova-dock-sys nova-dock-battery" aria-label={`Akku ${system.battery.percent} %${system.battery.charging ? ", lädt" : ""}`} onClick={() => onOpen?.("battery")} {...hover(`Akku ${system.battery.percent} %${system.battery.charging ? " · lädt" : ""}`)}>
          <BatteryLevel percent={system.battery.percent} charging={system.battery.charging} />
          <span>{system.battery.percent}</span>
        </Press>
      )}
      {tip && !shownOpen && (
        <span className="nova-dock-tip nova-dock-status-tip" role="tooltip">
          {tip}
        </span>
      )}
      {shownOpen && volume && (
        <div ref={keepPopInside} className="nova-dock-pop" role="dialog" aria-label="Lautstärke" onWheel={onWheel}>
          <button type="button" className="nova-dock-sys" aria-label={volume.muted ? "Ton an" : "Stumm schalten"} aria-pressed={volume.muted} onClick={() => onVolume?.({ muted: !volume.muted })}>
            <VolumeLevel level={volume.level} muted={volume.muted} />
          </button>
          <input
            type="range"
            min={0}
            max={100}
            step={1}
            value={percentOf(volume.muted ? 0 : volume.level)}
            aria-label="Lautstärke"
            style={{ "--fill": `${percentOf(volume.muted ? 0 : volume.level)}%` } as CSSProperties}
            onChange={(event) => setVolume(Number(event.currentTarget.value) / 100)}
          />
          <output>{volume.muted ? "Stumm" : percentOf(volume.level)}</output>
          <button type="button" className="nova-dock-sys" aria-label="Sound-Einstellungen von Windows" title="Sound-Einstellungen" onClick={() => onOpen?.("sound")}>
            <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" aria-hidden>
              <path d="M3 4.5h10M3 8h10M3 11.5h10" />
              <circle cx="6" cy="4.5" r="1.4" fill="#111" />
              <circle cx="10.5" cy="8" r="1.4" fill="#111" />
              <circle cx="5" cy="11.5" r="1.4" fill="#111" />
            </svg>
          </button>
        </div>
      )}
    </div>
  );
}
