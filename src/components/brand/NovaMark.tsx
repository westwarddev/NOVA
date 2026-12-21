import { cn } from "@/lib/cn";
import markUrl from "@/assets/nova-mark.png";

/** The NOVA mark: the N with its star, cut out of its background so it sits on any glass. The app icon is the same mark on a dark tile. */
export function NovaMark({ size = 32, className }: { size?: number; className?: string }) {
  return (
    <img
      src={markUrl}
      alt=""
      aria-hidden
      draggable={false}
      width={size}
      height={size}
      // Inline size: the CSS reset gives images `height: auto`, which would let a flex parent stretch it.
      style={{ width: size, height: size }}
      className={cn("shrink-0 select-none", className)}
    />
  );
}
