import { X } from "lucide-react";
import { type CSSProperties, type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { DockApp } from "./types";
import "./dock-preview.css";

/** A window of an app; mirrors `PreviewWindow` in dock/previews.rs. */
export interface AppWindow {
  /** Its handle as Rust gave it; only such ids can be shown, brought up or closed. */
  id: string;
  title: string;
  minimized: boolean;
  active: boolean;
  /** How big it is (or will be once restored): its picture's shape. */
  width: number;
  height: number;
}

/** Where a window's picture goes, or is, in the dock's window (page px). */
export interface PreviewSlot {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What the card needs from Windows (dock/previews.rs); the Studio's picture of the dock has none. */
export interface DockPreviewNative {
  windowsOf: (appId: string) => Promise<AppWindow[] | null>;
  /** Puts live pictures into these slots, and no others; answers where each one really is. */
  show: (slots: PreviewSlot[], scale: number) => Promise<PreviewSlot[] | null>;
  hide: () => void;
  focus: (id: string) => void;
  close: (id: string) => void;
  /** Says when pictures went by themselves (a window closed, the dock was hidden); answers how to stop listening. */
  onLost?: (lost: () => void) => () => void;
}

/** How long the pointer rests on an icon before its windows show (ms), as on Windows' taskbar. */
export const PREVIEW_DELAY = 400;
/** With a card open, the next icon's comes sooner; not at once, the pointer may only pass it on its way up. */
export const PREVIEW_SWITCH = 90;
/** How long the card stays once the pointer left the icon or the card: time for the way between them. */
export const PREVIEW_LINGER = 280;
/** Longer when the card shrank away from under the pointer, after a window's ×. */
const LINGER_SHRUNK = 1200;
/** The app's windows are looked up again this often while the card is open. */
const REFRESH = 1500;
/** A window asked to close stays off the card this long; still there after it (it asks to save), it comes back. */
const CLOSING = 1400;
/** How long a new picture takes to appear (`FADE_IN` in previews.rs, and a frame): only then the card opens behind it. */
const PICTURE_IN = 140;

/** At most this many windows side by side. */
const MOST = 5;
/** The pictures' slots (px): in a row all equally high, in a column all equally wide. */
const ROW = { high: 118, narrowest: 112, widest: 232 };
const COLUMN = { wide: 208, lowest: 72, highest: 148 };
/** As in dock-preview.css: around a tile's content, its title's line, between tiles, around them all, the "+3" button. */
const TILE = { pad: 6, head: 30, gap: 4 };
const CARD_PAD = 6;
const MORE = { row: 46, column: 32 };
/** Room kept to the window's ends. */
const MARGIN = 8;

/** A window's slot: in the window's shape, within what looks good side by side. */
export function slotSize(of: Pick<AppWindow, "width" | "height">, vertical: boolean): { w: number; h: number } {
  const shape = of.width > 0 && of.height > 0 ? of.width / of.height : 1.6;
  const within = (value: number, least: number, most: number) => Math.round(Math.min(most, Math.max(least, value)));
  return vertical ? { w: COLUMN.wide, h: within(COLUMN.wide / shape, COLUMN.lowest, COLUMN.highest) } : { w: within(ROW.high * shape, ROW.narrowest, ROW.widest), h: ROW.high };
}

/** Which tiles (by index) are on which page: as many as fit in `room`, at most five, room for the
 * "+3" button taken off once there is more than one page. `lengths` are the tiles' along the bar. */
export function previewPages(lengths: readonly number[], room: number, more: number, gap = TILE.gap, most = MOST): number[][] {
  const all = lengths.reduce((sum, length) => sum + length, 0) + gap * Math.max(0, lengths.length - 1);
  if (lengths.length <= most && all <= room) return lengths.length ? [lengths.map((_, index) => index)] : [];
  const pages: number[][] = [];
  let used = Number.POSITIVE_INFINITY;
  lengths.forEach((length, index) => {
    const page = pages[pages.length - 1];
    if (page && page.length < most && used + gap + length <= room - more - gap) {
      page.push(index);
      used += gap + length;
    } else {
      pages.push([index]);
      used = length;
    }
  });
  return pages;
}

/** How far a card of `size` around `center` must move to lie inside a window of `room` (it starts
 * at the margin when it is larger than that). */
export function nudgeInside(center: number, size: number, room: number, margin = MARGIN): number {
  const start = center - size / 2;
  return Math.max(margin, Math.min(start, room - margin - size)) - start;
}

interface Shown {
  app: DockApp;
  at: number;
  windows: AppWindow[];
  /** Grows with every look at the windows: the pictures are put in place again then. */
  look: number;
  /** Which way along the bar the card came from, when it changed from one app to the next. */
  from: -1 | 0 | 1;
}

/** When the windows of the app under the pointer show, and everything that ends it. */
export function useDockPreview({ native, blocked, gone, vertical }: { native: DockPreviewNative | undefined; blocked: boolean; gone: number; vertical: boolean }) {
  const [shown, setShownState] = useState<Shown | null>(null);
  // Timers and answers from Rust come between renders: they read what is true now from here.
  const now = useRef<Shown | null>(null);
  const setShown = useCallback((next: Shown | null) => {
    now.current = next;
    setShownState(next);
  }, []);
  const opening = useRef<number | undefined>(undefined);
  const closing = useRef<number | undefined>(undefined);
  /** Each question to Rust has a number: only the newest one's answer counts. */
  const asked = useRef(0);
  /** The app a question is under way for. */
  const asking = useRef<string | null>(null);
  const closingWindows = useRef(new Map<string, number>());
  /** A window was closed on the card, which grew smaller: the pointer didn't move away from it. */
  const shrunk = useRef(Number.NEGATIVE_INFINITY);

  const stop = useCallback(() => {
    window.clearTimeout(opening.current);
    window.clearTimeout(closing.current);
    asked.current++;
    asking.current = null;
  }, []);
  const close = useCallback(() => {
    stop();
    if (!now.current) return;
    setShown(null);
    native?.hide();
  }, [native, setShown, stop]);

  const look = useCallback(
    async (app: DockApp, at: number) => {
      if (!native) return;
      const mine = ++asked.current;
      asking.current = app.id;
      const answer = await native.windowsOf(app.id).catch(() => null);
      if (mine !== asked.current) return;
      asking.current = null;
      const moment = Date.now();
      const windows = (answer ?? []).filter((w) => (closingWindows.current.get(w.id) ?? 0) < moment);
      const before = now.current;
      if (!windows.length) {
        close();
        return;
      }
      const same = before?.app.id === app.id;
      // The other app's pictures go before its card does.
      if (before && !same) native.hide();
      setShown({ app, at, windows, look: (before?.look ?? 0) + 1, from: !before ? 0 : same ? before.from : at > before.at ? 1 : -1 });
    },
    [native, close, setShown],
  );

  const enter = useCallback(
    (app: DockApp, at: number) => {
      if (!native || blocked || !app.running) return;
      window.clearTimeout(opening.current);
      window.clearTimeout(closing.current);
      if (now.current?.app.id === app.id) return;
      opening.current = window.setTimeout(() => void look(app, at), now.current ? PREVIEW_SWITCH : PREVIEW_DELAY);
    },
    [native, blocked, look],
  );
  const leave = useCallback(() => {
    stop();
    if (now.current) closing.current = window.setTimeout(close, Date.now() - shrunk.current < 500 ? LINGER_SHRUNK : PREVIEW_LINGER);
  }, [stop, close]);

  // Something else opened (a menu, a card, the search, a drag), or the pointer left the dock.
  useEffect(() => {
    if (blocked) close();
  }, [blocked, close]);
  useEffect(() => close(), [gone, close]);
  // The dock's page goes: no timer and no picture stays.
  useEffect(() => close, [close]);

  const open = shown !== null;
  const appId = shown?.app.id;
  /** Whether this app's card is the open one now, even before React has drawn that: a picture
   * asked for after the card closed would stay behind it. */
  const isOpen = useCallback((id: string) => now.current?.app.id === id, []);
  useEffect(() => {
    if (!appId) return;
    /** Another look at the open card's windows, never in the way of one at the next app's. */
    const lookAgain = () => {
      const card = now.current;
      if (card && (asking.current === null || asking.current === card.app.id)) void look(card.app, card.at);
    };
    // One look at a time: a slow PC answers each before the next.
    const again = window.setInterval(() => asking.current === null && lookAgain(), REFRESH);
    const deaf = native?.onLost?.(lookAgain);
    // A press beside the card closes it at once: that press isn't meant for it.
    const beside = (event: Event) => {
      if (!(event.target as Element | null)?.closest?.(".nova-dock-preview")) close();
    };
    window.addEventListener("pointerdown", beside, true);
    return () => {
      window.clearInterval(again);
      deaf?.();
      window.removeEventListener("pointerdown", beside, true);
    };
  }, [appId, look, close, native]);

  const focus = (id: string) => {
    stop();
    setShown(null);
    // Rust takes the pictures away itself: a minimized window grows out of its own.
    native?.focus(id);
  };
  const closeWindow = (id: string) => {
    native?.close(id);
    closingWindows.current.set(id, Date.now() + CLOSING);
    shrunk.current = Date.now();
    const before = now.current;
    const left = before?.windows.filter((w) => w.id !== id) ?? [];
    if (before && left.length) setShown({ ...before, windows: left });
    else close();
  };

  const card: ReactNode =
    shown && native ? (
      <DockPreview key={shown.app.id} {...shown} native={native} vertical={vertical} onStay={() => window.clearTimeout(closing.current)} onLeave={leave} onFocus={focus} onClose={closeWindow} onGone={close} isOpen={isOpen} />
    ) : null;
  return { open, enter, leave, close, card };
}

/** An app's icon as the dock has it, or its first letter. */
function AppIcon({ app }: { app: DockApp }) {
  if (typeof app.icon === "string" && app.icon) return <img src={app.icon} alt="" draggable={false} />;
  return app.icon ? app.icon : <b>{app.name.trim().charAt(0).toUpperCase() || "?"}</b>;
}

interface DockPreviewProps extends Shown {
  native: Pick<DockPreviewNative, "show">;
  vertical: boolean;
  onStay: () => void;
  onLeave: () => void;
  onFocus: (id: string) => void;
  onClose: (id: string) => void;
  /** Rust took every picture away: the dock itself went (a fullscreen game). */
  onGone: () => void;
  /** Whether this app's card is still the open one. */
  isOpen: (appId: string) => boolean;
}

/**
 * The windows of an app over (beside) its icon: each a tile with its title, a × and a live
 * picture. The pictures aren't the page's: it draws an empty slot for each and tells Rust where
 * it is; Rust puts Windows' own live thumbnail there and answers where exactly. The card's pane
 * has a see-through hole at that place, so the picture shows whether Windows draws it over the
 * page or under it.
 */
export function DockPreview({ app, at, windows, look, from, native, vertical, onStay, onLeave, onFocus, onClose, onGone, isOpen }: DockPreviewProps) {
  const root = useRef<HTMLDivElement>(null);
  const appId = app.id;
  const [page, setPage] = useState(0);
  const turnedAt = useRef(Number.NEGATIVE_INFINITY);
  // How much of the window there is along the bar, and how far the card moves to stay inside it.
  const [room, setRoom] = useState(() => (vertical ? window.innerHeight : window.innerWidth));
  const [nudge, setNudge] = useState(0);
  // Where the pictures are, in the card's own px (none until Rust has put them there), and which
  // of them have fully appeared: only there the card is open. Earlier one would see what lies
  // behind it for a moment, through the picture that is still appearing.
  const [live, setLive] = useState<ReadonlyMap<string, Omit<PreviewSlot, "id">>>(new Map());
  const [appeared, setAppeared] = useState<ReadonlySet<string>>(new Set());
  const appearing = useRef<number | undefined>(undefined);
  const setPictures = useCallback((next: ReadonlyMap<string, Omit<PreviewSlot, "id">>) => {
    window.clearTimeout(appearing.current);
    setLive(next);
    setAppeared((before) => new Set([...before].filter((id) => next.has(id))));
    if (next.size) appearing.current = window.setTimeout(() => setAppeared(new Set(next.keys())), PICTURE_IN);
  }, []);
  useEffect(() => () => window.clearTimeout(appearing.current), []);
  // Grows when the bar moved or changed its length: the card went along, its pictures didn't.
  const [barMoves, setBarMoves] = useState(0);
  // Until the card has grown into place its slots are still moving.
  const [settled, setSettled] = useState(false);
  const told = useRef(0);
  const had = useRef(false);

  const slots = windows.map((w) => slotSize(w, vertical));
  const lengths = slots.map((slot) => (vertical ? TILE.head + slot.h : slot.w) + TILE.pad * 2);
  const more = vertical ? MORE.column : MORE.row;
  const pages = previewPages(lengths, room - 2 * (MARGIN + CARD_PAD), more);
  // All pages are as long as the longest: the card and its "+3" stay under the pointer.
  const longest = pages.length > 1 ? Math.max(...pages.map((on) => on.reduce((sum, index) => sum + (lengths[index] ?? 0) + TILE.gap, more))) + 2 * CARD_PAD : undefined;
  const shownPage = Math.min(page, pages.length - 1);
  const tiles = (pages[shownPage] ?? []).map((index) => ({ window: windows[index]!, slot: slots[index]! }));
  const others = windows.length - tiles.length;
  const turn = (by: number) => {
    if (pages.length < 2) return;
    // An answer still on its way is about the page before.
    told.current++;
    had.current = false;
    setPictures(new Map());
    setPage((shownPage + by + pages.length) % pages.length);
  };

  // Where the card belongs: around its icon, inside the window. From the bar's place and the
  // card's laid-out size: the card itself is still growing at first.
  const layout = tiles.map(({ window: w, slot }) => `${w.id}:${slot.w}x${slot.h}`).join("|");
  useLayoutEffect(() => {
    const card = root.current;
    const bar = card?.closest<HTMLElement>(".nova-dock");
    if (!card || !bar) return;
    const box = bar.getBoundingClientRect();
    const zoom = bar.offsetWidth > 0 && box.width > 0 ? box.width / bar.offsetWidth : 1;
    const space = (vertical ? window.innerHeight : window.innerWidth) / zoom;
    setRoom(space);
    setNudge(Math.round(nudgeInside((vertical ? box.top : box.left) / zoom + at, vertical ? card.offsetHeight : card.offsetWidth, space)));
  }, [layout, at, vertical, look, others, barMoves]);

  // Another song, a tray icon more, one app less: the bar gets longer or shorter while the card is open.
  useEffect(() => {
    const bar = root.current?.closest<HTMLElement>(".nova-dock");
    if (!bar) return;
    const place = () => {
      const r = bar.getBoundingClientRect();
      return [r.left, r.top, r.width, r.height, window.innerWidth, window.innerHeight].map(Math.round).join();
    };
    let last = place();
    const check = () => {
      const now = place();
      if (now === last) return;
      last = now;
      setBarMoves((n) => n + 1);
    };
    window.addEventListener("resize", check);
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(check);
    observer?.observe(bar);
    return () => {
      window.removeEventListener("resize", check);
      observer?.disconnect();
    };
  }, []);

  // Grown into place: after its animation, or a moment later should that never say so.
  useEffect(() => {
    const timer = window.setTimeout(() => setSettled(true), 320);
    return () => window.clearTimeout(timer);
  }, []);

  // The pictures go where the slots are, now and after every change. Each time all of them: what
  // Rust took away meanwhile (a fullscreen game hid the dock) comes back, or its hole closes.
  useEffect(() => {
    if (!settled) return;
    const frame = requestAnimationFrame(() => {
      const card = root.current;
      if (!card || !isOpen(appId)) return;
      const box = card.getBoundingClientRect();
      const zoom = card.offsetWidth > 0 && box.width > 0 ? box.width / card.offsetWidth : 1;
      const places = [...card.querySelectorAll<HTMLElement>("[data-shot]")].map((shot) => {
        const r = shot.getBoundingClientRect();
        return { id: shot.dataset.shot ?? "", x: r.left, y: r.top, w: r.width, h: r.height };
      });
      const mine = ++told.current;
      const placed = (answer: PreviewSlot[] | null) => {
        if (mine !== told.current || !root.current || !isOpen(appId)) return;
        if (had.current && !answer?.length) return onGone();
        had.current = Boolean(answer?.length);
        setPictures(new Map((answer ?? []).map((p) => [p.id, { x: (p.x - box.left) / zoom, y: (p.y - box.top) / zoom, w: p.w / zoom, h: p.h / zoom }])));
      };
      native.show(places, window.devicePixelRatio || 1).then(placed, () => placed(null));
    });
    return () => cancelAnimationFrame(frame);
  }, [settled, layout, nudge, look, barMoves, native, onGone, isOpen, appId, setPictures]);

  const holes = tiles.flatMap(({ window: w }) => (appeared.has(w.id) && live.get(w.id)) || []);
  return (
    <div
      ref={root}
      className="nova-dock-preview"
      role="dialog"
      aria-label={`Fenster von ${app.name}`}
      data-from={from === 0 ? undefined : from > 0 ? "start" : "end"}
      style={{ "--at": `${at}px`, [vertical ? "--nudge-y" : "--nudge-x"]: `${nudge}px`, [vertical ? "minHeight" : "minWidth"]: longest } as CSSProperties}
      onPointerEnter={onStay}
      onPointerLeave={onLeave}
      onAnimationEnd={(event) => event.target === event.currentTarget && setSettled(true)}
      onWheel={(event) => {
        // One page per notch or swipe (a touchpad sends many small steps).
        const delta = event.deltaY || event.deltaX;
        if (!delta || event.timeStamp - turnedAt.current < 260) return;
        turnedAt.current = event.timeStamp;
        turn(delta > 0 ? 1 : -1);
      }}
      onContextMenu={(event) => {
        // Not the bar's own menu.
        event.preventDefault();
        event.stopPropagation();
      }}
    >
      <span className="nova-dock-preview-pane" style={holes.length ? paneWithHoles(holes) : undefined} aria-hidden />
      {tiles.map(({ window: w, slot }) => (
        <div
          key={w.id}
          className="nova-dock-preview-tile"
          role="button"
          tabIndex={-1}
          aria-label={w.minimized ? `${w.title}, minimiert` : w.title}
          data-active={w.active || undefined}
          data-live={(appeared.has(w.id) && live.has(w.id)) || undefined}
          style={{ width: slot.w + TILE.pad * 2 }}
          onClick={() => onFocus(w.id)}
          // No scrolling with the pressed wheel.
          onMouseDown={(event) => event.button === 1 && event.preventDefault()}
          onAuxClick={(event) => event.button === 1 && onClose(w.id)}
        >
          <span className="nova-dock-preview-head">
            <span className="nova-dock-preview-icon" aria-hidden>
              <AppIcon app={app} />
            </span>
            <span className="nova-dock-preview-title">{w.title}</span>
            <button
              type="button"
              className="nova-dock-preview-x"
              aria-label={`${w.title} schließen`}
              tabIndex={-1}
              onClick={(event) => {
                event.stopPropagation();
                onClose(w.id);
              }}
            >
              <X size={13} strokeWidth={2.4} aria-hidden />
            </button>
          </span>
          <span className="nova-dock-preview-shot" data-shot={w.id} style={{ height: slot.h }}>
            <span className="nova-dock-preview-blank" aria-hidden>
              <AppIcon app={app} />
            </span>
          </span>
        </div>
      ))}
      {pages.length > 1 && (
        <button type="button" className="nova-dock-preview-more" aria-label={`Weitere Fenster zeigen (${others})`} tabIndex={-1} onClick={() => turn(1)}>
          +{others}
        </button>
      )}
    </div>
  );
}

/** The card's pane without what lies at these places: there one sees through it. */
function paneWithHoles(holes: readonly Omit<PreviewSlot, "id">[]): CSSProperties {
  // Half a pixel smaller than the picture: rounding never leaves a line of the desktop around it.
  const full = "linear-gradient(#000, #000)";
  return {
    maskImage: [...holes, null].map(() => full).join(", "),
    maskPosition: [...holes.map((h) => `${(h.x + 0.5).toFixed(2)}px ${(h.y + 0.5).toFixed(2)}px`), "0 0"].join(", "),
    maskSize: [...holes.map((h) => `${Math.max(0, h.w - 1).toFixed(2)}px ${Math.max(0, h.h - 1).toFixed(2)}px`), "100% 100%"].join(", "),
    maskRepeat: "no-repeat",
    maskComposite: "exclude",
  };
}
