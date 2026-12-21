import { useEffect, useState } from "react";
import { cn } from "@/lib/cn";

/** How long the old picture stays under the new one fading in (ms). */
const FADE_MS = 560;

/**
 * A CSS background that fades into the next one instead of jumping: gradients can't be
 * animated, so the new one is laid over the old and fades in.
 */
export function CrossFade({ background, className }: { background: string; className?: string }) {
  const [layers, setLayers] = useState<string[]>([background]);
  useEffect(() => {
    setLayers((now) => (now.at(-1) === background ? now : [...now.slice(-1), background]));
    const timer = setTimeout(() => setLayers([background]), FADE_MS);
    return () => clearTimeout(timer);
  }, [background]);
  return (
    <>
      {layers.map((layer, index) => (
        <div key={`${index === 0 ? "base" : "next"}:${layer}`} aria-hidden className={cn("absolute inset-0 bg-cover bg-center", index > 0 && "nova-stage-fade", className)} style={{ backgroundImage: layer }} />
      ))}
    </>
  );
}
