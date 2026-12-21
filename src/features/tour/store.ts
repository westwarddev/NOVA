import { create } from "zustand";
import type { NovaDesign } from "@/design/design";
import type { LookSettings } from "@/design/looks";
import { isDesktop } from "@/lib/native";
import { usePageVisible } from "@/lib/time";
import { pickLook, useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";

/** "update": the short one for those who already know NOVA from 1.x. */
export type SetupVariant = "full" | "update";
export type SetupStepId = "hello" | "new" | "uses" | "look" | "pc" | "speak" | "ai" | "done";

export const SETUP_STEPS: Record<SetupVariant, readonly SetupStepId[]> = {
  full: ["hello", "uses", "look", "pc", "speak", "ai", "done"],
  update: ["new", "look", "pc", "done"],
};

interface TourState {
  open: boolean;
  variant: SetupVariant;
  at: SetupStepId;
  /** Which way the last step went, so the next one comes in from that side. */
  forwards: boolean;
  /** The design when the setup began: the way back on the look's step (the window's part of it
   * also survives a restart, see `setupLook` in the settings). */
  origin: NovaDesign | null;
  /** The icons were asked to be shown at the end. */
  icons: boolean;
  /** From the beginning, whenever someone asks (Settings, command palette). */
  start: () => void;
  /** What is due by itself: where it was left, if NOVA was closed in between. */
  resume: () => void;
  goTo: (step: SetupStepId) => void;
  next: () => void;
  back: () => void;
  /** Ends it for good, finished or skipped; it can be started again from Settings. */
  close: () => void;
}

/** Which setup hasn't been done yet, if any. */
export function dueVariant({ tourSeen, updateTour } = useSettings.getState()): SetupVariant | null {
  return !tourSeen ? "full" : updateTour ? "update" : null;
}

export const useTour = create<TourState>()((set, get) => {
  const order = () => SETUP_STEPS[get().variant];
  const begin = (variant: SetupVariant, at: SetupStepId) => set({ open: true, variant, at, forwards: true, origin: null, icons: false });
  const settings = useSettings.getState;
  const goTo = (step: SetupStepId) => {
    const steps = order();
    if (!steps.includes(step)) return;
    set({ at: step, forwards: steps.indexOf(step) >= steps.indexOf(get().at) });
    // Only the one that comes by itself also comes back by itself.
    if (dueVariant()) settings().setSetupStep(step);
  };
  return {
    open: false,
    variant: "full",
    at: "hello",
    forwards: true,
    origin: null,
    icons: false,
    start: () => {
      useSettings.setState({ setupLook: null });
      begin("full", SETUP_STEPS.full[0]!);
    },
    resume: () => {
      const variant = dueVariant();
      if (!variant) return;
      const left = SETUP_STEPS[variant].find((step) => step === settings().setupStep);
      begin(variant, left ?? SETUP_STEPS[variant][0]!);
    },
    goTo,
    next: () => {
      const step = order()[order().indexOf(get().at) + 1];
      if (step) goTo(step);
    },
    back: () => {
      const step = order()[order().indexOf(get().at) - 1];
      if (step) goTo(step);
    },
    close: () => {
      const first = dueVariant() !== null;
      set({ open: false });
      useSettings.setState({ tourSeen: true, updateTour: false, setupStep: "", setupLook: null });
      useUi.getState().setPaletteOpen(false);
      // Started again from Settings, one is back there.
      if (first) useUi.getState().navigate("home");
    },
  };
});

/** Puts a look on NOVA's own window to try it. How it looked before is kept until one is chosen. */
export function tryLook(look: LookSettings): void {
  const now = useSettings.getState();
  useSettings.setState({ ...look, setupLook: now.setupLook ?? pickLook(now) });
}

/** The look the window wears now stays. */
export function keepLook(): void {
  useSettings.setState({ setupLook: null });
}

/** A look that was only tried comes off again. */
export function undoTriedLook(): void {
  const { setupLook } = useSettings.getState();
  if (setupLook) useSettings.setState({ ...setupLook, setupLook: null });
}

/** The setup comes first: "What's new" waits until it is over. */
export function useTourPending(): boolean {
  const open = useTour((s) => s.open);
  const due = useSettings((s) => dueVariant(s) !== null);
  return open || (isDesktop() && due);
}

/** Whether an update has to wait for the setup. One that is due goes on where it was after the
 * restart, so it holds nothing up while nobody sees the window: whoever only ever starts NOVA
 * with Windows would get no update anymore. */
export function useTourHoldsUpdate(): boolean {
  const pending = useTourPending();
  const due = useSettings((s) => dueVariant(s) !== null);
  const visible = usePageVisible();
  return pending && (visible || !due);
}
