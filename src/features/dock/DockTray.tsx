import { useQuery } from "@tanstack/react-query";
import { type CSSProperties, type PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from "react";
import { callNative } from "@/lib/native";
import { keepInside } from "./keepInside";
import "./dock-tray.css";

/** One icon of Windows' notification area; mirrors `TrayItem` in dock/tray.rs. */
export interface TrayItem {
  /** Stable across polls and Explorer restarts. */
  id: string;
  /** Short ("WhatsApp"). */
  name: string;
  /** The app's whole tooltip (may have several lines). */
  tooltip: string;
  /** A PNG data URL, or null (then the name's first letter). */
  icon: string | null;
  /** A count read from the tooltip ("3 ungelesene Nachrichten"). */
  badge: number | null;
  /** In Windows' overflow ("Ausgeblendete Symbole"), not on the taskbar itself. */
  hidden: boolean;
  /** Seen on the taskbar just now (tooltip and badge current); else likely there. */
  live: boolean;
}

/** How an icon is clicked. Windows passes one click on: the dock never sends "double". */
export type TrayButton = "left" | "right" | "double";

export const dockTray = () => callNative<TrayItem[]>("dock_tray");
export const clickTrayItem = (id: string, button: TrayButton) => callNative<void>("dock_tray_click", { id, button });

export const DOCK_TRAY_KEY = ["dock", "tray"] as const;
const NONE: TrayItem[] = [];

/** The tray icons, read every 2.5 s while `enabled` (Rust answers from its cache in between).
 * `keep`: not read meanwhile, but the last ones stay (the dock slid away: had they gone, the bar
 * would get narrower while it slides). */
export function useDockTray(enabled: boolean, keep = false): TrayItem[] {
  const query = useQuery({ queryKey: DOCK_TRAY_KEY, queryFn: dockTray, enabled, refetchInterval: 2500, staleTime: 1000 });
  return enabled || keep ? (query.data ?? NONE) : NONE;
}

/** Which icons the row shows and which wait behind "^", as on the taskbar: the row has the
 * pinned ones and the taskbar's own, then ones in the overflow with a count, at most `max`,
 * in the order given; the overflow's other icons wait behind "^". */
export function splitTray(items: readonly TrayItem[], max: number, pinned: readonly string[] = []): { row: TrayItem[]; more: TrayItem[] } {
  const room = Math.max(0, Math.floor(Number.isFinite(max) ? max : 0));
  const rank = (item: TrayItem) => (pinned.includes(item.id) || !item.hidden ? 0 : item.badge ? 1 : 2);
  const chosen = new Set(
    items
      .map((item, index) => ({ item, index }))
      .filter(({ item }) => rank(item) < 2)
      .sort((a, b) => rank(a.item) - rank(b.item) || a.index - b.index)
      .slice(0, room)
      .map(({ item }) => item.id),
  );
  return { row: items.filter((item) => chosen.has(item.id)), more: items.filter((item) => !chosen.has(item.id)) };
}

/** A count as the badge shows it. */
export const badgeText = (count: number) => (count > 99 ? "99+" : String(count));

/** What a screen reader says for an icon: its tooltip on one line. */
export const trayLabel = (item: TrayItem) =>
  (item.tooltip.trim() || item.name)
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .join(", ");

/** The second click of a double click comes this soon after the first (ms). */
const DOUBLE_CLICK = 450;

/** A small picture for the samples: a shape on a coloured disc. */
const sample = (fill: string, shape: string) =>
  `data:image/svg+xml;utf8,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><circle cx="16" cy="16" r="15" fill="${fill}"/>${shape}</svg>`)}`;

/** Icons for the Design Studio's stage and the gallery: some on the taskbar, some with counts. */
export const SAMPLE_TRAY: readonly TrayItem[] = [
  {
    id: "sample-cloud",
    name: "Cloud",
    tooltip: "Cloud – Persönlich\nAuf dem neuesten Stand",
    icon: sample("#2f7de1", '<path d="M10 21h12a4 4 0 0 0 .6-8 6 6 0 0 0-11.4 1.4A3.4 3.4 0 0 0 10 21z" fill="#fff"/>'),
    badge: null,
    hidden: false,
    live: true,
  },
  {
    id: "sample-chat",
    name: "Chat",
    tooltip: "Chat – 3 ungelesene Nachrichten",
    icon: sample("#25b864", '<path d="M16 8.5a7.5 7.5 0 0 0-6.5 11.2L8.5 23.5l3.9-1A7.5 7.5 0 1 0 16 8.5z" fill="#fff"/>'),
    badge: 3,
    hidden: false,
    live: true,
  },
  {
    id: "sample-voice",
    name: "Voice",
    tooltip: "Voice – 12 ungelesene Nachrichten",
    icon: sample("#5865f2", '<rect x="9" y="11" width="14" height="10" rx="5" fill="#fff"/><circle cx="13.2" cy="16" r="1.5" fill="#5865f2"/><circle cx="18.8" cy="16" r="1.5" fill="#5865f2"/>'),
    badge: 12,
    hidden: true,
    live: true,
  },
  {
    id: "sample-games",
    name: "Spiele",
    tooltip: "Spiele – synchronisiert",
    icon: sample("#1b2838", '<circle cx="19" cy="13" r="4" fill="none" stroke="#fff" stroke-width="2"/><circle cx="12" cy="20" r="2.6" fill="#fff"/><path d="M13.6 18.8l3.4-3" stroke="#fff" stroke-width="2"/>'),
    badge: null,
    hidden: true,
    live: false,
  },
  {
    id: "sample-music",
    name: "Musik",
    tooltip: "Musik",
    icon: sample("#1db954", '<path d="M9.5 12.5c4.5-1.4 9-1 13 1M10.5 16.3c3.8-1.1 7.4-.8 10.6.9M11.4 19.8c3-.8 5.8-.6 8.3.7" fill="none" stroke="#111" stroke-width="2" stroke-linecap="round"/>'),
    badge: null,
    hidden: true,
    live: false,
  },
  {
    id: "sample-shield",
    name: "Sicherheit",
    tooltip: "Windows-Sicherheit\nKeine Aktionen erforderlich",
    icon: sample("#2b3240", '<path d="M16 7.5l7 2.6v5.4c0 4.4-3 7.6-7 9-4-1.4-7-4.6-7-9v-5.4z" fill="#3b82f6"/><path d="M12.8 16.2l2.3 2.3 4.2-4.4" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>'),
    badge: null,
    hidden: true,
    live: false,
  },
];

interface DockTrayProps {
  /** The icons (`useDockTray`); in a preview without any, the samples. */
  items: readonly TrayItem[];
  /** A click on an icon: "left", or "right" for the app's menu. */
  onClick?: (id: string, button: TrayButton) => void;
  /** In a dock at the left or right edge: a column, the popover beside it. */
  vertical?: boolean;
  /** A picture (Design Studio, gallery): no buttons, no popover, no calls. */
  preview?: boolean;
  /** Icons in the row at most; the rest wait behind "^". */
  max?: number;
  /** Ids that always get a place in the row (a choice of the user's), like the taskbar's own. */
  pinned?: readonly string[];
  /** The popover is open (the dock window must keep the pointer for it). */
  onBusy?: (busy: boolean) => void;
  /** Grows each time the pointer has left the dock: the popover closes. */
  pointerGone?: number;
}

/** The middle of an element along the row (layout px: the bar may be zoomed). */
const placeOf = (element: HTMLElement, vertical: boolean) => (vertical ? element.offsetTop + element.offsetHeight / 2 : element.offsetLeft + element.offsetWidth / 2);

const keepPopInside = (popup: HTMLElement | null) => {
  if (popup) keepInside(popup);
};

function Chevron({ open, vertical }: { open: boolean; vertical: boolean }) {
  return (
    <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden className="nova-dock-tray-chevron" data-open={open || undefined} data-vertical={vertical || undefined}>
      <path d="m2.5 7.5 3.5-3.5 3.5 3.5" />
    </svg>
  );
}

interface IconProps {
  item: TrayItem;
  preview: boolean;
  onPress: (item: TrayItem, button: TrayButton) => void;
  onHover: (item: TrayItem | null, target?: HTMLElement) => void;
}

/** One icon: its picture (or first letter) and its count. */
function TrayIcon({ item, preview, onPress, onHover }: IconProps) {
  const picture = item.icon ? <img src={item.icon} alt="" draggable={false} /> : <span className="nova-dock-tray-letter">{(item.name.trim()[0] ?? "?").toUpperCase()}</span>;
  const badge = item.badge ? <b className="nova-dock-tray-badge">{badgeText(item.badge)}</b> : null;
  const hover = {
    onPointerEnter: (event: ReactPointerEvent<HTMLElement>) => onHover(item, event.currentTarget),
    onPointerLeave: () => onHover(null),
  };
  if (preview) {
    return (
      <span className="nova-dock-tray-icon" data-guess={!item.live || undefined} aria-label={trayLabel(item)} role="img">
        {picture}
        {badge}
      </span>
    );
  }
  return (
    <button
      type="button"
      className="nova-dock-tray-icon"
      data-guess={!item.live || undefined}
      aria-label={trayLabel(item)}
      onClick={() => onPress(item, "left")}
      onContextMenu={(event) => {
        event.preventDefault();
        onPress(item, "right");
      }}
      {...hover}
    >
      {picture}
      {badge}
    </button>
  );
}

/**
 * Windows' notification area in the dock's system corner: the apps' tray icons (WhatsApp,
 * Discord, Steam, OneDrive …) with their counts. A click is the app's own click, a right
 * click opens its menu. Like the taskbar, the row has the icons Windows shows there (and
 * `pinned` ones), the others wait behind "^" in a small popover.
 */
export function DockTray({ items, onClick, vertical = false, preview = false, max = 4, pinned, onBusy, pointerGone = 0 }: DockTrayProps) {
  const shown = preview && items.length === 0 ? SAMPLE_TRAY : items;
  const { row, more } = splitTray(shown, max, pinned);
  const [open, setOpen] = useState(false);
  const [tip, setTip] = useState<{ text: string; at: number } | null>(null);
  const [caption, setCaption] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const lastClick = useRef<{ id: string; at: number } | null>(null);
  const shownOpen = open && more.length > 0 && !preview;

  useEffect(() => {
    setOpen(false);
    setTip(null);
  }, [pointerGone]);
  useEffect(() => {
    if (!shownOpen) setCaption(null);
    onBusy?.(shownOpen);
  }, [shownOpen, onBusy]);
  // Gone while the popover was open: the dock is no longer busy with it.
  useEffect(() => () => onBusy?.(false), [onBusy]);
  useEffect(() => {
    if (!shownOpen) return;
    const close = (event: Event) => {
      if (event instanceof KeyboardEvent) {
        const from = event.target as HTMLElement | null;
        if (from?.closest?.("input, textarea")) return;
        if (event.key === "Escape") setOpen(false);
      } else if (!box.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener("keydown", close);
    window.addEventListener("pointerdown", close, true);
    return () => {
      window.removeEventListener("keydown", close);
      window.removeEventListener("pointerdown", close, true);
    };
  }, [shownOpen]);

  if (shown.length === 0) return null;

  const press = (item: TrayItem, button: TrayButton) => {
    if (preview) return;
    if (button === "left") {
      const now = Date.now();
      // The second click of a double click: the app had its click (Windows passes one on).
      const last = lastClick.current;
      if (last && last.id === item.id && now - last.at < DOUBLE_CLICK) return;
      lastClick.current = { id: item.id, at: now };
    }
    setTip(null);
    setOpen(false);
    onClick?.(item.id, button);
  };
  // The tooltip above the icon, where it is in the row.
  const hoverRow = (item: TrayItem | null, target?: HTMLElement) => {
    if (!item || !target || shownOpen) return setTip(null);
    setTip({ text: item.tooltip.trim() || item.name, at: placeOf(target, vertical) });
  };
  const hoverMore = (item: TrayItem | null) => setCaption(item ? item.tooltip.trim() || item.name : null);
  const counted = more.some((item) => item.badge);
  const chevron = (
    <>
      <Chevron open={shownOpen} vertical={vertical} />
      {counted && <i className="nova-dock-tray-dot" aria-hidden />}
    </>
  );

  return (
    <div ref={box} className="nova-dock-tray" data-vertical={vertical || undefined} role="group" aria-label="Infobereich">
      {more.length > 0 &&
        (preview ? (
          <span className="nova-dock-tray-more" aria-label={`Weitere Symbole (${more.length})`} role="img">
            {chevron}
          </span>
        ) : (
          <button
            type="button"
            className="nova-dock-tray-more"
            data-open={shownOpen || undefined}
            aria-label={`Weitere Symbole (${more.length})`}
            aria-expanded={shownOpen}
            onClick={() => {
              setTip(null);
              setOpen((now) => !now);
            }}
            onPointerEnter={(event) => {
              if (!shownOpen) setTip({ text: `${more.length} weitere Symbole`, at: placeOf(event.currentTarget, vertical) });
            }}
            onPointerLeave={() => setTip(null)}
          >
            {chevron}
          </button>
        ))}
      {row.map((item) => (
        <TrayIcon key={item.id} item={item} preview={preview} onPress={press} onHover={hoverRow} />
      ))}
      {tip && !shownOpen && !preview && (
        <span ref={keepPopInside} className="nova-dock-tip nova-dock-tray-tip" role="tooltip" style={{ "--at": `${tip.at}px` } as CSSProperties}>
          {tip.text}
        </span>
      )}
      {shownOpen && (
        <div ref={keepPopInside} className="nova-dock-pop nova-dock-tray-pop" role="dialog" aria-label="Weitere Symbole">
          <div className="nova-dock-tray-grid" style={{ "--cols": Math.min(4, more.length) } as CSSProperties}>
            {more.map((item) => (
              <TrayIcon key={item.id} item={item} preview={false} onPress={press} onHover={hoverMore} />
            ))}
          </div>
          <p className="nova-dock-tray-caption">{caption ?? "Rechtsklick öffnet das Menü"}</p>
        </div>
      )}
    </div>
  );
}
