import { type RefObject, useLayoutEffect, useRef, useState } from "react";

export interface ElementSize {
  width: number;
  height: number;
}

/**
 * The size an element has on screen, kept current while it changes. Widgets use it to show
 * only what fits their tile. Null until measured, and where nothing can measure (tests), so
 * a caller decides what "unknown" means for it.
 */
export function useElementSize<T extends HTMLElement>(): [RefObject<T | null>, ElementSize | null] {
  const ref = useRef<T | null>(null);
  const [size, setSize] = useState<ElementSize | null>(null);
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const update = (width: number, height: number) => setSize((last) => (last && last.width === width && last.height === height ? last : { width, height }));
    // The whole box, padding included: the same on the first look and on every change.
    const measure = () => {
      const box = element.getBoundingClientRect();
      update(box.width, box.height);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, size];
}
