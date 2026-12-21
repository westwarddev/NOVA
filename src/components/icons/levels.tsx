import { type CSSProperties, useId } from "react";
import "./icons.css";

// Symbols that show a level: Wi-Fi, volume, battery. Drawn on their own small pixel grids
// (16 high), because at tray size every half pixel shows. Parts that aren't lit stay faintly
// there, so a symbol never changes its width while its level moves.

interface LevelProps {
  /** Height, in px or as a CSS length such as "1.4em"; the width follows. */
  size?: number | string;
  className?: string;
  style?: CSSProperties;
}

const AMBER = "#fbbf24";
const GREEN = "#4ade80";
const RED = "#ff6b6b";

/** Height and width for a drawing on a grid 16 high and `grid` wide. */
function dimensions(size: number | string, grid: number) {
  const [, value = "16", unit = ""] = /^([\d.]+)(.*)$/.exec(String(size)) ?? [];
  return { width: `${Number(((Number(value) * grid) / 16).toFixed(3))}${unit}`, height: size };
}

/** A part of a ring around (cx, cy), opening `half` degrees to both sides of `towards`. */
function arc(cx: number, cy: number, radius: number, half: number, towards: number): string {
  const at = (angle: number) => {
    const turn = (angle * Math.PI) / 180;
    return `${(cx + radius * Math.cos(turn)).toFixed(2)} ${(cy + radius * Math.sin(turn)).toFixed(2)}`;
  };
  return `M${at(towards - half)}A${radius} ${radius} 0 0 1 ${at(towards + half)}`;
}

const WIFI_ARCS = [4.5, 7.7, 10.9].map((radius) => arc(9, 13.4, radius, 43, -90));

/** How many of the three arcs are lit for a signal of 0–5 bars (unknown: all). */
export const wifiArcs = (bars: number | null) => (bars === null ? 3 : Math.min(3, Math.max(0, Math.ceil((bars * 3) / 5))));

/** The wireless network: `arcs` (0–3) lit, crossed out when `off`, an amber dot without the internet. */
export function WifiLevel({ arcs, off = false, internet = true, size = 16, className = "", style }: LevelProps & { arcs: number; off?: boolean; internet?: boolean }) {
  const mask = useId();
  const warn = !off && !internet;
  return (
    <svg {...dimensions(size, 18)} viewBox="0 0 18 16" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden data-icon="wifi" className={`nova-level ${className}`} style={style}>
      {(off || warn) && (
        <mask id={mask} maskUnits="userSpaceOnUse" x="0" y="0" width="18" height="16">
          <rect width="18" height="16" fill="#fff" stroke="none" />
          {off ? <path d="M2.6 1.2 15.6 14.2" stroke="#000" strokeWidth="4.2" /> : <circle cx="15" cy="12.6" r="3.6" fill="#000" stroke="none" />}
        </mask>
      )}
      <g mask={off || warn ? `url(#${mask})` : undefined}>
        <path d="M9 14.9 7.1 12.9a2.7 2.7 0 0 1 3.8 0z" fill="currentColor" stroke="none" data-lit={!off} />
        {WIFI_ARCS.map((d, index) => (
          <path key={d} d={d} data-lit={!off && arcs > index} />
        ))}
      </g>
      {off && <path d="M2.8 1.8 15 14" strokeWidth="1.6" strokeLinecap="round" />}
      {warn && <circle cx="15" cy="12.6" r="2.2" fill={AMBER} stroke="none" />}
    </svg>
  );
}

