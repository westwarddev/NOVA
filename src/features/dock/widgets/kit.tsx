import type { LucideIcon } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";

/** The tile a widget draws in the bar. Inside it 1em is a quarter of an icon, so everything
 * grows and shrinks with the dock. */
export function TileBox({ children, className, style, tone }: { children: ReactNode; className?: string; style?: CSSProperties; tone?: string }) {
  return (
    <span className={["nova-dock-tile", className].filter(Boolean).join(" ")} data-tone={tone} style={style}>
      {children}
    </span>
  );
}

/** A ring filled to `value` (0–1), something in its middle. Sizes in em. */
export function Ring({ value, size = 2.7, width = 3.4, color = "var(--dock-accent)", track = "rgb(255 255 255 / 0.13)", children, className }: { value: number; size?: number; width?: number; color?: string; track?: string; children?: ReactNode; className?: string }) {
  const round = 2 * Math.PI * 15.5;
  const filled = Math.min(1, Math.max(0, Number.isFinite(value) ? value : 0)) * round;
  return (
    <span className={["nova-w-ring", className].filter(Boolean).join(" ")} style={{ width: `${size}em`, height: `${size}em` }}>
      <svg viewBox="0 0 36 36" aria-hidden>
        <circle cx="18" cy="18" r="15.5" fill="none" stroke={track} strokeWidth={width} />
        <circle cx="18" cy="18" r="15.5" fill="none" stroke={color} strokeWidth={width} strokeLinecap="round" strokeDasharray={`${filled} ${round}`} transform="rotate(-90 18 18)" style={{ transition: "stroke-dasharray 600ms cubic-bezier(0.22, 1, 0.36, 1), stroke 300ms ease" }} />
      </svg>
      {children !== undefined && <span className="nova-w-ring-inner">{children}</span>}
    </span>
  );
}

/** A small curve of the last values (0–`max`), filled below. */
export function Spark({ values, max, color = "var(--dock-accent)", height = 44, className }: { values: readonly (number | null)[]; max?: number; color?: string; height?: number; className?: string }) {
  const clean = values.map((v) => (v === null || !Number.isFinite(v) ? 0 : v));
  const top = Math.max(max ?? 0, ...clean, 1);
  const width = 200;
  const points = clean.length > 1 ? clean.map((v, i) => [(i / (clean.length - 1)) * width, height - 2 - (v / top) * (height - 4)] as const) : [];
  const line = points.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(1)}`).join(" ");
  const id = `spark-${color.replace(/[^a-z0-9]/gi, "")}`;
  return (
    <svg className={["nova-w-sparkline", className].filter(Boolean).join(" ")} viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" style={{ height }} aria-hidden>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor={color} stopOpacity="0.35" />
          <stop offset="1" stopColor={color} stopOpacity="0" />
        </linearGradient>
      </defs>
      {points.length > 1 && (
        <>
          <path d={`${line} L${width} ${height} L0 ${height} Z`} fill={`url(#${id})`} />
          <path d={line} fill="none" stroke={color} strokeWidth="1.8" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
        </>
      )}
    </svg>
  );
}

/** The top of a card: its symbol, its name, and what it offers on the right. */
export function CardHead({ icon: Icon, title, children }: { icon: LucideIcon; title: string; children?: ReactNode }) {
  return (
    <div className="nova-w-head">
      <Icon size={14} strokeWidth={2.2} aria-hidden />
      <span>{title}</span>
      {children && <span className="nova-w-head-end">{children}</span>}
    </div>
  );
}

/** A button in a card. */
export function Btn({ children, onClick, tone = "plain", label, disabled, wide, round }: { children: ReactNode; onClick?: () => void; tone?: "plain" | "primary" | "danger" | "ghost"; label?: string; disabled?: boolean; wide?: boolean; round?: boolean }) {
  return (
    <button type="button" className="nova-w-btn" data-tone={tone} data-wide={wide || undefined} data-round={round || undefined} aria-label={label} title={label} disabled={disabled} onClick={onClick}>
      {children}
    </button>
  );
}

/** − value + */
export function Stepper({ label, value, onChange, min, max, step = 1, format = String }: { label: string; value: number; onChange: (value: number) => void; min: number; max: number; step?: number; format?: (value: number) => string }) {
  return (
    <div className="nova-w-stepper" role="group" aria-label={label}>
      <span className="nova-w-stepper-label">{label}</span>
      <button type="button" aria-label={`${label} weniger`} disabled={value <= min} onClick={() => onChange(Math.max(min, value - step))}>
        −
      </button>
      <b>{format(value)}</b>
      <button type="button" aria-label={`${label} mehr`} disabled={value >= max} onClick={() => onChange(Math.min(max, value + step))}>
        +
      </button>
    </div>
  );
}

/** One of a few, as small pills. */
export function Chips<T extends string | number>({ label, value, options, onChange }: { label: string; value: T | null; options: readonly { value: T; label: string }[]; onChange: (value: T) => void }) {
  return (
    <div className="nova-w-chips" role="radiogroup" aria-label={label}>
      {options.map((option) => (
        <button key={String(option.value)} type="button" role="radio" aria-checked={option.value === value} onClick={() => onChange(option.value)}>
          {option.label}
        </button>
      ))}
    </div>
  );
}

/** A colour for a load: calm, busy, at its limit. */
export function loadColor(percent: number): string {
  if (percent >= 85) return "#f87171";
  if (percent >= 60) return "#fbbf24";
  return "var(--dock-accent)";
}
