import { type ReactNode, useState } from "react";
import { SegmentedControl } from "@/components/settings-kit";
import type { NovaDesign } from "@/design/design";
import { AllWindowsPanel } from "./AllWindowsPanel";

type Whose = "nova" | "all";
const WHOSE = [
  { value: "nova", label: "NOVA" },
  { value: "all", label: "Alle Programme" },
] as const;

/** Kept in the window's own storage: whoever works on all windows finds them open again. */
const WHOSE_KEY = "nova.studio.windows";

function lastWhose(): Whose {
  try {
    return localStorage.getItem(WHOSE_KEY) === "all" ? "all" : "nova";
  } catch {
    return "nova";
  }
}

/** Whose windows are shaped: NOVA's own, or those of every program. */
export function WindowsOf({ nova, design }: { nova: ReactNode; design: NovaDesign }) {
  const [whose, setWhose] = useState<Whose>(lastWhose);
  const choose = (next: Whose) => {
    setWhose(next);
    try {
      localStorage.setItem(WHOSE_KEY, next);
    } catch {
      // Not kept: next time it opens on NOVA's window.
    }
  };
  return (
    <>
      <div className="flex justify-center pt-1 pb-2">
        <SegmentedControl label="Wessen Fenster" value={whose} options={WHOSE} onChange={choose} />
      </div>
      {whose === "nova" ? nova : <AllWindowsPanel design={design} />}
    </>
  );
}
