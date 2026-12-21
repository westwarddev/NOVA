import { ArrowRight, Plus, Search, ShieldCheck } from "lucide-react";
import { useMemo, useState } from "react";
import { IconTile, PluginIcon } from "@/components/icons";
import { Page, PageHeader } from "@/components/layout/PageHeader";
import { Badge } from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { useActiveLayout, useDashboard } from "@/features/dashboard/store";
import { FieldRow } from "@/features/home/WidgetSettingsDialog";
import { notify } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { useUi } from "@/stores/ui";
import { resolveConfig } from "@/widgets/config";
import { RegisteredWidget } from "@/widgets/RegisteredWidget";
import { usePluginWidgets } from "@/widgets/pluginRegistry";
import { WIDGETS } from "@/widgets/registry";
import { CATEGORY_LABELS, type WidgetCategory, type WidgetDefinition } from "@/widgets/types";

const SOURCE_LABEL = { local: "Nur lokal", system: "Daten vom PC", network: "Nutzt das Internet" } as const;
const ROW = 96;
const GAP = 16;

export default function WidgetStudioPage() {
  const layout = useActiveLayout();
  const addWidget = useDashboard((s) => s.addWidget);
  const updateWidgetConfig = useDashboard((s) => s.updateWidgetConfig);
  const navigate = useUi((s) => s.navigate);
  const [category, setCategory] = useState<WidgetCategory | "all">("all");
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState(WIDGETS[0]!.id);
  const [configs, setConfigs] = useState<Record<string, Record<string, unknown>>>({});
  const pluginWidgets = usePluginWidgets((s) => s.widgets);
  const widgets = useMemo<readonly WidgetDefinition[]>(() => [...WIDGETS, ...pluginWidgets], [pluginWidgets]);

  const categories = useMemo(() => [...new Set(widgets.map((w) => w.category))], [widgets]);
  const visible = widgets.filter(
    (w) =>
      (category === "all" || w.category === category) &&
      (!query.trim() || `${w.name} ${w.description}`.toLowerCase().includes(query.trim().toLowerCase())),
  );
  const selected = widgets.find((w) => w.id === selectedId) ?? widgets[0]!;
  const config = configs[selected.id] ?? {};
  const resolved = resolveConfig(selected.configSchema, config);

  const add = () => {
    const id = addWidget(selected.id);
    if (!id) return;
    if (Object.keys(config).length) updateWidgetConfig(id, config);
    notify(`${selected.name} liegt jetzt auf „${layout?.name ?? "deiner Startseite"}“`, { kind: "success" });
  };

  return (
    <Page>
      <PageHeader
        title="Widget Studio"
        description="Sieh dir jedes Widget an, probier es live mit deinen Einstellungen aus und leg es auf deine Startseite."
        actions={
          <Button size="sm" variant="secondary" icon={<ArrowRight size={14} />} onClick={() => navigate("home")}>
            Zur Startseite
          </Button>
        }
      />
      <div className="grid grid-cols-[minmax(0,1fr)_440px] items-start gap-6">
        <div className="min-w-0">
          <div className="mb-4 flex flex-wrap items-center gap-2">
            <label className="glass flex h-10 w-64 items-center gap-2 rounded-full px-4 focus-within:border-line-strong">
              <Search size={15} className="text-fg-subtle" aria-hidden />
              <span className="sr-only">Widgets durchsuchen</span>
              <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Widgets durchsuchen" className="h-full flex-1 bg-transparent text-[13px] text-fg outline-none select-text placeholder:text-fg-subtle" />
            </label>
            {(["all", ...categories] as const).map((c) => (
              <button
                key={c}
                type="button"
                aria-pressed={category === c}
                onClick={() => setCategory(c)}
                className={cn(
                  "h-8 rounded-full border px-3.5 text-[12.5px] font-medium transition-colors",
                  category === c ? "accent-soft border-accent/40 text-fg" : "border-line bg-white/[0.03] text-fg-muted hover:text-fg",
                )}
              >
                {c === "all" ? "Alle" : CATEGORY_LABELS[c]}
              </button>
            ))}
          </div>
          <ul className="grid grid-cols-2 gap-3">
            {visible.map((widget) => {
              const count = layout?.widgets.filter((w) => w.widgetId === widget.id).length ?? 0;
              return (
                <li key={widget.id}>
                  <button
                    type="button"
                    onClick={() => setSelectedId(widget.id)}
                    aria-pressed={selected.id === widget.id}
                    className={cn(
                      "glass flex h-full w-full items-start gap-3.5 rounded-[18px] p-4 text-left transition-[background-color,border-color,transform] duration-200 hover:-translate-y-0.5",
                      selected.id === widget.id ? "border-accent/50 bg-white/[0.07]" : "hover:bg-white/[0.05]",
                    )}
                  >
                    <IconTile icon={widget.icon} size={42} />
                    <span className="min-w-0">
                      <span className="block text-[14px] font-semibold text-fg">{widget.name}</span>
                      <span className="mt-0.5 block text-[12.5px] leading-snug text-fg-muted">{widget.description}</span>
                      <span className="mt-2 flex flex-wrap gap-x-3 gap-y-1 text-[11px] text-fg-subtle">
                        <span>{CATEGORY_LABELS[widget.category]}</span>
                        <span>{SOURCE_LABEL[widget.dataSource]}</span>
                        {count > 0 && <span className="text-accent-text">Schon auf der Startseite{count > 1 ? ` ×${count}` : ""}</span>}
                      </span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
          <aside className="glass mt-6 flex items-start gap-3.5 rounded-[18px] p-5">
            <PluginIcon size={20} className="mt-0.5 shrink-0 text-accent-text" aria-hidden />
            <div>
              <p className="text-[14px] font-semibold text-fg">Mehr Widgets durch Plugins</p>
              <p className="mt-1 text-[12.5px] leading-relaxed text-fg-muted">
                Installierte Plugins können hier Widgets ergänzen. Jedes läuft abgeschottet vom Rest der App und bekommt nur die Rechte, die du ihm auf der Seite Plugins erlaubst.
              </p>
            </div>
          </aside>
        </div>

        <section aria-label={`Vorschau: ${selected.name}`} className="sticky top-0">
          <div className="mb-3 flex items-center justify-between">
            <h2 className="text-[15px] font-semibold text-fg">{selected.name}</h2>
            <Badge tone={selected.dataSource === "network" ? "warning" : "neutral"}>
              {selected.dataSource === "network" ? <ShieldCheck size={12} aria-hidden /> : null}
              {SOURCE_LABEL[selected.dataSource]}
            </Badge>
          </div>
          <div
            inert
            className="pointer-events-none mx-auto"
            style={{ height: selected.defaultSize.h * ROW + (selected.defaultSize.h - 1) * GAP, maxWidth: selected.defaultSize.w >= 8 ? "100%" : 440 }}
            aria-hidden
          >
            <RegisteredWidget key={`${selected.id}-${JSON.stringify(resolved)}`} id={selected.id} config={config} />
          </div>
          <div className="glass mt-4 rounded-[18px] p-5">
            {selected.configSchema.length === 0 ? (
              <p className="text-[13px] text-fg-muted">Dieses Widget hat keine Einstellungen.</p>
            ) : (
              <div className="divide-y divide-line">
                {selected.configSchema.map((field) => (
                  <FieldRow
                    key={field.key}
                    field={field}
                    value={resolved[field.key]}
                    onChange={(value) => setConfigs((all) => ({ ...all, [selected.id]: { ...all[selected.id], [field.key]: value } }))}
                  />
                ))}
              </div>
            )}
            <div className="mt-5 flex items-center justify-between gap-3 border-t border-line pt-4">
              <p className="text-[12px] text-fg-subtle tabular-nums">
                Standardgröße {selected.defaultSize.w} × {selected.defaultSize.h} · Breite {selected.minSize.w}–{selected.maxSize.w} einstellbar
              </p>
              <Button size="sm" variant="primary" icon={<Plus size={14} />} onClick={add} disabled={!layout}>
                Auf „{layout?.name ?? "Startseite"}“ legen
              </Button>
            </div>
          </div>
        </section>
      </div>
    </Page>
  );
}
