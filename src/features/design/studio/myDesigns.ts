import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";
import type { NovaDesign } from "@/design/design";

/** A design the user kept under a name (only on this PC). */
export interface MyDesign {
  id: string;
  name: string;
  design: NovaDesign;
  savedAt: number;
}

interface MyDesignsState {
  designs: MyDesign[];
  save: (name: string, design: NovaDesign) => MyDesign;
  remove: (id: string) => void;
}

/** At most this many own designs; the oldest go first. */
const MOST = 24;
const NAME_CHARS = 40;

export function cleanName(name: string): string {
  return name.replace(/\s+/g, " ").trim().slice(0, NAME_CHARS) || "Mein Design";
}

export const useMyDesigns = create<MyDesignsState>()(
  persist(
    (set) => ({
      designs: [],
      save: (name, design) => {
        const saved: MyDesign = { id: `mine-${Date.now().toString(36)}`, name: cleanName(name), design, savedAt: Date.now() };
        set((state) => ({ designs: [saved, ...state.designs].slice(0, MOST) }));
        return saved;
      },
      remove: (id) => set((state) => ({ designs: state.designs.filter((d) => d.id !== id) })),
    }),
    { name: "nova.designs", version: 1, storage: createJSONStorage(() => localStorage) },
  ),
);
