import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { DockLook } from "@/features/dock/types";
import { cleanName } from "./myDesigns";

/** A dock look the user kept under a name (only on this PC): the dock workshop's "Deine Docks". */
export interface MyDock {
  id: string;
  name: string;
  look: DockLook;
  savedAt: number;
}

interface MyDocksState {
  docks: MyDock[];
  save: (name: string, look: DockLook) => MyDock;
  remove: (id: string) => void;
}

/** At most this many own docks; the oldest go first. */
const MOST = 16;

export const useMyDocks = create<MyDocksState>()(
  persist(
    (set) => ({
      docks: [],
      save: (name, look) => {
        const saved: MyDock = { id: `dock-${Date.now().toString(36)}`, name: cleanName(name) === "Mein Design" ? "Mein Dock" : cleanName(name), look, savedAt: Date.now() };
        set((state) => ({ docks: [saved, ...state.docks].slice(0, MOST) }));
        return saved;
      },
      remove: (id) => set((state) => ({ docks: state.docks.filter((d) => d.id !== id) })),
    }),
    { name: "nova.docks", version: 1, storage: createJSONStorage(() => localStorage) },
  ),
);
