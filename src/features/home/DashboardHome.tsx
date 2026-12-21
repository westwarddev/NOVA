import { Plus } from "lucide-react";
import { WidgetsIcon } from "@/components/icons";
import { useEffect, useState } from "react";
import { Page } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/Button";
import { Skeleton } from "@/components/ui/Skeleton";
import { useActiveLayout, useDashboard } from "@/features/dashboard/store";
import { AddWidgetDialog } from "./AddWidgetDialog";
import { DashboardGrid } from "./DashboardGrid";
import { DashboardToolbar } from "./DashboardToolbar";
import { WidgetSettingsDialog } from "./WidgetSettingsDialog";

/** The widget dashboard ("Übersicht"), one of the Start designs. */
export function DashboardHome() {
  const layout = useActiveLayout();
  const editing = useDashboard((s) => s.editing);
  const setEditing = useDashboard((s) => s.setEditing);
  const [addOpen, setAddOpen] = useState(false);
  const [configuring, setConfiguring] = useState<string | null>(null);

  // Customize mode belongs to this page; leaving Home ends it.
  useEffect(() => () => setEditing(false), [setEditing]);

  useEffect(() => {
    if (!editing) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) setEditing(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [editing, setEditing]);

  const revealWidget = (instanceId: string) => {
    requestAnimationFrame(() => {
      document.querySelector(`[data-instance="${instanceId}"]`)?.scrollIntoView?.({ block: "nearest", behavior: "smooth" });
    });
  };

  if (!layout) {
    return (
      <Page>
        <Skeleton className="h-64 rounded-widget" />
      </Page>
    );
  }

  return (
    <Page>
      <DashboardToolbar onAddWidget={() => setAddOpen(true)} />
      {editing && (
        <p className="-mt-2 mb-4 text-[12px] text-fg-subtle">
          Zieh Widgets an eine andere Stelle und zieh an einer Ecke, um die Größe zu ändern. Mit der Tastatur: Pfeiltasten verschieben, Umschalt + Pfeiltasten ändern die Größe. Drück Esc, wenn du fertig bist.
        </p>
      )}

      {layout.widgets.length === 0 ? (
        <div className="glass flex flex-col items-center justify-center gap-3 rounded-widget px-6 py-20 text-center">
          <span className="flex size-12 items-center justify-center rounded-[14px] border border-line bg-white/[0.04] text-accent-text">
            <WidgetsIcon size={22} aria-hidden />
          </span>
          <p className="text-[15px] font-medium text-fg">„{layout.name}“ ist leer</p>
          <p className="max-w-sm text-[13px] text-fg-muted">Füg Widgets hinzu und bau dir deine Startseite.</p>
          <Button variant="primary" size="sm" icon={<Plus size={14} aria-hidden />} onClick={() => setAddOpen(true)} className="mt-2">
            Widget hinzufügen
          </Button>
        </div>
      ) : (
        <DashboardGrid widgets={layout.widgets} editing={editing} onConfigure={setConfiguring} />
      )}

      <AddWidgetDialog open={addOpen} onClose={() => setAddOpen(false)} onAdded={revealWidget} />
      <WidgetSettingsDialog instanceId={configuring} onClose={() => setConfiguring(null)} />
    </Page>
  );
}
