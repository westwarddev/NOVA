import { ChevronDown, Eye, LayoutGrid, MousePointer2, Plus, Redo2, Undo2, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type ReactNode, useCallback, useEffect, useMemo, useState } from "react";
import { SegmentedControl, SettingLine } from "@/components/settings-kit";
import { Button, IconButton } from "@/components/ui/Button";
import { Skeleton } from "@/components/ui/Skeleton";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { Switch } from "@/components/ui/Switch";
import { addWidget, configWidget, current, removeWidget, sizeWidget, styleWidget } from "@/features/desktop/arrange";
import { type Arrangement, ARRANGEMENTS } from "@/features/desktop/arrangements";
import { desktopKind, SIZE_NAMES, STYLE_NAMES } from "@/features/desktop/catalog";
import { DesktopCanvas } from "@/features/desktop/DesktopCanvas";
import { PLAIN_DRESS } from "@/features/desktop/DesktopWidgetView";
import { arrange, editDesktop, layoutOf, previewDesktop, reload, step, switchDesktop, useDesktopStatus } from "@/features/desktop/store";
import type { DesktopLayout, DesktopWidget } from "@/features/desktop/types";
import { WidgetSettings } from "@/features/desktop/WidgetSettings";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import { DeskGallery } from "./DeskGallery";
import { onStage, setDeskStage, shownDisplay, useDeskStage } from "./stage";

/** How long "Kurz zeigen" shows the desktop (s). */
const PREVIEW = 8;

