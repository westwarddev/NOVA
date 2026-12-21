import { type ReactNode, useId } from "react";
import { cn } from "@/lib/cn";
import type { StartDesignId } from "./model";

/** Colors of the small covers: a shelf as it might look. */
const COVERS = ["#e0704a", "#4f9d86", "#d9a441", "#5a7bd8", "#b5577f", "#6aa7c9", "#8a6fd0"] as const;
const FONT = "Inter Variable, Inter, Segoe UI, sans-serif";

function Covers({ x, y, width, height, gap, count, gray = false }: { x: number; y: number; width: number; height: number; gap: number; count: number; gray?: boolean }) {
  return (
    <g opacity={gray ? 0.8 : 1}>
      {Array.from({ length: count }, (_, i) => (
        <rect key={i} x={x + i * (width + gap)} y={y} width={width} height={height} rx={gray ? 0.8 : 1.8} fill={gray ? `hsl(0 0% ${26 + ((i * 7) % 20)}%)` : COVERS[i % COVERS.length]} />
      ))}
    </g>
  );
}

const SCENES: Record<StartDesignId, (ids: { a: string; b: string }) => ReactNode> = {
  // The last game's picture as the room, the time large in the middle, covers at the foot.
  lounge: ({ a, b }) => (
    <>
      <defs>
        <linearGradient id={a} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#25355f" />
          <stop offset="0.55" stopColor="#80507a" />
          <stop offset="1" stopColor="#d98a5f" />
        </linearGradient>
        <linearGradient id={b} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0.35" stopColor="#05070b" stopOpacity="0.12" />
          <stop offset="1" stopColor="#05070b" stopOpacity="0.92" />
        </linearGradient>
      </defs>
      <rect width="160" height="100" fill={`url(#${a})`} />
      <circle cx="112" cy="40" r="9" fill="#ffd9a8" opacity="0.75" />
      <path d="M0 62 L26 44 L48 58 L80 36 L112 60 L134 48 L160 62 V100 H0 Z" fill="#33244a" opacity="0.85" />
      <rect width="160" height="100" fill={`url(#${b})`} />
      <text x="80" y="46" textAnchor="middle" fontFamily={FONT} fontSize="33" fontWeight="200" letterSpacing="-1.4" fill="#fff">
        19:42
      </text>
      <rect x="66" y="13" width="28" height="2.4" rx="1.2" fill="#fff" opacity="0.6" />
      <Covers x={10} y={67} width={17} height={25} gap={3.7} count={7} />
    </>
  ),
  // One game in focus: its picture at the right, the row above, the white button below.
  konsole: ({ a, b }) => (
    <>
      <defs>
        <radialGradient id={a} cx="0.78" cy="0.4" r="0.75">
          <stop offset="0" stopColor="#3fb8c4" />
          <stop offset="0.45" stopColor="#1f5f86" />
          <stop offset="1" stopColor="#060a12" />
        </radialGradient>
        <linearGradient id={b} x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" stopColor="#04060a" stopOpacity="0.9" />
          <stop offset="0.75" stopColor="#04060a" stopOpacity="0" />
        </linearGradient>
      </defs>
      <rect width="160" height="100" fill={`url(#${a})`} />
      <path d="M98 100 L124 46 L138 70 L146 58 L160 84 V100 Z" fill="#0b2033" opacity="0.75" />
      <rect width="160" height="100" fill={`url(#${b})`} />
      <circle cx="13" cy="12" r="3.6" style={{ fill: "var(--color-accent)" }} />
      <text x="150" y="17" textAnchor="end" fontFamily={FONT} fontSize="12" fontWeight="300" fill="#fff">
        19:42
      </text>
      <rect x="10" y="23" width="18" height="26" rx="2" fill={COVERS[3]} stroke="#fff" strokeWidth="1.5" />
      <Covers x={32} y={31} width={12} height={18} gap={2.6} count={7} />
      <rect x="10" y="64" width="52" height="7" rx="2" fill="#fff" opacity="0.95" />
      <rect x="10" y="74.5" width="34" height="2.2" rx="1.1" fill="#fff" opacity="0.5" />
      <rect x="10" y="81" width="27" height="9.5" rx="4.75" fill="#fff" />
      <path d="M20.6 83.2 L25.6 85.75 L20.6 88.3 Z" fill="#05070a" />
      <circle cx="43.5" cy="85.75" r="4.4" fill="#fff" opacity="0.22" />
    </>
  ),
  // Time at the left, quiet, a thin line, small covers.
  minimal: () => (
    <>
      <rect width="160" height="100" fill="#10141c" />
      <rect x="12" y="15" width="30" height="2.2" rx="1.1" fill="#fff" opacity="0.4" />
      <text x="10.5" y="47" fontFamily={FONT} fontSize="33" fontWeight="100" letterSpacing="-1.6" fill="#f2f4f8">
        19:42
      </text>
      <rect x="12" y="54" width="22" height="2.2" rx="1.1" fill="#fff" opacity="0.6" />
      <rect x="38" y="54" width="16" height="2.2" rx="1.1" fill="#fff" opacity="0.28" />
      <path d="M12 67.5 H148" stroke="#fff" strokeOpacity="0.16" strokeWidth="0.7" />
      <Covers x={12} y={73} width={12} height={18} gap={3.5} count={9} />
    </>
  ),
  // Near black, the time out of dots, gray covers: one in color.
  kiln: ({ a, b }) => (
    <>
      <defs>
        <pattern id={a} width="2.5" height="2.5" patternUnits="userSpaceOnUse">
          <circle cx="1.25" cy="1.25" r="0.98" fill="#f4f4f2" />
        </pattern>
        <pattern id={b} width="5" height="5" patternUnits="userSpaceOnUse">
          <circle cx="2.5" cy="2.5" r="0.45" fill="#fff" opacity="0.13" />
        </pattern>
      </defs>
      <rect width="160" height="100" fill="#09090a" />
      <rect width="160" height="100" fill={`url(#${b})`} />
      <circle cx="12" cy="11" r="1.5" style={{ fill: "var(--color-accent-text)" }} />
      <rect x="17" y="10" width="20" height="2" fill="#fff" opacity="0.35" />
      <rect x="126" y="10" width="24" height="2" fill="#fff" opacity="0.25" />
      <text x="80" y="53" textAnchor="middle" fontFamily="Consolas, Cascadia Mono, monospace" fontSize="38" fontWeight="700" letterSpacing="-0.5" fill={`url(#${a})`}>
        19:42
      </text>
      <Covers x={12} y={68} width={15} height={22} gap={5.2} count={7} gray />
      <rect x="12" y="68" width="15" height="22" rx="0.8" fill={COVERS[0]} />
    </>
  ),
  // The fan: one cover in front, the others turned away at its sides.
  karussell: ({ a }) => (
    <>
      <defs>
        <radialGradient id={a} cx="0.5" cy="0.62" r="0.6">
          <stop offset="0" stopColor="#4a3a86" />
          <stop offset="1" stopColor="#06080c" />
        </radialGradient>
      </defs>
      <rect width="160" height="100" fill={`url(#${a})`} />
      <text x="80" y="21" textAnchor="middle" fontFamily={FONT} fontSize="16" fontWeight="200" letterSpacing="-0.6" fill="#fff">
        19:42
      </text>
      <path d="M24 39 L36 41.5 V73.5 L24 76 Z" fill={COVERS[2]} opacity="0.5" />
      <path d="M136 39 L124 41.5 V73.5 L136 76 Z" fill={COVERS[5]} opacity="0.5" />
      <path d="M36.5 36 L50 39 V76 L36.5 79 Z" fill={COVERS[4]} opacity="0.75" />
      <path d="M123.5 36 L110 39 V76 L123.5 79 Z" fill={COVERS[1]} opacity="0.75" />
      <path d="M48 33 L65 36.5 V78.5 L48 82 Z" fill={COVERS[0]} opacity="0.95" />
      <path d="M112 33 L95 36.5 V78.5 L112 82 Z" fill={COVERS[3]} opacity="0.95" />
      <rect x="62.5" y="28.5" width="35" height="52.5" rx="2.4" fill={COVERS[6]} stroke="#fff" strokeOpacity="0.5" strokeWidth="0.7" />
      <circle cx="80" cy="50" r="8" fill="#fff" opacity="0.3" />
      <rect x="69" y="69.5" width="22" height="3" rx="1.5" fill="#fff" opacity="0.85" />
      <rect x="66" y="88" width="28" height="2.8" rx="1.4" fill="#fff" opacity="0.8" />
    </>
  ),
  // The widgets: a few cards with something in each.
  overview: () => (
    <>
      <rect width="160" height="100" fill="#10141c" />
      <g fill="#fff" fillOpacity="0.07" stroke="#fff" strokeOpacity="0.12" strokeWidth="0.6">
        <rect x="10" y="10" width="66" height="36" rx="5" />
        <rect x="81" y="10" width="32" height="36" rx="5" />
        <rect x="118" y="10" width="32" height="36" rx="5" />
        <rect x="10" y="51" width="43" height="39" rx="5" />
        <rect x="58" y="51" width="55" height="39" rx="5" />
        <rect x="118" y="51" width="32" height="39" rx="5" />
      </g>
      <text x="16" y="33" fontFamily={FONT} fontSize="17" fontWeight="300" letterSpacing="-0.6" fill="#fff">
        19:42
      </text>
      <rect x="17" y="38" width="24" height="2" rx="1" fill="#fff" opacity="0.35" />
      <circle cx="97" cy="28" r="9" fill="none" stroke="#fff" strokeOpacity="0.14" strokeWidth="3.2" />
      <path d="M97 19 A9 9 0 1 1 88.4 30.8" fill="none" style={{ stroke: "var(--color-accent-text)" }} strokeWidth="3.2" strokeLinecap="round" />
      <circle cx="134" cy="25" r="6" fill="#f2c14e" />
      <rect x="126" y="36" width="16" height="2.2" rx="1.1" fill="#fff" opacity="0.4" />
      {[60, 68, 76].map((y, i) => (
        <g key={y}>
          <circle cx="18" cy={y} r="2" fill="none" stroke="#fff" strokeOpacity="0.5" strokeWidth="0.9" />
          <rect x="23" y={y - 1.1} width={[22, 16, 19][i]} height="2.2" rx="1.1" fill="#fff" opacity="0.4" />
        </g>
      ))}
      <path d="M64 81 L73 72 L81 76 L90 63 L98 69 L107 59" fill="none" style={{ stroke: "var(--color-accent-text)" }} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
      {[0, 1, 2, 3].map((i) => (
        <rect key={i} x={124 + (i % 2) * 11} y={59 + Math.floor(i / 2) * 12} width="9" height="9" rx="2.4" fill={COVERS[i + 1]} opacity="0.85" />
      ))}
    </>
  ),
};

/** A small picture of a Start design, drawn, not a screenshot: it fills its box (16:10) and needs no game. */
export function DesignThumb({ design, className }: { design: StartDesignId; className?: string }) {
  const id = useId();
  return (
    <svg viewBox="0 0 160 100" preserveAspectRatio="xMidYMid slice" aria-hidden className={cn("block size-full select-none", className)}>
      {SCENES[design]({ a: `${id}a`, b: `${id}b` })}
    </svg>
  );
}
