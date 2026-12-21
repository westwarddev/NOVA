import { RestoreCard } from "../windows/RestoreCard";
import { DesktopWidgetsSection } from "./DesktopWidgetsSection";
import { IconsSection } from "./IconsSection";

/** Gestalten → Desktop: what lies on the desktop itself, behind every window. */
export function DesktopPanel() {
  return (
    <div className="flex flex-col gap-1 py-1">
      <DesktopWidgetsSection />
      <IconsSection />
      <RestoreCard />
    </div>
  );
}
