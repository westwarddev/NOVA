import { useCallback } from "react";
import { create } from "zustand";
import { useDashboard } from "@/features/dashboard/store";
import { DEFAULT_DESIGN, isStartDesign, type StartDesignId } from "./model";

/**
 * Which Start design the user chose, on Start itself or in Settings (both read this store).
 * In the window's own storage: it is there before the first picture, so Start never flashes
 * another design first.
 */
export const DESIGN_KEY = "nova.start.design";

function stored(): StartDesignId {
  try {
    const value = localStorage.getItem(DESIGN_KEY);
    return isStartDesign(value) ? value : DEFAULT_DESIGN;
  } catch {
    return DEFAULT_DESIGN;
  }
}

interface StartDesignState {
  design: StartDesignId;
  setDesign: (design: StartDesignId) => void;
}

export const useStartDesign = create<StartDesignState>()((set) => ({
  design: stored(),
  setDesign: (design) => {
    try {
      localStorage.setItem(DESIGN_KEY, design);
    } catch {
      // Storage off: the choice lasts until NOVA restarts.
    }
    set({ design });
  },
}));

/** Choosing a design the way the user does. Customizing the widgets belongs to the overview, so any other design ends it (else Start flips back). */
export function useChooseDesign(): (design: StartDesignId) => void {
  const setDesign = useStartDesign((s) => s.setDesign);
  const setEditing = useDashboard((s) => s.setEditing);
  return useCallback(
    (design) => {
      if (design !== "overview") setEditing(false);
      setDesign(design);
    },
    [setDesign, setEditing],
  );
}
