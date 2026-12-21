import { Check, ChevronDown, Pencil, Plus, RotateCcw, SlidersHorizontal, Trash, Undo2 } from "lucide-react";
import { WidgetsIcon } from "@/components/icons";
import { useState } from "react";
import { Badge } from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Menu, type MenuEntry } from "@/components/ui/Menu";
import { useActiveLayout, useDashboard } from "@/features/dashboard/store";
import { LayoutNameDialog } from "./LayoutNameDialog";

export function DashboardToolbar({ onAddWidget }: { onAddWidget: () => void }) {
  const layouts = useDashboard((s) => s.layouts);
  const editing = useDashboard((s) => s.editing);
  const storageError = useDashboard((s) => s.storageError);
  const lastRemoved = useDashboard((s) => s.lastRemoved);
  const { setActive, setEditing, createLayout, renameLayout, deleteLayout, resetActiveLayout, undoRemove } = useDashboard.getState();
  const active = useActiveLayout();
  const [dialog, setDialog] = useState<"create" | "rename" | "delete" | "reset" | null>(null);

  if (!active) return null;

  const entries: MenuEntry[] = [
    ...layouts.map(
      (layout): MenuEntry => ({
        kind: "item",
        id: layout.id,
        label: layout.name,
        checked: layout.id === active.id,
        icon: layout.id === active.id ? <Check size={14} /> : null,
        onSelect: () => setActive(layout.id),
      }),
    ),
    { kind: "separator", id: "sep" },
    { kind: "item", id: "new", label: "Neues Layout …", icon: <Plus size={14} />, onSelect: () => setDialog("create") },
    { kind: "item", id: "rename", label: `„${active.name}“ umbenennen …`, icon: <Pencil size={14} />, onSelect: () => setDialog("rename") },
    {
      kind: "item",
      id: "delete",
      label: `„${active.name}“ löschen …`,
      icon: <Trash size={14} />,
      danger: true,
      disabled: layouts.length <= 1,
      onSelect: () => setDialog("delete"),
    },
  ];

  return (
    <div className="mb-4 flex min-h-9 items-center justify-between gap-3">
      <Menu
        label="Layouts der Startseite"
        entries={entries}
        trigger={(props) => (
          <button
            type="button"
            {...props}
            className="flex h-9 items-center gap-2 rounded-control px-2.5 text-[14px] font-semibold text-fg transition-colors hover:bg-white/[0.06]"
          >
            <WidgetsIcon size={16} className="text-accent-text" aria-hidden />
            <span className="max-w-60 truncate">{active.name}</span>
            <ChevronDown size={15} className="text-fg-subtle" aria-hidden />
            <span className="sr-only">— Layout wechseln</span>
          </button>
        )}
      />

      <div className="flex items-center gap-2">
        {storageError && (
          <Badge tone="warning" className="max-w-80" >
            <span className="truncate" title={storageError}>
              {storageError}
            </span>
          </Badge>
        )}
        {editing ? (
          <>
            {lastRemoved && (
              <Button size="sm" variant="ghost" icon={<Undo2 size={14} aria-hidden />} onClick={undoRemove}>
                Entfernen rückgängig
              </Button>
            )}
            <Button size="sm" variant="ghost" icon={<RotateCcw size={14} aria-hidden />} onClick={() => setDialog("reset")}>
              Zurücksetzen
            </Button>
            <Button size="sm" variant="secondary" icon={<Plus size={14} aria-hidden />} onClick={onAddWidget}>
              Widget hinzufügen
            </Button>
            <Button size="sm" variant="primary" icon={<Check size={14} aria-hidden />} onClick={() => setEditing(false)}>
              Fertig
            </Button>
          </>
        ) : (
          <Button size="sm" variant="secondary" icon={<SlidersHorizontal size={14} aria-hidden />} onClick={() => setEditing(true)}>
            Anpassen
          </Button>
        )}
      </div>

      <LayoutNameDialog
        open={dialog === "create" || dialog === "rename"}
        mode={dialog === "rename" ? "rename" : "create"}
        initialName={dialog === "rename" ? active.name : ""}
        onClose={() => setDialog(null)}
        onSubmit={(name, template) => (dialog === "rename" ? renameLayout(active.id, name) : createLayout(name, template))}
      />
      <ConfirmDialog
        open={dialog === "delete"}
        title={`„${active.name}“ löschen?`}
        description="Das Layout und die Einstellungen seiner Widgets werden entfernt. Deine anderen Layouts bleiben, wie sie sind."
        confirmLabel="Layout löschen"
        cancelLabel="Abbrechen"
        danger
        onConfirm={() => deleteLayout(active.id)}
        onClose={() => setDialog(null)}
      />
      <ConfirmDialog
        open={dialog === "reset"}
        title="Dieses Layout zurücksetzen?"
        description="Widgets, Größen und Einstellungen sind danach wieder wie am Anfang."
        confirmLabel="Layout zurücksetzen"
        cancelLabel="Abbrechen"
        danger
        onConfirm={resetActiveLayout}
        onClose={() => setDialog(null)}
      />
    </div>
  );
}
