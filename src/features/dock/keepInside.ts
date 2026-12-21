/**
 * Keeps a dock popup (menu, downloads, tip, volume) inside the window: near the ends of a long
 * bar, or with the bar at the start, it would reach past the window's edge and be cut off.
 * It moves by `--nudge-x`/`--nudge-y` (dock.css), in the popup's own pixels: the bar may be
 * zoomed to fit, and what it measures is the zoomed size.
 */
export function keepInside(popup: HTMLElement, margin = 8): void {
  popup.style.setProperty("--nudge-x", "0px");
  popup.style.setProperty("--nudge-y", "0px");
  const rect = popup.getBoundingClientRect();
  if (!rect.width || !popup.offsetWidth) return;
  const zoom = rect.width / popup.offsetWidth;
  const { innerWidth: width, innerHeight: height } = window;
  const dx = rect.left < margin ? margin - rect.left : rect.right > width - margin ? Math.max(margin - rect.left, width - margin - rect.right) : 0;
  const dy = rect.top < margin ? margin - rect.top : rect.bottom > height - margin ? Math.max(margin - rect.top, height - margin - rect.bottom) : 0;
  if (dx) popup.style.setProperty("--nudge-x", `${dx / zoom}px`);
  if (dy) popup.style.setProperty("--nudge-y", `${dy / zoom}px`);
}

/** Every open popup of a dock. One that is fading out (Leaving.tsx) stays where it was: measured
 * in the middle of its fade it would jump. */
export function keepPopupsInside(dock: HTMLElement | null): void {
  dock?.querySelectorAll<HTMLElement>(".nova-dock-menu, .nova-dock-stack, .nova-dock-tip, .nova-dock-pop, .nova-dock-card, .nova-dock-drawer").forEach((popup) => {
    if (!popup.closest("[data-leaving]")) keepInside(popup);
  });
}
