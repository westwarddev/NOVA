import { useEffect, useRef } from "react";
import { useUi } from "@/stores/ui";
import type { RouteId } from "./navigation";

/**
 * Takes the part of this page somebody asked for (`openAt` in stores/ui.ts): the command palette
 * and the dock's search lead straight to "Doppelte Dateien", not just to "Aufräumen".
 */
export function useSpot(route: RouteId, open: (part: string) => void): void {
  const spot = useUi((s) => (s.route === route ? s.spot : null));
  const latest = useRef(open);
  latest.current = open;
  useEffect(() => {
    if (!spot) return;
    useUi.setState({ spot: null });
    latest.current(spot);
  }, [spot]);
}

/** Longer than a part takes to load; what isn't there by then isn't coming. */
const PATIENCE_MS = 6000;

/**
 * Brings the section with this heading into view and lights it up, as soon as it is there: parts
 * of a page load on their own. The keyboard and a screen reader go on from the heading.
 */
export function revealWhenThere(headingId: string): void {
  const show = () => {
    const heading = document.getElementById(headingId);
    if (!heading) return false;
    const section = heading.closest<HTMLElement>("section") ?? heading;
    section.scrollIntoView?.({ block: "start" });
    heading.tabIndex = -1;
    heading.style.outline = "none";
    heading.focus({ preventScroll: true });
    section.classList.add("setting-found");
    setTimeout(() => section.classList.remove("setting-found"), 1800);
    return true;
  };
  if (show()) return;
  const stop = () => {
    watch.disconnect();
    clearTimeout(timer);
  };
  const watch = new MutationObserver(() => {
    if (show()) stop();
  });
  const timer = setTimeout(stop, PATIENCE_MS);
  watch.observe(document.body, { childList: true, subtree: true });
}
