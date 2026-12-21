import { LayoutTemplate } from "lucide-react";
import { SettingCard, SettingLine } from "@/components/settings-kit";
import { DesignChoices } from "@/features/home/start/DesignPicker";

/** How Start looks: the same choice as the "Design" button on Start itself. */
export function StartDesignSettings() {
  return (
    <SettingCard title="Start" icon={LayoutTemplate}>
      <SettingLine label="Startseite" description="So sieht NOVA aus, wenn du es öffnest. Auf der Startseite wechselst du das Design auch oben rechts." stacked>
        <div className="max-w-[760px]">
          <DesignChoices label="Startseite" />
        </div>
      </SettingLine>
    </SettingCard>
  );
}