/** Clock, calendar and more on the desktop, behind every window. */
export function DesktopWidgetsSection() {
  const { status, ready, failed } = useDesktopStatus();
  const { display: chosen, picked, room: staged } = useDeskStage();
  const [gallery, setGallery] = useState(false);
  const display = shownDisplay(status.displays, chosen);
  const key = display?.key ?? chosen;
  const layout = layoutOf(status, key);
  const room = useMemo(() => staged ?? (display ? onStage(display).room : { w: 1536, h: 816 }), [staged, display]);
  const { enabled } = status.prefs;
  const { canUndo, canRedo } = status;

  /** The layout with everything where it shows now: what a change starts from. */
  const now = useCallback(() => current(layout, room, useDeskStage.getState().heights), [layout, room]);
  const put = (next: DesktopLayout | null, tag?: string) => next && void arrange(key, next, tag);

  // While this tab is open Strg+Z takes back what happened to the desktop first, then the design.
  useEffect(() => {
    if (!canUndo && !canRedo) return;
    const onKey = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || (event.target as HTMLElement | null)?.closest?.("input, textarea, [contenteditable=true]")) return;
      const pressed = event.key.toLowerCase();
      const back = pressed === "z" && !event.shiftKey;
      const again = pressed === "y" || (pressed === "z" && event.shiftKey);
      if (!(back && canUndo) && !(again && canRedo)) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      void step(back);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [canUndo, canRedo]);

  const wear = (arrangement: Arrangement) => {
    setDeskStage({ peek: null, picked: null });
    void arrange(key, arrangement.build()).then((kept) => {
      if (kept && !status.prefs.enabled) void switchDesktop(true);
    });
  };

  if (failed) return <StatusMessage error={new Error("Die Desktop-Widgets antworten gerade nicht.")} subject="die Desktop-Widgets" onRetry={() => void reload()} />;
  if (!ready)
    return (
      <div className="flex flex-col gap-3 py-3" aria-busy="true" aria-label="Desktop-Widgets werden geladen">
        <Skeleton className="h-10 w-full" />
        <Skeleton className="h-44 w-full" />
      </div>
    );

  return (
    <section aria-label="Desktop-Widgets">
      <SettingLine label="Widgets auf dem Desktop" description="Uhr, Kalender, Notizen und mehr, hinter all deinen Fenstern.">
        <Switch label="Widgets auf dem Desktop" checked={enabled} onChange={(on) => void switchDesktop(on)} />
      </SettingLine>

      {status.displays.length > 1 && (
        <div className="py-2">
          <SegmentedControl label="Bildschirm" value={key} options={status.displays.map((d) => ({ value: d.key, label: d.name }))} onChange={(next) => setDeskStage({ display: next, picked: null, peek: null })} />
        </div>
      )}

      <div className="pt-1 pb-3">
        <h3 className="mb-2 text-[12.5px] font-medium text-fg-muted">Fertige Anordnungen</h3>
        <ul className="grid grid-cols-2 gap-2">
          {ARRANGEMENTS.map((arrangement) => (
            <ArrangementCard key={arrangement.id} arrangement={arrangement} onChoose={() => wear(arrangement)} />
          ))}
        </ul>
      </div>

      <div className="flex flex-wrap gap-2 pb-3">
        <Button size="sm" variant="primary" icon={<MousePointer2 size={14} aria-hidden />} disabled={!isDesktop() || !display} title={isDesktop() ? "NOVA geht zur Seite, und du ziehst die Widgets auf deinem echten Desktop" : "Geht nur in der Desktop-App"} onClick={() => void editDesktop(key)}>
          Auf dem Desktop anordnen
        </Button>
        <Button size="sm" icon={<Eye size={14} aria-hidden />} disabled={!isDesktop() || layout.widgets.length === 0} title={`Zeigt den Desktop für ${PREVIEW} Sekunden`} onClick={() => void previewDesktop(PREVIEW)}>
          Kurz zeigen
        </Button>
      </div>

      <div className="border-t border-line pt-3 pb-2">
        <div className="mb-1.5 flex items-center gap-1">
          <h3 className="mr-auto text-[12.5px] font-medium text-fg-muted">{layout.widgets.length === 0 ? "Deine Widgets" : `Deine Widgets (${layout.widgets.length})`}</h3>
          <IconButton size="sm" label="Desktop: rückgängig" disabled={!canUndo} onClick={() => void step(true)} className="disabled:opacity-35">
            <Undo2 size={15} aria-hidden />
          </IconButton>
          <IconButton size="sm" label="Desktop: wiederholen" disabled={!canRedo} onClick={() => void step(false)} className="disabled:opacity-35">
            <Redo2 size={15} aria-hidden />
          </IconButton>
          <Button size="sm" icon={<Plus size={14} aria-hidden />} onClick={() => setGallery(true)}>
            Hinzufügen
          </Button>
        </div>
        {layout.widgets.length === 0 ? (
          <div className="flex items-center gap-3 rounded-[14px] border border-dashed border-line px-4 py-4">
            <LayoutGrid size={18} strokeWidth={1.8} aria-hidden className="shrink-0 text-fg-subtle" />
            <p className="text-[12.5px] leading-snug text-fg-muted">Noch ist dein Desktop leer. Nimm eine Anordnung von oben oder such dir einzelne Widgets aus.</p>
          </div>
        ) : (
          <ul className="flex flex-col gap-1">
            {layout.widgets.map((widget) => (
              <WidgetRow
                key={widget.id}
                widget={widget}
                open={picked === widget.id}
                onOpen={(open) => setDeskStage({ picked: open ? widget.id : null })}
                onRemove={() => {
                  put(removeWidget(now(), widget.id));
                  if (picked === widget.id) setDeskStage({ picked: null });
                }}
                settings={
                  <WidgetSettings
                    widget={widget}
                    onStyle={(style) => put(styleWidget(now(), widget.id, style))}
                    onSize={(size) => put(sizeWidget(now(), widget.id, size, useDeskStage.getState().heights))}
                    onConfig={(patch) => put(configWidget(now(), widget.id, patch, useDeskStage.getState().heights), `config:${widget.id}`)}
                    onRemove={() => {
                      put(removeWidget(now(), widget.id));
                      setDeskStage({ picked: null });
                    }}
                  />
                }
              />
            ))}
          </ul>
        )}
        {layout.widgets.length > 0 && <p className="pt-2 text-[11.5px] leading-snug text-fg-subtle">Auf der Bühne links kannst du sie auch ziehen. Mit den Pfeiltasten geht es genau.</p>}
      </div>

      <DeskGallery
        open={gallery}
        onClose={() => setGallery(false)}
        placed={layout.widgets.map((w) => w.kind)}
        onAdd={(kind) => {
          const added = addWidget(now(), kind);
          if (!added) return false;
          void arrange(key, added.layout);
          setDeskStage({ picked: added.id });
          return true;
        }}
      />
    </section>
  );
}