/** A wired network: the screen on its cable. */
export function WiredLevel({ internet = true, size = 16, className = "", style }: LevelProps & { internet?: boolean }) {
  const mask = useId();
  return (
    <svg {...dimensions(size, 18)} viewBox="0 0 18 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden data-icon="wired" className={`nova-level ${className}`} style={style}>
      {!internet && (
        <mask id={mask} maskUnits="userSpaceOnUse" x="0" y="0" width="18" height="16">
          <rect width="18" height="16" fill="#fff" stroke="none" />
          <circle cx="15" cy="12.6" r="3.6" fill="#000" stroke="none" />
        </mask>
      )}
      <g mask={internet ? undefined : `url(#${mask})`}>
        <rect x="2.75" y="1.75" width="12.5" height="8.5" rx="2.4" fill="currentColor" fillOpacity="0.18" />
        <path d="M9 10.4v3.8M4.5 14.25h9" />
        <circle cx="9" cy="14.25" r="1.5" fill="currentColor" stroke="none" />
      </g>
      {!internet && <circle cx="15" cy="12.6" r="2.2" fill={AMBER} stroke="none" />}
    </svg>
  );
}

const WAVES = [3.2, 6, 8.8].map((radius) => arc(8, 8, radius, 42, 0));

/** How many of the three waves are lit at a volume of 0–1. */
export const volumeWaves = (level: number) => (level <= 0.001 ? 0 : level < 0.34 ? 1 : level < 0.67 ? 2 : 3);

/** The volume: a speaker with as many waves as it is loud, a cross when muted or at zero. */
export function VolumeLevel({ level, muted = false, size = 16, className = "", style }: LevelProps & { level: number; muted?: boolean }) {
  const waves = muted ? 0 : volumeWaves(level);
  return (
    <svg {...dimensions(size, 19)} viewBox="0 0 19 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden data-icon="volume" className={`nova-level ${className}`} style={style}>
      <path d="M1.8 6.4c0-.5.4-.9.9-.9h1.7l3-2.5c.35-.3.9-.05.9.45v9.1c0 .5-.55.75-.9.45l-3-2.5H2.7a.9.9 0 0 1-.9-.9z" fill="currentColor" strokeWidth="1" />
      {waves === 0 ? <path d="m11.8 5.9 4.2 4.2M16 5.9l-4.2 4.2" strokeWidth="1.7" /> : WAVES.map((d, index) => <path key={d} d={d} data-lit={waves > index} />)}
    </svg>
  );
}

/** From here on (percent) the battery warns. */
const LOW = 15;

/** The battery, filled as far as it is charged: green with a bolt on the charger, red when nearly empty. */
export function BatteryLevel({ percent, charging = false, size = 16, className = "", style }: LevelProps & { percent: number; charging?: boolean }) {
  const mask = useId();
  const full = Math.min(100, Math.max(0, Number.isFinite(percent) ? percent : 0));
  // A little always shows, or an empty battery looks like a broken symbol.
  const width = Math.max(3, (full / 100) * 16);
  const bolt = "M12.1 2.2 7.3 8.7h3.1l-1 5.1 4.9-6.6h-3.2z";
  return (
    <svg {...dimensions(size, 24)} viewBox="0 0 24 16" fill="none" aria-hidden data-icon="battery" className={`nova-level ${className}`} style={style}>
      {charging && (
        <mask id={mask} maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="16">
          <rect width="24" height="16" fill="#fff" />
          <path d={bolt} fill="#000" stroke="#000" strokeWidth="2.4" strokeLinejoin="round" />
        </mask>
      )}
      <g mask={charging ? `url(#${mask})` : undefined}>
        <rect x="0.5" y="2.5" width="20" height="11" rx="3.6" stroke="currentColor" strokeOpacity="0.55" />
        <path d="M22 6.2v3.6c.85-.3 1.4-1 1.4-1.8s-.55-1.5-1.4-1.8z" fill="currentColor" fillOpacity="0.6" />
        <rect data-fill x="2.5" y="4.5" width={width.toFixed(2)} height="7" rx={Math.min(1.9, width / 2)} fill={charging ? GREEN : full <= LOW ? RED : "currentColor"} />
      </g>
      {charging && <path d={bolt} fill="currentColor" stroke="currentColor" strokeWidth="0.5" strokeLinejoin="round" />}
    </svg>
  );
}
