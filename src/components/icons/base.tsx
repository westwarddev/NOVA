import type { LucideIcon, LucideProps } from "lucide-react";
import { forwardRef, type ReactNode } from "react";
import "./icons.css";

/** What a symbol draws with. Everything is on a 24 × 24 grid, as lucide's are. */
export interface Pen {
  /** The line's width on the grid. */
  w: number;
  /** Under 15 px there is no room for details: fewer bars, dots and lines. */
  small: boolean;
  /** A drawn box whose outer edges land on whole pixels at this size, so its sides stay sharp. */
  box: (x: number, y: number, width: number, height: number, radius: number) => Box;
  /** The same for a box without a line around it. */
  fill: (x: number, y: number, width: number, height: number, radius: number) => Box;
}

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
  rx: number;
}

/** How wide the line is on screen (px): nearly the same at every size, or small symbols look thin. */
export function lineWidth(size: number): number {
  return size <= 14 ? 1.4 : size <= 17 ? 1.5 : size <= 20 ? 1.6 : size * 0.075;
}

export function penFor(size: number, w: number, ratio = 1): Pen {
  // Device pixels per grid unit.
  const k = (size * ratio) / 24;
  const snap = (x: number, y: number, width: number, height: number, radius: number, line: number): Box => {
    const half = (line * k) / 2;
    const start = (at: number) => (Math.round(at * k - half) + half) / k;
    const end = (at: number) => (Math.round(at * k + half) - half) / k;
    const left = start(x);
    const top = start(y);
    const round = (value: number) => Number(value.toFixed(3));
    return { x: round(left), y: round(top), width: round(end(x + width) - left), height: round(end(y + height) - top), rx: radius };
  };
  return { w, small: size < 15, box: (x, y, width, height, radius) => snap(x, y, width, height, radius, w), fill: (x, y, width, height, radius) => snap(x, y, width, height, radius, 0) };
}

const pixelRatio = () => (typeof window === "undefined" ? 1 : window.devicePixelRatio || 1);

/**
 * One of NOVA's symbols. Takes what lucide's take (size, className, strokeWidth, color), so
 * either kind fits wherever a `LucideIcon` is wanted. Parts marked `data-tone` are the second
 * tone (icons.css); `icon-on` in the class names is the chosen, filled state.
 */
export function novaIcon(name: string, draw: (pen: Pen) => ReactNode): LucideIcon {
  const Icon = forwardRef<SVGSVGElement, Omit<LucideProps, "ref">>(function NovaIcon({ size = 24, color = "currentColor", strokeWidth, absoluteStrokeWidth, className, children, ...rest }, ref) {
    const px = Number(size);
    // Sizes in em know no pixels: drawn as a 16 px symbol is.
    const known = Number.isFinite(px) && px > 0 ? px : 16;
    const given = strokeWidth === undefined ? Number.NaN : Number(strokeWidth);
    const w = Number.isFinite(given) ? (absoluteStrokeWidth ? (given * 24) / known : given) : (lineWidth(known) * 24) / known;
    const named = "aria-label" in rest || "aria-labelledby" in rest || "role" in rest;
    return (
      <svg
        ref={ref}
        xmlns="http://www.w3.org/2000/svg"
        width={size}
        height={size}
        viewBox="0 0 24 24"
        fill="none"
        stroke={color}
        strokeWidth={Number(w.toFixed(3))}
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden={named ? undefined : true}
        data-icon={name}
        {...rest}
        className={className ? `nova-icon ${className}` : "nova-icon"}
      >
        {draw(penFor(known, w, pixelRatio()))}
        {children}
      </svg>
    );
  });
  Icon.displayName = name;
  return Icon;
}
