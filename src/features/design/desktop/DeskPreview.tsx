import { ChevronsLeftRight, Maximize2 } from "lucide-react";
import { AnimatePresence, animate, motion, useMotionValue, useReducedMotionConfig, useTransform } from "motion/react";
import { type KeyboardEvent, type PointerEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { cn } from "@/lib/cn";
import { bestCut, type Cut, type Desk, type PlacedIcon } from "./cut";
import type { Pictures } from "./icons";

const EASE = [0.22, 1, 0.36, 1] as const;
/** Where the line between before and after comes to rest: both are to be seen. */
const REST = 46;
/** Further right than this there is too little of "after" to notice a change. */
const HIDDEN = 84;
/** Until the wallpaper is there, and on PCs without one. */
const NO_WALL = "radial-gradient(90% 80% at 80% 10%, #3f6ea8 0%, transparent 60%), linear-gradient(165deg, #23406b, #141d33 70%)";

export interface DeskPreviewProps {
  desk: Desk;
  wall: string | null;
  height: number;
  before: Pictures;
  /** What an icon looks like afterwards; one that isn't in here stays as it is. */
  after: Pictures;
  /** Whether shortcuts carry the little arrow, before and after. */
  arrows: { before: boolean; after: boolean };
  /** The icons the piece of desktop is chosen for. */
  counts: (icon: PlacedIcon) => boolean;
  /** Moves the line by itself: 100 shows only before, 0 only after. */
  sweep?: number | null;
  /** Changes with the style: then the line comes back when "after" is hardly to be seen. */
  turn?: string;
  /** Stays in view at the top while what is set below it scrolls. */
  sticky?: boolean;
  onLarge?: () => void;
}

/** A piece of the real desktop: as it is on the left, with NOVA's tiles on the right, and a line to drag between them. */
export function DeskPreview({ desk, wall, height, before, after, arrows, counts, sweep = null, turn, sticky = false, onLarge }: DeskPreviewProps) {
  const [width, setWidth] = useState(348);
  const stage = useRef<HTMLDivElement>(null);
  const at = useMotionValue(100);
  const clip = useTransform(at, (value) => `inset(0 0 0 ${value}%)`);
  const left = useTransform(at, (value) => `${value}%`);
  // At the very edge the grip stays whole, so it can be taken back.
  const grip = useTransform(at, (value) => `clamp(20px, ${value}%, calc(100% - 20px))`);
  const [shown, setShown] = useState(100);
  const calm = useReducedMotionConfig() ?? false;

  useEffect(() => {
    const element = stage.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const watcher = new ResizeObserver(([entry]) => entry && entry.contentRect.width > 0 && setWidth(entry.contentRect.width));
    watcher.observe(element);
    return () => watcher.disconnect();
  }, []);

  const go = useCallback(
    (to: number, seconds = 0.6) => {
      setShown(Math.round(to));
      if (calm) at.jump(to);
      else animate(at, to, { duration: seconds, ease: EASE });
    },
    [at, calm],
  );

  // The first look: the desktop as everybody knows it, then the glass comes in from the right.
  const ready = Object.keys(after).length > 0;
  const introduced = useRef(false);
  useEffect(() => {
    if (!ready || introduced.current) return;
    const timer = setTimeout(() => {
      introduced.current = true;
      go(REST, 1.2);
    }, 300);
    return () => clearTimeout(timer);
  }, [ready, go]);
  useEffect(() => {
    if (turn && introduced.current && at.get() > HIDDEN) go(REST, 0.8);
  }, [turn, at, go]);
  useEffect(() => {
    if (sweep !== null) go(sweep, 0.5);
  }, [sweep, go]);

  const { scale } = desk.screen;
  const cut = useMemo(() => bestCut(desk, width * scale, height * scale, counts), [desk, width, height, scale, counts]);
  const visible = useMemo(() => desk.items.filter((item) => item.x + desk.screen.icon > cut.x - 60 && item.x < cut.x + width * scale + 60 && item.y + desk.screen.icon > cut.y - 60 && item.y < cut.y + height * scale + 60), [desk, cut, width, height, scale]);

  const follow = (event: PointerEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    return Math.max(0, Math.min(100, ((event.clientX - box.left) / box.width) * 100));
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const to = event.key === "Home" ? 0 : event.key === "End" ? 100 : event.key === "ArrowLeft" || event.key === "ArrowDown" ? shown - 10 : event.key === "ArrowRight" || event.key === "ArrowUp" ? shown + 10 : null;
    if (to === null) return;
    event.preventDefault();
    go(Math.max(0, Math.min(100, to)), 0.25);
  };

  const layer = { desk, cut, wall, visible };
  return (
    <>
      <div
        ref={stage}
        role="group"
        aria-label="Vorschau auf deinem Desktop"
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          introduced.current = true;
          event.currentTarget.setPointerCapture?.(event.pointerId);
          go(follow(event), 0.18);
        }}
        onPointerMove={(event) => {
          if (!event.currentTarget.hasPointerCapture?.(event.pointerId)) return;
          const to = follow(event);
          at.jump(to);
          setShown(Math.round(to));
        }}
        className={cn("isolate cursor-ew-resize touch-pan-y overflow-hidden rounded-[18px] border border-white/10 bg-[#141d33] shadow-[0_24px_50px_-28px_rgb(0_0_0/0.9)] select-none", sticky ? "sticky -top-1 z-10" : "relative")}
        style={{ height }}
      >
        <Layer {...layer} pictures={before} plain={before} arrow={arrows.before} />
        <motion.div className="absolute inset-0" style={{ clipPath: clip }}>
          <Layer {...layer} pictures={after} plain={before} arrow={arrows.after} changing />
        </motion.div>
        <motion.div aria-hidden className="pointer-events-none absolute inset-y-0 w-[2px] -translate-x-1/2 bg-white/85 shadow-[0_0_14px_rgb(0_0_0/0.55)]" style={{ left }} />
        <motion.div
          role="slider"
          tabIndex={0}
          aria-label="Vorher und nachher vergleichen"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={shown}
          aria-valuetext={shown >= 100 ? "Nur vorher" : shown <= 0 ? "Nur nachher" : `${shown} % vorher, ${100 - shown} % nachher`}
          onKeyDown={onKeyDown}
          className="absolute top-1/2 grid size-8 -translate-x-1/2 -translate-y-1/2 place-items-center rounded-full border border-white/50 bg-black/45 text-white shadow-[0_4px_16px_rgb(0_0_0/0.45)] backdrop-blur-md"
          style={{ left: grip }}
        >
          <ChevronsLeftRight size={15} strokeWidth={2.2} aria-hidden />
        </motion.div>
      </div>
      <div className="flex items-center justify-between pt-1.5">
        <End label="Vorher" on={shown > 60} onClick={() => go(100)} />
        {onLarge && (
          <button type="button" onClick={onLarge} className="flex h-7 items-center gap-1.5 rounded-full px-2.5 text-[12px] font-medium text-fg-muted transition-colors hover:bg-white/[0.07] hover:text-fg">
            <Maximize2 size={12} aria-hidden />
            Groß ansehen
          </button>
        )}
        <End label="Nachher" on={shown < 40} onClick={() => go(0)} />
      </div>
    </>
  );
}

