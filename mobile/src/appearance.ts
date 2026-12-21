// What the app looks like right now: bright or dark, which design, and what the PC said
// about its own. On its own so the settings and the connection (store.ts) can set it
// without loading the theme.

import { create } from "zustand";
import { DEFAULT_CHOICE, type DesignChoice, type DesignFacts } from "./design/design";

export type Appearance = "system" | "dark" | "light";

export interface Look {
  mode: Appearance;
  choice: DesignChoice;
  /** The PC's design as it sent it last, kept for when it is off. `null` until a PC with NOVA 2.0 did. */
  pc: DesignFacts | null;
}

/** `shown` is what the screens draw; it follows `wanted` at once or behind the veil (ui/DesignVeil.tsx). */
export const useAppearance = create<{ wanted: Look; shown: Look }>(() => {
  const first: Look = { mode: "dark", choice: DEFAULT_CHOICE, pc: null };
  return { wanted: first, shown: first };
});

/** Set while the veil is on screen: it then decides when a new look appears. */
let veil: ((next: Look) => void) | null = null;

export function setVeil(handler: ((next: Look) => void) | null): void {
  veil = handler;
}

/** Draws what is wanted; the veil calls this once nothing can be seen changing. */
export function showWanted(): void {
  const { wanted, shown } = useAppearance.getState();
  if (wanted !== shown) useAppearance.setState({ shown: wanted });
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/**
 * Changes the look. Another design, or bright for dark, comes softly; the user's own
 * accent and corners follow the finger at once.
 */
export function setLook(change: Partial<Look>, how: "soft" | "now" = "soft"): void {
  const before = useAppearance.getState().wanted;
  const next: Look = { ...before, ...change };
  if (same(before, next)) return;
  useAppearance.setState({ wanted: next });
  if (how === "now") return showWanted();
  const follows = next.choice.base === "pc" && !same(before.pc, next.pc);
  const big = before.mode !== next.mode || before.choice.base !== next.choice.base || follows;
  if (big && veil) veil(next);
  else showWanted();
}
