import type { LucideIcon } from "lucide-react";
import { cn } from "@/lib/cn";
import "./icons.css";

/** The design's accent, a cooler neighbour of it, grey, and green for what protects you. */
export type TileTone = "accent" | "cool" | "graphite" | "safe";

/** A symbol on a small coloured tile, as in the Mac's settings (icons.css has the colours). */
export function IconTile({ icon: Icon, tone = "accent", size = 28, className }: { icon: LucideIcon; tone?: TileTone; size?: number; className?: string }) {
  // Both even or both odd, so the symbol sits on whole pixels in the middle.
  const symbol = size - 2 * Math.round((size * 0.39) / 2);
  return (
    <span aria-hidden data-tone={tone} className={cn("nova-icon-tile", className)} style={{ width: size, height: size, borderRadius: Math.round(size * 0.29) }}>
      <Icon size={symbol} absoluteStrokeWidth strokeWidth={symbol < 15 ? 1.4 : symbol <= 20 ? 1.55 : symbol * 0.075} aria-hidden />
    </span>
  );
}