const CARD = { w: 1536, h: 864 } as const;
const CARD_RECT = { x: 0, y: 0, ...CARD } as const;

/** A ready-made desktop, small. Pointed at, the stage shows it; a click puts it there. */
function ArrangementCard({ arrangement, onChoose }: { arrangement: Arrangement; onChoose: () => void }) {
  const layout = useMemo(() => arrangement.build(), [arrangement]);
  const wall = useDeskStage((s) => s.wall);
  const [width, setWidth] = useState(160);
  const measure = useCallback((element: HTMLElement | null) => {
    if (element && element.clientWidth > 0) setWidth(element.clientWidth);
  }, []);
  const show = () => setDeskStage({ peek: layout });
  const hide = () => setDeskStage({ peek: null });
  useEffect(() => hide, []);
  return (
    <li className="relative overflow-hidden rounded-[14px] border border-line bg-white/[0.03] transition-[border-color,transform] duration-200 ease-nova hover:border-white/25 has-[button:active]:scale-[0.985]">
      <div ref={measure} aria-hidden inert className="relative aspect-video overflow-hidden bg-[#1b2940] bg-cover" style={wall ? { backgroundImage: `url("${wall.url}")` } : undefined}>
        <div className="absolute top-0 left-0 origin-top-left" style={{ width: CARD.w, height: CARD.h, transform: `scale(${width / CARD.w})` }}>
          <DesktopCanvas layout={layout} room={layout.area} display={CARD_RECT} wall={wall} dress={PLAIN_DRESS} preview />
        </div>
      </div>
      <button type="button" onClick={onChoose} onPointerEnter={show} onPointerLeave={hide} onFocus={(event) => event.currentTarget.matches(":focus-visible") && show()} onBlur={hide} className="absolute inset-0 rounded-[14px]" aria-label={`${arrangement.name}: ${arrangement.mood}`} />
      <div aria-hidden className="px-2.5 pt-2 pb-2.5">
        <p className="truncate text-[12.5px] font-semibold text-fg">{arrangement.name}</p>
        <p className="truncate text-[11.5px] text-fg-subtle">{arrangement.mood}</p>
      </div>
    </li>
  );
}

/** One widget: what it is and how it looks; a click opens what can be set about it. */
function WidgetRow({ widget, open, onOpen, onRemove, settings }: { widget: DesktopWidget; open: boolean; onOpen: (open: boolean) => void; onRemove: () => void; settings: ReactNode }) {
  const known = desktopKind(widget.kind);
  if (!known) return null;
  const Icon = known.icon;
  return (
    <li className={cn("rounded-[14px] transition-colors", open ? "bg-white/[0.05] ring-1 ring-white/10" : "hover:bg-white/[0.03]")}>
      <div className="flex items-center gap-1 pr-1.5">
        <button type="button" aria-expanded={open} onClick={() => onOpen(!open)} className="flex min-w-0 flex-1 items-center gap-2.5 rounded-[14px] px-2.5 py-2 text-left">
          <Icon size={16} strokeWidth={1.9} aria-hidden className={cn("shrink-0", open ? "text-accent-text" : "text-fg-muted")} />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-[13px] font-medium text-fg">{known.name}</span>
            <span className="block truncate text-[11.5px] text-fg-subtle">
              {SIZE_NAMES[widget.size]}, {STYLE_NAMES[widget.style]}
            </span>
          </span>
          <ChevronDown size={14} aria-hidden className={cn("shrink-0 text-fg-subtle transition-transform duration-300 ease-nova", open && "rotate-180")} />
        </button>
        <IconButton size="sm" label={`${known.name} vom Desktop nehmen`} onClick={onRemove}>
          <X size={14} aria-hidden />
        </IconButton>
      </div>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.24, ease: [0.22, 1, 0.36, 1] }} className="overflow-hidden">
            <div className="px-2.5 pt-1 pb-3">{settings}</div>
          </motion.div>
        )}
      </AnimatePresence>
    </li>
  );
}
