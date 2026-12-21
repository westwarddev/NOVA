import { useEffect } from "react";
import { useDashboard } from "@/features/dashboard/store";
import { cn } from "@/lib/cn";
import { DashboardHome } from "./DashboardHome";
import { useStartDesign } from "./start/design";
import { DesignPicker } from "./start/DesignPicker";
import { StartScreen } from "./start/StartScreen";

/**
 * Start: greeting, time and the games to start right away, in one of the Start designs, or the
 * widget dashboard ("Übersicht"), as the user likes it. Customizing the widgets (e.g. from the
 * command palette) brings the dashboard.
 *
 * The button to choose the design belongs to the page, not to a design: it stays in its place
 * whatever is chosen. The widgets scroll below it, so their scrollbar doesn't push it either.
 */
export default function HomePage() {
  const design = useStartDesign((s) => s.design);
  const setDesign = useStartDesign((s) => s.setDesign);
  const editing = useDashboard((s) => s.editing);

  useEffect(() => {
    if (editing && design !== "overview") setDesign("overview");
  }, [editing, design, setDesign]);

  const overview = design === "overview" || editing;
  return (
    // 70px: the title bar.
    <div className={cn("flex h-[calc(100vh-70px)] flex-col", !overview && "min-h-[540px]")}>
      <div className="relative z-30 flex shrink-0 justify-end px-[clamp(10px,1.4vw,20px)] pb-2.5">
        <DesignPicker />
      </div>
      {overview ? (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <DashboardHome />
        </div>
      ) : (
        <div className="min-h-0 flex-1 px-[clamp(10px,1.4vw,20px)] pb-[clamp(10px,1.4vw,20px)]">
          <StartScreen design={design} />
        </div>
      )}
    </div>
  );
}