/** Shows only one side. */
function End({ label, on, onClick }: { label: string; on: boolean; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className={cn("h-7 rounded-full px-2.5 text-[12px] font-medium transition-colors hover:bg-white/[0.07] hover:text-fg", on ? "text-fg" : "text-fg-muted")}>
      {label}
    </button>
  );
}

interface LayerProps {
  desk: Desk;
  cut: Cut;
  wall: string | null;
  visible: readonly PlacedIcon[];
  pictures: Pictures;
  plain: Pictures;
  arrow: boolean;
  changing?: boolean;
}

/** One side of the preview: wallpaper, icons and their names, in their real size. */
function Layer({ desk, cut, wall, visible, pictures, plain, arrow, changing = false }: LayerProps) {
  const { width, height, icon, scale } = desk.screen;
  const px = (value: number) => value / scale;
  return (
    <div aria-hidden className="absolute inset-0" style={wall ? { backgroundImage: `url("${wall}")`, backgroundSize: `${px(width)}px ${px(height)}px`, backgroundPosition: `${-px(cut.x)}px ${-px(cut.y)}px` } : { backgroundImage: NO_WALL }}>
      {visible.map((item) => {
        const url = pictures[item.id] ?? plain[item.id];
        const [x, y, size] = [px(item.x - cut.x), px(item.y - cut.y), px(icon)];
        return (
          <div key={item.id} className="absolute" style={{ left: x, top: y, width: size }}>
            <div className="relative" style={{ height: size }}>
              {changing ? (
                <AnimatePresence initial={false}>
                  {url && (
                    <motion.img
                      key={url}
                      src={url}
                      alt=""
                      draggable={false}
                      className="absolute inset-0 size-full"
                      initial={{ opacity: 0, scale: 0.86 }}
                      animate={{ opacity: 1, scale: 1 }}
                      exit={{ opacity: 0 }}
                      transition={{ duration: 0.28, ease: EASE, delay: Math.max(0, Math.min(0.14, (x + y) / 4000)) }}
                    />
                  )}
                </AnimatePresence>
              ) : (
                url && <img src={url} alt="" draggable={false} className="absolute inset-0 size-full" />
              )}
              {arrow && (item.kind === "own" || item.kind === "shared") && <Arrow size={size / 3} />}
            </div>
            <span className="absolute left-1/2 line-clamp-2 w-[96px] -translate-x-1/2 pt-1 text-center text-[12px] leading-[1.25] break-words text-white [font-family:'Segoe_UI_Variable_Text','Segoe_UI',sans-serif] [text-shadow:0_1px_2px_rgb(0_0_0/0.95),0_0_3px_rgb(0_0_0/0.6)]">{item.name}</span>
          </div>
        );
      })}
    </div>
  );
}

/** The little arrow Windows puts on every shortcut. */
function Arrow({ size }: { size: number }) {
  return (
    <svg viewBox="0 0 16 16" width={size} height={size} className="absolute bottom-0 left-0">
      <rect x="0.5" y="0.5" width="15" height="15" rx="2.5" fill="#fdfdfd" stroke="#b9bdc6" />
      <path d="M4.4 12.2c0-3.6 1.6-5.4 4.6-5.6V4.1l3.8 3.7-3.8 3.7V9c-2-.1-3.4.9-4.6 3.2Z" fill="#1f6fd0" />
    </svg>
  );
}
