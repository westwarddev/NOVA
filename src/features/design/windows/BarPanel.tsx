import { type ReactNode, useState } from "react";
import { SegmentedControl } from "@/components/settings-kit";
import { WindowsTaskbarPanel } from "./WindowsTaskbarPanel";

type Bar = "nova" | "windows";
const BARS = [
  { value: "nova", label: "NOVA-Dock" },
  { value: "windows", label: "Windows-Taskleiste" },
] as const;

/** Kept in the window's own storage: whoever works on the taskbar finds it open again. */
const BAR_KEY = "nova.studio.bar";

function lastBar(): Bar {
  try {
    return localStorage.getItem(BAR_KEY) === "windows" ? "windows" : "nova";
  } catch {
    return "nova";
  }
}

/** The bar at the edge of the screen: NOVA's dock, or Windows' own taskbar made nicer. */
export function BarPanel({ dock }: { dock: ReactNode }) {
  const [bar, setBar] = useState<Bar>(lastBar);
  const choose = (next: Bar) => {
    setBar(next);
    try {
      localStorage.setItem(BAR_KEY, next);
    } catch {
      // Not kept: next time it opens on the dock.
    }
  };
  return (
    <>
      <div className="flex justify-center pt-1 pb-2">
        <SegmentedControl label="Welche Leiste" value={bar} options={BARS} onChange={choose} />
      </div>
      {bar === "nova" ? dock : <WindowsTaskbarPanel onDock={() => choose("nova")} />}
    </>
  );
}
