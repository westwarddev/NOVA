import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";
import { prefersReducedMotion } from "@/design/themeDom";

/** How long a closed popup stays to fade out (the CSS animation is as long). */
export const LEAVE_MS = 150;

/** Whether popups fade out: not in tests (they check what is gone at once), not with reduced motion. */
function fades(): boolean {
  if (import.meta.env.MODE === "test") return false;
  return !prefersReducedMotion();
}

/**
 * A popup slot of the dock (a card, a menu, the search): what it showed stays for a moment after
 * it closes, marked data-leaving so the CSS fades it out, instead of vanishing at once. It takes
 * no clicks meanwhile, and something new in the slot replaces it at once. The wrapper is
 * display: contents, so the popup is placed as before.
 */
export function Leaving({ children }: { children: ReactNode }) {
  const shown = children !== null && children !== undefined && children !== false;
  const last = useRef<ReactNode>(null);
  const [leaving, setLeaving] = useState(false);
  const [wasShown, setWasShown] = useState(shown);
  // Each opening is a popup of its own: opened again while the last one still fades, it starts
  // afresh (asks for the keyboard again, empty search) instead of carrying on with the old one.
  const [turn, setTurn] = useState(0);
  if (wasShown !== shown) {
    setWasShown(shown);
    setLeaving(!shown && last.current !== null && fades());
    if (shown) setTurn((n) => n + 1);
  }
  if (shown) last.current = children;
  useEffect(() => {
    if (!leaving) return;
    const timer = window.setTimeout(() => {
      last.current = null;
      setLeaving(false);
    }, LEAVE_MS);
    return () => window.clearTimeout(timer);
  }, [leaving]);
  return (
    <div className="nova-dock-leaving" data-leaving={leaving || undefined} aria-hidden={leaving || undefined} inert={leaving || undefined}>
      <Fragment key={turn}>{shown ? children : leaving ? last.current : null}</Fragment>
    </div>
  );
}
