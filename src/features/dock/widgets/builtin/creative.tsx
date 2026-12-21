import { BookOpen, Brush, Check, ChevronLeft, ChevronRight, Copy, Eraser, Flame, Hand, Heart, Keyboard, Languages, Lock, LockOpen, Metronome, Minus, Omega, Palette, Pause, Piano, Play, Plus, RefreshCw, RotateCcw, Shuffle, Trash2, Undo2, X } from "lucide-react";
import { type CSSProperties, type PointerEvent as ReactPointerEvent, useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Btn, CardHead, Chips, Ring, TileBox } from "../kit";
import { copyText, todayKey, useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./creative.css";

// ---------------------------------------------------------------------------
// Shared: the keys a card hears while it has the keyboard, one quiet AudioContext, small sums
// ---------------------------------------------------------------------------

const MINUTE_TICK = 60_000;
const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
const mod = (value: number, by: number) => ((value % by) + by) % by;
const inField = (target: EventTarget | null) => Boolean((target as Element | null)?.closest?.("input, textarea, select, [contenteditable]"));

/** Keys for a card: heard on the window (never in a picture, never from a field), gone with the
 * card, which then gives the keyboard back. Returns what a press in the card calls to ask for it.
 * A card using the arrows itself is marked `data-arrows="off"`: else a chip clicked before would
 * take them too (lib/arrowKeys.ts), and one press would do both. */
function useCardKeys(preview: boolean, keyboard: (on: boolean) => void, onDown: (event: KeyboardEvent) => void, onUp?: (event: KeyboardEvent) => void): () => void {
  const handlers = useRef({ onDown, onUp });
  handlers.current = { onDown, onUp };
  useEffect(() => {
    if (preview) return;
    const down = (event: KeyboardEvent) => {
      if (!inField(event.target)) handlers.current.onDown(event);
    };
    const up = (event: KeyboardEvent) => {
      if (!inField(event.target)) handlers.current.onUp?.(event);
    };
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
      keyboard(false);
    };
  }, [preview, keyboard]);
  return useCallback(() => {
    if (!preview) keyboard(true);
  }, [preview, keyboard]);
}

/** A day key `days` later (or earlier). */
export function addDays(day: string, days: number): string {
  const [y, m, d] = day.split("-").map(Number);
  return todayKey(new Date(y ?? 2000, (m ?? 1) - 1, (d ?? 1) + days));
}

/** Days since 1970 (local): the same number all day. */
export const dayNumber = (at = new Date()) => Math.floor(Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()) / 86_400_000);

/** A small repeatable random (the same seed, the same row of numbers). */
export function seeded(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** The one AudioContext of the piano and the metronome: made on the first sound (a click),
 * resumed when needed, put to rest when nothing has played for a while. */
let sharedAudio: AudioContext | null = null;
let restTimer: ReturnType<typeof setTimeout> | null = null;

function audioContext(): AudioContext | null {
  if (typeof window === "undefined") return null;
  if (restTimer) {
    clearTimeout(restTimer);
    restTimer = null;
  }
  if (!sharedAudio) {
    const Context = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Context) return null;
    try {
      sharedAudio = new Context({ latencyHint: "interactive" });
    } catch {
      return null;
    }
  }
  if (sharedAudio.state !== "running") void sharedAudio.resume().catch(() => {});
  return sharedAudio;
}

function restLater(): void {
  if (restTimer) clearTimeout(restTimer);
  restTimer = setTimeout(() => {
    restTimer = null;
    if (sharedAudio && !metro.running && piano.voices.size === 0) void sharedAudio.suspend().catch(() => {});
  }, 30_000);
}

/** Holds a value where it is now (to fade from there). */
function hold(param: AudioParam, at: number): void {
  if (typeof param.cancelAndHoldAtTime === "function") param.cancelAndHoldAtTime(at);
  else {
    const value = param.value;
    param.cancelScheduledValues(at);
    param.setValueAtTime(value, at);
  }
}

// ---------------------------------------------------------------------------
// Skizzenblock: draw with the mouse, the tile shows the drawing
// ---------------------------------------------------------------------------

const SKETCH_W = 560;
const SKETCH_H = 350;
/** What a kept drawing may be at most (characters of its data URL). */
export const SKETCH_LIMIT = 50_000;
const UNDO_STEPS = 12;

export const INKS = [
  { color: "#272b33", name: "Graphit" },
  { color: "#e5484d", name: "Rot" },
  { color: "#f59e0b", name: "Orange" },
  { color: "#16a34a", name: "Grün" },
  { color: "#2563eb", name: "Blau" },
  { color: "#9333ea", name: "Lila" },
] as const;
export const BRUSHES = [
  { size: 4, name: "Fein", dot: 4 },
  { size: 10, name: "Mittel", dot: 8 },
  { size: 24, name: "Dick", dot: 13 },
] as const;

interface SketchConfig {
  ink: number;
  brush: number;
}
interface SketchData {
  image: string | null;
  at: number;
}
const SKETCH_START: SketchData = { image: null, at: 0 };

function pictureOf(canvas: HTMLCanvasElement, quality: number): string | null {
  try {
    const url = canvas.toDataURL("image/webp", quality);
    return url.startsWith("data:image/") ? url : null;
  } catch {
    return null;
  }
}

/** The drawing as a small picture to keep: WebP, made smaller until it fits `limit` characters.
 * Null if it can't be made small enough (then the last kept one stays). */
export function encodeSketch(canvas: HTMLCanvasElement, limit = SKETCH_LIMIT): string | null {
  let best = pictureOf(canvas, 0.7);
  if (best !== null && best.length <= limit) return best;
  for (const scale of [0.75, 0.55, 0.4]) {
    const small = document.createElement("canvas");
    small.width = Math.round(canvas.width * scale);
    small.height = Math.round(canvas.height * scale);
    const context = small.getContext?.("2d");
    if (!context) break;
    context.drawImage(canvas, 0, 0, small.width, small.height);
    for (const quality of [0.7, 0.5]) {
      const url = pictureOf(small, quality);
      if (url === null) continue;
      if (best === null || url.length < best.length) best = url;
      if (url.length <= limit) return url;
    }
  }
  return best !== null && best.length <= limit * 1.2 ? best : null;
}

const clockOf = (at: number) => new Date(at).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });

function SketchTile({ widget, preview, size }: DockWidgetProps<SketchConfig>) {
  const [data] = useWidgetData<SketchData>(widget.id, SKETCH_START, !preview);
  return (
    <TileBox className="nova-w-sketch">
      <span className="nova-w-sketch-thumb" data-size={size}>
        {data.image ? <img src={data.image} alt="" draggable={false} /> : <Brush size="1.25em" className="nova-w-sketch-blank" />}
      </span>
      {size === "l" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Skizze</b>
          <span className="nova-w-small">{data.image && data.at ? `um ${clockOf(data.at)}` : "leeres Blatt"}</span>
        </span>
      )}
    </TileBox>
  );
}

interface Point {
  x: number;
  y: number;
}

function SketchCard({ widget, config, setConfig, preview, keyboard }: DockWidgetProps<SketchConfig>) {
  const [data, setData] = useWidgetData<SketchData>(widget.id, SKETCH_START, !preview, 400);
  const [ink, setInk] = useState(() => clamp(Math.round(config.ink) || 0, 0, INKS.length - 1));
  const [brush, setBrush] = useState(() => clamp(Math.round(config.brush) || 0, 0, BRUSHES.length - 1));
  const [erasing, setErasing] = useState(false);
  const [undoable, setUndoable] = useState(0);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const nibRef = useRef<HTMLSpanElement>(null);
  const paint = useRef<CanvasRenderingContext2D | null>(null);
  const stroke = useRef<{ last: Point; mid: Point } | null>(null);
  const history = useRef<ImageData[]>([]);
  /** The picture the paper shows now (what came in, or what was kept from here). */
  const shown = useRef<string | null | undefined>(undefined);
  const inkColor = INKS[ink]?.color ?? INKS[0].color;
  const width = (BRUSHES[brush]?.size ?? 10) * (erasing ? 2.2 : 1);

  const keep = useCallback(() => {
    const canvas = canvasRef.current;
    if (!canvas || !paint.current) return;
    const image = encodeSketch(canvas);
    if (image === null) return;
    shown.current = image;
    setData({ image, at: Date.now() });
  }, [setData]);
  const keepRef = useRef(keep);
  keepRef.current = keep;

  useEffect(() => {
    paint.current = canvasRef.current?.getContext?.("2d") ?? null;
    // Closed mid-stroke (the pointer left the dock): what was drawn is kept.
    return () => {
      if (stroke.current) {
        stroke.current = null;
        keepRef.current();
      }
    };
  }, []);

  // What was kept comes in (the first time a moment later): onto the paper.
  useEffect(() => {
    const context = paint.current;
    if (!context || data.image === shown.current) return;
    shown.current = data.image;
    context.clearRect(0, 0, SKETCH_W, SKETCH_H);
    if (!data.image) return;
    const wanted = data.image;
    const picture = new Image();
    picture.onload = () => {
      // Meanwhile something else came (or was drawn and kept): that one stays.
      if (shown.current !== wanted) return;
      context.save();
      context.globalCompositeOperation = "source-over";
      context.drawImage(picture, 0, 0, SKETCH_W, SKETCH_H);
      context.restore();
    };
    picture.src = wanted;
  }, [data.image]);

  const snapshot = () => {
    const context = paint.current;
    if (!context) return;
    try {
      history.current = [...history.current.slice(-(UNDO_STEPS - 1)), context.getImageData(0, 0, SKETCH_W, SKETCH_H)];
      setUndoable(history.current.length);
    } catch {
      // A paper that can't be read back: no undo for this stroke.
    }
  };
  const undo = () => {
    const context = paint.current;
    const last = history.current.pop();
    setUndoable(history.current.length);
    if (!context || !last) return;
    context.putImageData(last, 0, 0);
    keep();
  };
  const clear = () => {
    const context = paint.current;
    if (!context) return;
    snapshot();
    context.clearRect(0, 0, SKETCH_W, SKETCH_H);
    shown.current = null;
    setData({ image: null, at: Date.now() });
  };
  const takeKeys = useCardKeys(preview, keyboard, (event) => {
    if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "z") {
      event.preventDefault();
      undo();
    }
  });

  const pointAt = (event: { clientX: number; clientY: number }): Point => {
    const box = canvasRef.current?.getBoundingClientRect();
    if (!box || !box.width || !box.height) return { x: 0, y: 0 };
    return { x: ((event.clientX - box.left) / box.width) * SKETCH_W, y: ((event.clientY - box.top) / box.height) * SKETCH_H };
  };
  const moveNib = (event: { clientX: number; clientY: number }) => {
    const nib = nibRef.current;
    const box = canvasRef.current?.getBoundingClientRect();
    if (nib && box) nib.style.transform = `translate(${(event.clientX - box.left).toFixed(1)}px, ${(event.clientY - box.top).toFixed(1)}px)`;
  };
  const begin = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    takeKeys();
    const context = paint.current;
    if (!context || (event.pointerType === "mouse" && event.button !== 0)) return;
    event.preventDefault();
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // Drawing goes on without capture.
    }
    snapshot();
    context.globalCompositeOperation = erasing ? "destination-out" : "source-over";
    context.strokeStyle = inkColor;
    context.fillStyle = inkColor;
    context.lineWidth = width;
    context.lineCap = "round";
    context.lineJoin = "round";
    const point = pointAt(event);
    context.beginPath();
    context.arc(point.x, point.y, width / 2, 0, Math.PI * 2);
    context.fill();
    stroke.current = { last: point, mid: point };
  };
  const extend = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    moveNib(event);
    const context = paint.current;
    const now = stroke.current;
    if (!context || !now) return;
    // Every point the mouse passed (not only the ones a frame shows): smooth, round curves.
    const native = event.nativeEvent;
    const passed = typeof native.getCoalescedEvents === "function" ? native.getCoalescedEvents() : [];
    for (const step of passed.length ? passed : [native]) {
      const point = pointAt(step);
      if (Math.hypot(point.x - now.last.x, point.y - now.last.y) < 1.2) continue;
      const mid = { x: (now.last.x + point.x) / 2, y: (now.last.y + point.y) / 2 };
      context.beginPath();
      context.moveTo(now.mid.x, now.mid.y);
      context.quadraticCurveTo(now.last.x, now.last.y, mid.x, mid.y);
      context.stroke();
      now.last = point;
      now.mid = mid;
    }
  };
  const end = () => {
    const now = stroke.current;
    if (!now) return;
    stroke.current = null;
    const context = paint.current;
    if (context) {
      context.beginPath();
      context.moveTo(now.mid.x, now.mid.y);
      context.lineTo(now.last.x, now.last.y);
      context.stroke();
      context.globalCompositeOperation = "source-over";
    }
    keep();
  };
  const pickInk = (index: number) => {
    setInk(index);
    setErasing(false);
    setConfig({ ink: index });
  };
  const pickBrush = (index: number) => {
    setBrush(index);
    setConfig({ brush: index });
  };
  // The nib's size on screen: the brush in the paper's own pixels, scaled to how it is drawn.
  const nibSize = `calc(${width.toFixed(1)} / ${SKETCH_W} * 100cqw)`;

  return (
    <div className="nova-w-card nova-w-sketch-card" onPointerDown={takeKeys}>
      <CardHead icon={Brush} title="Skizzenblock">
        <button type="button" className="nova-w-icon-btn" aria-label="Rückgängig" title="Rückgängig (Strg+Z)" disabled={!undoable} onClick={undo}>
          <Undo2 size={13} />
        </button>
        <button type="button" className="nova-w-icon-btn" aria-label="Blatt leeren" title="Blatt leeren" disabled={!data.image && !undoable} onClick={clear}>
          <Trash2 size={13} />
        </button>
      </CardHead>
      <div className="nova-w-sketch-paper" data-erasing={erasing || undefined}>
        <canvas ref={canvasRef} width={SKETCH_W} height={SKETCH_H} aria-label="Zeichenfläche" onPointerDown={begin} onPointerMove={extend} onPointerUp={end} onPointerCancel={end} onLostPointerCapture={end} />
        <span ref={nibRef} className="nova-w-sketch-nib" style={{ "--nib": nibSize, "--ink": erasing ? "transparent" : inkColor } as CSSProperties} aria-hidden />
      </div>
      <div className="nova-w-sketch-tools">
        <span className="nova-w-sketch-inks" role="radiogroup" aria-label="Farbe">
          {INKS.map((item, i) => (
            <button key={item.color} type="button" role="radio" className="nova-w-sketch-ink" aria-checked={!erasing && i === ink} aria-label={item.name} title={item.name} style={{ "--ink": item.color } as CSSProperties} onClick={() => pickInk(i)} />
          ))}
        </span>
        <span className="nova-w-sketch-sep" aria-hidden />
        <span className="nova-w-sketch-sizes" role="radiogroup" aria-label="Pinsel">
          {BRUSHES.map((item, i) => (
            <button key={item.name} type="button" role="radio" className="nova-w-sketch-size" aria-checked={i === brush} aria-label={item.name} title={item.name} style={{ "--dot": `${item.dot}px`, "--ink": erasing ? "rgb(255 255 255 / 0.85)" : inkColor } as CSSProperties} onClick={() => pickBrush(i)}>
              <i />
            </button>
          ))}
        </span>
        <button type="button" className="nova-w-sketch-eraser" aria-pressed={erasing} aria-label="Radierer" title="Radierer" onClick={() => setErasing((on) => !on)}>
          <Eraser size={15} />
        </button>
      </div>
      <p className="nova-w-foot">{data.image ? "Speichert sich selbst · Strg+Z macht rückgängig" : "Zeichne los – die Kachel zeigt dein Bild."}</p>
    </div>
  );
}

export const sketchWidget = defineWidget<SketchConfig>({
  kind: "sketch",
  name: "Skizzenblock",
  description: "Ein kleiner Block zum Kritzeln – die Kachel zeigt deine Zeichnung.",
  category: "creative",
  icon: Brush,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { ink: 0, brush: 1 },
  keywords: "zeichnen malen kritzeln skizze notiz bild stift",
  cardWidth: 304,
  Tile: SketchTile,
  Card: SketchCard,
});

// ---------------------------------------------------------------------------
// Farbpaletten: five colours that go together
// ---------------------------------------------------------------------------

export type Harmony = "analog" | "complement" | "triad" | "split" | "pastel" | "neon" | "mono";
/** Each harmony: the five hues (around a base), their saturation and lightness. */
export const HARMONIES: Record<Harmony, { label: string; hues: readonly number[]; s: readonly number[]; l: readonly number[] }> = {
  analog: { label: "Analog", hues: [-40, -20, 0, 20, 40], s: [58, 66, 72, 66, 58], l: [30, 43, 55, 67, 79] },
  complement: { label: "Komplementär", hues: [0, 0, 0, 180, 180], s: [62, 70, 38, 72, 58], l: [26, 48, 88, 54, 74] },
  triad: { label: "Triade", hues: [0, 120, 240, 0, 240], s: [68, 62, 62, 30, 34], l: [54, 52, 56, 91, 17] },
  split: { label: "Split", hues: [0, 150, 210, 0, 0], s: [70, 64, 64, 34, 46], l: [52, 54, 50, 90, 22] },
  pastel: { label: "Pastell", hues: [0, 52, 110, 190, 275], s: [78, 72, 58, 64, 70], l: [84, 82, 81, 83, 86] },
  neon: { label: "Neon", hues: [0, 55, 140, 195, 290], s: [100, 100, 96, 100, 100], l: [60, 54, 50, 54, 62] },
  mono: { label: "Mono", hues: [0, 0, 0, 0, 0], s: [42, 52, 60, 56, 40], l: [14, 30, 48, 67, 87] },
};
const HARMONY_IDS = Object.keys(HARMONIES) as Harmony[];
const wrapHue = (hue: number) => mod(Math.round(hue), 360);

/** The five hues of a harmony around `base`. */
export function harmonyHues(harmony: Harmony, base: number): number[] {
  return HARMONIES[harmony].hues.map((offset) => wrapHue(base + offset));
}

/** hsl (0–360, 0–100, 0–100) → "#rrggbb". */
export function hslHex(h: number, s: number, l: number): string {
  const sat = clamp(s, 0, 100) / 100;
  const light = clamp(l, 0, 100) / 100;
  const hue = mod(h, 360);
  const a = sat * Math.min(light, 1 - light);
  const part = (n: number) => {
    const k = (n + hue / 30) % 12;
    return light - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
  };
  const hex = (x: number) =>
    Math.round(clamp(x, 0, 1) * 255)
      .toString(16)
      .padStart(2, "0");
  return `#${hex(part(0))}${hex(part(8))}${hex(part(4))}`;
}

/** "#rrggbb" → hue, saturation, lightness. */
export function hexHsl(hex: string): { h: number; s: number; l: number } {
  const value = hex.replace("#", "");
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(value.slice(i, i + 2), 16) / 255) as [number, number, number];
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  const d = max - min;
  let h = 0;
  if (d) {
    if (max === r) h = ((g - b) / d) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h = mod(h * 60, 360);
  }
  const s = d === 0 ? 0 : d / (1 - Math.abs(2 * l - 1));
  return { h, s: s * 100, l: l * 100 };
}

/** Dark or light text on a colour (by its luminance). */
export function inkOn(hex: string): string {
  const value = hex.replace("#", "");
  const [r, g, b] = [0, 2, 4].map((i) => {
    const c = parseInt(value.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.24 ? "#14161c" : "#ffffff";
}

/** A palette of a harmony around `base`, each colour a touch different (`random`). */
export function makePalette(harmony: Harmony, base: number, random: () => number = Math.random): string[] {
  const recipe = HARMONIES[harmony];
  const jitter = (spread: number) => (random() * 2 - 1) * spread;
  return recipe.hues.map((offset, i) => hslHex(wrapHue(base + offset + jitter(6)), clamp((recipe.s[i] ?? 60) + jitter(6), 0, 100), clamp((recipe.l[i] ?? 50) + jitter(4), 5, 95)));
}

/** The next palette: held colours stay, the others are new – around the first held colour (so
 * they still go with it), else around a hue of chance. */
export function nextPalette(colors: readonly string[], locked: readonly boolean[], harmony: Harmony, random: () => number = Math.random): string[] {
  const anchor = locked.findIndex((on, i) => on && Boolean(colors[i]));
  const base = anchor >= 0 ? hexHsl(colors[anchor]!).h - (HARMONIES[harmony].hues[anchor] ?? 0) : random() * 360;
  return makePalette(harmony, base, random).map((color, i) => (locked[i] && colors[i] ? colors[i]! : color));
}

type PaletteMode = Harmony | "random";
interface PaletteData {
  colors: string[];
  locked: boolean[];
  /** The harmony the colours came from; `mode` what the next ones come from ("random": any). */
  harmony: Harmony;
  mode: PaletteMode;
  favs: string[][];
  back: string[][];
}
const PALETTE_START: PaletteData = { colors: makePalette("analog", 205, seeded(7)), locked: [false, false, false, false, false], harmony: "analog", mode: "random", favs: [], back: [] };
const sameColors = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((c, i) => c === b[i]);

function PaletteTile({ widget, preview }: DockWidgetProps) {
  const [data] = useWidgetData<PaletteData>(widget.id, PALETTE_START, !preview);
  return (
    <TileBox className="nova-w-palette">
      {data.colors.slice(0, 5).map((color, i) => (
        <i key={i} style={{ backgroundColor: color }} />
      ))}
    </TileBox>
  );
}

function PaletteCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useWidgetData<PaletteData>(widget.id, PALETTE_START, !preview);
  const [copied, setCopied] = useState<number | "all" | null>(null);
  const copiedTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => void (copiedTimer.current && clearTimeout(copiedTimer.current)), []);
  const shuffle = () =>
    setData((now) => {
      const harmony = now.mode === "random" ? HARMONY_IDS[Math.floor(Math.random() * HARMONY_IDS.length)]! : now.mode;
      return { ...now, harmony, colors: nextPalette(now.colors, now.locked, harmony), back: [now.colors, ...now.back].slice(0, 8) };
    });
  const goBack = () => setData((now) => (now.back[0] ? { ...now, colors: now.back[0], back: now.back.slice(1) } : now));
  const takeKeys = useCardKeys(preview, keyboard, (event) => {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    if (event.code === "Space" || event.key === " ") {
      event.preventDefault();
      shuffle();
    } else if (event.key === "Backspace") {
      event.preventDefault();
      goBack();
    }
  });
  const copy = async (text: string, which: number | "all") => {
    if (!(await copyText(text, preview ? undefined : keyboard))) return;
    setCopied(which);
    if (copiedTimer.current) clearTimeout(copiedTimer.current);
    copiedTimer.current = setTimeout(() => setCopied(null), 1300);
  };
  const isFav = data.favs.some((fav) => sameColors(fav, data.colors));
  const toggleFav = () => setData((now) => ({ ...now, favs: now.favs.some((fav) => sameColors(fav, now.colors)) ? now.favs.filter((fav) => !sameColors(fav, now.colors)) : [now.colors, ...now.favs].slice(0, 8) }));
  const lockAt = (index: number) => setData((now) => ({ ...now, locked: now.colors.map((_, i) => (i === index ? !now.locked[i] : Boolean(now.locked[i]))) }));
  return (
    <div className="nova-w-card nova-w-palette-card" onPointerDown={takeKeys}>
      <CardHead icon={Palette} title="Farbpaletten">
        <span className="nova-w-palette-kind">{HARMONIES[data.harmony]?.label}</span>
        <button type="button" className="nova-w-icon-btn" aria-label="Alle Farben kopieren" title="Alle kopieren" onClick={() => void copy(data.colors.join(", "), "all")}>
          {copied === "all" ? <Check size={13} /> : <Copy size={13} />}
        </button>
      </CardHead>
      <div className="nova-w-palette-strip">
        {data.colors.map((color, i) => {
          const locked = Boolean(data.locked[i]);
          return (
            <div key={i} className="nova-w-palette-swatch" style={{ backgroundColor: color, color: inkOn(color) }} data-locked={locked || undefined}>
              <button type="button" className="nova-w-palette-copy" aria-label={`${color} kopieren`} title="Klick kopiert" onClick={() => void copy(color, i)}>
                <span>{copied === i ? "Kopiert!" : color.slice(1).toUpperCase()}</span>
              </button>
              <button type="button" className="nova-w-palette-lock" aria-pressed={locked} aria-label={locked ? `${color} lösen` : `${color} festhalten`} title={locked ? "Lösen" : "Festhalten"} onClick={() => lockAt(i)}>
                {locked ? <Lock size={12} strokeWidth={2.4} /> : <LockOpen size={12} strokeWidth={2.4} />}
              </button>
            </div>
          );
        })}
      </div>
      <Chips<PaletteMode> label="Harmonie" value={data.mode} options={[{ value: "random", label: "Zufall" }, ...HARMONY_IDS.map((value) => ({ value, label: HARMONIES[value].label }))]} onChange={(mode) => setData((now) => ({ ...now, mode }))} />
      <div className="nova-w-row nova-w-palette-actions">
        <Btn round label="Vorige Palette" disabled={!data.back.length} onClick={goBack}>
          <Undo2 size={15} />
        </Btn>
        <Btn tone="primary" onClick={shuffle}>
          <Shuffle size={15} /> Neue Palette
        </Btn>
        <Btn round label={isFav ? "Aus den Favoriten" : "Zu den Favoriten"} onClick={toggleFav}>
          <Heart size={15} fill={isFav ? "currentColor" : "none"} className={isFav ? "nova-w-palette-heart" : undefined} />
        </Btn>
      </div>
      {data.favs.length > 0 ? (
        <div className="nova-w-palette-favs" aria-label="Favoriten">
          {data.favs.map((fav) => (
            <span key={fav.join()} className="nova-w-palette-fav">
              <button type="button" aria-label="Palette laden" title="Laden" onClick={() => setData((now) => ({ ...now, colors: [...fav], locked: fav.map(() => false), back: [now.colors, ...now.back].slice(0, 8) }))}>
                {fav.map((color, i) => (
                  <i key={i} style={{ backgroundColor: color }} />
                ))}
              </button>
              <button type="button" className="nova-w-palette-fav-x" aria-label="Favorit entfernen" onClick={() => setData((now) => ({ ...now, favs: now.favs.filter((f) => !sameColors(f, fav)) }))}>
                <X size={9} strokeWidth={3} />
              </button>
            </span>
          ))}
        </div>
      ) : (
        <p className="nova-w-foot">Leertaste: neue Palette · Schloss hält eine Farbe fest · Klick kopiert.</p>
      )}
    </div>
  );
}

export const paletteWidget = defineWidget<Record<string, unknown>>({
  kind: "palette",
  name: "Farbpaletten",
  description: "Fünf Farben, die zusammenpassen – analog, komplementär, Pastell, Neon und mehr. Klick kopiert.",
  category: "creative",
  icon: Palette,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "farben palette design harmonie hex generator inspiration",
  cardWidth: 310,
  Tile: PaletteTile,
  Card: PaletteCard,
});

// ---------------------------------------------------------------------------
// Klavier: two octaves, a warm little synth, the computer's keys
// ---------------------------------------------------------------------------

export type PianoSound = "piano" | "bell" | "synth";
const PIANO_SOUNDS: Record<PianoSound, string> = { piano: "Piano", bell: "Glocke", synth: "Synth" };
const NOTE_NAMES = ["C", "Cis", "D", "Dis", "E", "F", "Fis", "G", "Gis", "A", "B", "H"] as const;

export const noteFrequency = (midi: number) => 440 * 2 ** ((midi - 69) / 12);
/** German note names: "A4", "Fis5", "B4" (B flat), "H4". */
export const noteName = (midi: number) => `${NOTE_NAMES[mod(midi, 12)]}${Math.floor(midi / 12) - 1}`;

/** The computer's keys (where they are, `code`) and the semitone each plays above the lowest C.
 * Labels as on a German keyboard (QWERTZ: the key labelled Z is "KeyY"). */
export const PIANO_KEYS: readonly { code: string; label: string; step: number }[] = [
  { code: "KeyA", label: "A", step: 0 },
  { code: "KeyW", label: "W", step: 1 },
  { code: "KeyS", label: "S", step: 2 },
  { code: "KeyE", label: "E", step: 3 },
  { code: "KeyD", label: "D", step: 4 },
  { code: "KeyF", label: "F", step: 5 },
  { code: "KeyT", label: "T", step: 6 },
  { code: "KeyG", label: "G", step: 7 },
  { code: "KeyY", label: "Z", step: 8 },
  { code: "KeyH", label: "H", step: 9 },
  { code: "KeyU", label: "U", step: 10 },
  { code: "KeyJ", label: "J", step: 11 },
  { code: "KeyK", label: "K", step: 12 },
  { code: "KeyO", label: "O", step: 13 },
  { code: "KeyL", label: "L", step: 14 },
  { code: "KeyP", label: "P", step: 15 },
  { code: "Semicolon", label: "Ö", step: 16 },
  { code: "Quote", label: "Ä", step: 17 },
  { code: "BracketRight", label: "+", step: 18 },
  { code: "Backslash", label: "#", step: 19 },
];
const STEP_BY_CODE = new Map(PIANO_KEYS.map((k) => [k.code, k.step]));
const STEP_BY_LABEL = new Map(PIANO_KEYS.map((k) => [k.label.toLowerCase(), k.step]));
const LABEL_BY_STEP = new Map(PIANO_KEYS.map((k) => [k.step, k.label]));

/** The semitone a key plays (by its place; by its letter only when the place isn't known). */
export function pianoStep(code: string, key: string): number | null {
  if (code && code !== "Unidentified") return STEP_BY_CODE.get(code) ?? null;
  return STEP_BY_LABEL.get(key.toLowerCase()) ?? null;
}

const WHITE_STEPS = [0, 2, 4, 5, 7, 9, 11];
/** Two octaves and the C on top. */
const PIANO_LAYOUT = Array.from({ length: 25 }, (_, step) => ({ step, white: WHITE_STEPS.includes(step % 12) }));
const PIANO_WHITES = PIANO_LAYOUT.filter((k) => k.white);
const PIANO_BLACKS = PIANO_LAYOUT.filter((k) => !k.white).map((k) => ({ step: k.step, at: PIANO_WHITES.filter((w) => w.step < k.step).length / PIANO_WHITES.length }));

interface Voice {
  release: () => void;
}

let pianoBusOf: { context: AudioContext; input: GainNode } | null = null;
/** A small room around the piano: a touch of warmth, a soft top, some reverb, a gentle limiter. */
function pianoBus(context: AudioContext): GainNode {
  if (pianoBusOf?.context === context) return pianoBusOf.input;
  const input = context.createGain();
  input.gain.value = 0.7;
  const warm = context.createBiquadFilter();
  warm.type = "lowshelf";
  warm.frequency.value = 220;
  warm.gain.value = 3;
  const soft = context.createBiquadFilter();
  soft.type = "highshelf";
  soft.frequency.value = 5200;
  soft.gain.value = -4;
  const limit = context.createDynamicsCompressor();
  limit.threshold.value = -16;
  limit.knee.value = 10;
  limit.ratio.value = 4;
  limit.attack.value = 0.004;
  limit.release.value = 0.25;
  const room = context.createConvolver();
  room.buffer = roomImpulse(context, 1.8);
  const wet = context.createGain();
  wet.gain.value = 0.22;
  input.connect(warm).connect(soft).connect(limit);
  soft.connect(room).connect(wet).connect(limit);
  limit.connect(context.destination);
  pianoBusOf = { context, input };
  return input;
}

function roomImpulse(context: BaseAudioContext, seconds: number): AudioBuffer {
  const length = Math.floor(context.sampleRate * seconds);
  const buffer = context.createBuffer(2, length, context.sampleRate);
  const fadeIn = context.sampleRate * 0.006;
  for (let channel = 0; channel < 2; channel++) {
    const data = buffer.getChannelData(channel);
    for (let i = 0; i < length; i++) data[i] = (Math.random() * 2 - 1) * (1 - i / length) ** 3.4 * Math.min(1, i / fadeIn);
  }
  return buffer;
}

/** A bell's partials: ratio to the note, level, how long it rings (s). */
const BELL_PARTIALS = [
  [1, 0.6, 2.4],
  [2, 0.25, 1.4],
  [2.76, 0.22, 1],
  [4.07, 0.1, 0.6],
  [5.4, 0.07, 0.4],
] as const;

function playVoice(context: AudioContext, midi: number, sound: PianoSound): Voice {
  const frequency = noteFrequency(midi);
  const at = context.currentTime + 0.004;
  const amp = context.createGain();
  amp.gain.setValueAtTime(0, at);
  amp.connect(pianoBus(context));
  const sources: OscillatorNode[] = [];
  const tone = (type: OscillatorType, freq: number, level: number, into: AudioNode, detune = 0) => {
    const osc = context.createOscillator();
    osc.type = type;
    osc.frequency.value = freq;
    osc.detune.value = detune;
    const gain = context.createGain();
    gain.gain.value = level;
    osc.connect(gain).connect(into);
    osc.start(at);
    sources.push(osc);
    return gain;
  };
  // High notes a little softer, low ones a little fuller.
  const loud = clamp((262 / frequency) ** 0.22, 0.55, 1.15);
  let fade = 0.1;
  let life = 30;
  if (sound === "piano") {
    const felt = context.createBiquadFilter();
    felt.type = "lowpass";
    felt.Q.value = 0.5;
    felt.frequency.setValueAtTime(Math.min(14_000, frequency * 10), at);
    felt.frequency.setTargetAtTime(Math.min(7000, frequency * 2.4), at + 0.01, 0.45);
    felt.connect(amp);
    tone("triangle", frequency, 0.8, felt);
    tone("sine", frequency * 2, 0.2, felt, 3);
    tone("sawtooth", frequency, 0.06, felt, -4);
    const peak = 0.34 * loud;
    const ring = clamp(1.7 * Math.sqrt(262 / frequency), 0.4, 2.8);
    amp.gain.linearRampToValueAtTime(peak, at + 0.005);
    amp.gain.setTargetAtTime(peak * 0.42, at + 0.005, 0.1);
    amp.gain.setTargetAtTime(0, at + 0.25, ring);
    fade = 0.12;
    life = 0.25 + ring * 6;
  } else if (sound === "bell") {
    amp.gain.linearRampToValueAtTime(0.26 * loud, at + 0.003);
    const length = clamp(Math.sqrt(440 / frequency), 0.5, 1.6);
    for (const [ratio, level, rings] of BELL_PARTIALS) {
      if (frequency * ratio > 15_000) continue;
      const partial = tone("sine", frequency * ratio, level, amp);
      partial.gain.setValueAtTime(level, at);
      partial.gain.setTargetAtTime(0, at + 0.003, rings * length);
    }
    fade = 0.45;
    life = 2.4 * length * 5;
  } else {
    const filter = context.createBiquadFilter();
    filter.type = "lowpass";
    filter.Q.value = 4.5;
    filter.frequency.setValueAtTime(Math.min(9000, frequency * 8), at);
    filter.frequency.setTargetAtTime(Math.min(5000, frequency * 2.8), at + 0.01, 0.22);
    filter.connect(amp);
    tone("sawtooth", frequency, 0.36, filter, -7);
    tone("sawtooth", frequency, 0.36, filter, 7);
    tone("square", frequency / 2, 0.14, filter);
    amp.gain.linearRampToValueAtTime(0.2 * loud, at + 0.014);
    amp.gain.setTargetAtTime(0.13 * loud, at + 0.014, 0.16);
    fade = 0.13;
  }
  const stopAt = (when: number) => {
    for (const osc of sources) {
      try {
        osc.stop(when);
      } catch {
        // Already stopped.
      }
    }
  };
  stopAt(at + life);
  sources[0]?.addEventListener("ended", () => amp.disconnect());
  let released = false;
  return {
    release: () => {
      if (released) return;
      released = true;
      const now = context.currentTime;
      hold(amp.gain, now);
      amp.gain.setTargetAtTime(0, now, fade);
      stopAt(now + fade * 8);
    },
  };
}

/** The keys held now (the card and the tile both show them) and what sounds for each. */
const piano = { voices: new Map<number, Voice>(), down: new Set<number>(), version: 0, listeners: new Set<() => void>() };
const pianoChanged = () => {
  piano.version++;
  piano.listeners.forEach((listener) => listener());
};
const onPiano = (listener: () => void) => {
  piano.listeners.add(listener);
  return () => piano.listeners.delete(listener);
};

function pressNote(midi: number, sound: PianoSound): void {
  piano.voices.get(midi)?.release();
  piano.voices.delete(midi);
  const context = audioContext();
  if (context) {
    try {
      piano.voices.set(midi, playVoice(context, midi, sound));
    } catch {
      // No sound here: the key still lights up.
    }
  }
  piano.down.add(midi);
  pianoChanged();
}

function releaseNote(midi: number): void {
  piano.voices.get(midi)?.release();
  piano.voices.delete(midi);
  if (piano.down.delete(midi)) pianoChanged();
  if (piano.voices.size === 0) restLater();
}

function releaseAllNotes(): void {
  for (const midi of [...piano.down]) releaseNote(midi);
}

interface PianoConfig {
  sound: PianoSound;
  /** The octave of the lowest C (4: C4 to C6). */
  octave: number;
}

const GLYPH_BLACKS = [
  { step: 1, at: 1 },
  { step: 3, at: 2 },
  { step: 6, at: 4 },
  { step: 8, at: 5 },
  { step: 10, at: 6 },
];

function PianoTile({ size, config }: DockWidgetProps<PianoConfig>) {
  useSyncExternalStore(onPiano, () => piano.version);
  const lit = new Set([...piano.down].map((midi) => mod(midi, 12)));
  const top = piano.down.size ? Math.max(...piano.down) : null;
  return (
    <TileBox className="nova-w-piano">
      <span className="nova-w-piano-glyph" aria-hidden>
        <span className="nova-w-piano-glyph-keys">
          {WHITE_STEPS.map((step) => (
            <i key={step} data-on={lit.has(step) || undefined} />
          ))}
          {GLYPH_BLACKS.map(({ step, at }) => (
            <b key={step} data-on={lit.has(step) || undefined} style={{ left: `${((at / 7) * 100).toFixed(2)}%` }} />
          ))}
        </span>
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Klavier</b>
          <span className="nova-w-small">{top !== null ? noteName(top) : (PIANO_SOUNDS[config.sound] ?? "Piano")}</span>
        </span>
      )}
    </TileBox>
  );
}

function PianoCard({ config, setConfig, preview, keyboard }: DockWidgetProps<PianoConfig>) {
  useSyncExternalStore(onPiano, () => piano.version);
  const [sound, setSound] = useState<PianoSound>(() => (config.sound in PIANO_SOUNDS ? config.sound : "piano"));
  const [octave, setOctave] = useState(() => clamp(Math.round(config.octave) || 4, 2, 5));
  // A picture plays nothing: its keys light up on their own.
  const [pictureDown, setPictureDown] = useState<ReadonlySet<number>>(() => new Set());
  const [last, setLast] = useState<number | null>(null);
  const base = (octave + 1) * 12;
  const held = preview ? pictureDown : piano.down;
  const pointers = useRef(new Map<number, number>());
  const keysHeld = useRef(new Map<string, number>());

  const down = (midi: number) => {
    setLast(midi);
    if (preview) setPictureDown((now) => new Set(now).add(midi));
    else pressNote(midi, sound);
  };
  const up = (midi: number) => {
    if (preview)
      setPictureDown((now) => {
        const next = new Set(now);
        next.delete(midi);
        return next;
      });
    else releaseNote(midi);
  };
  const shiftOctave = (by: number) => {
    const next = clamp(octave + by, 2, 5);
    setOctave(next);
    setConfig({ octave: next });
  };
  const takeKeys = useCardKeys(
    preview,
    keyboard,
    (event) => {
      if (event.ctrlKey || event.altKey || event.metaKey) return;
      if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault();
        shiftOctave(event.key === "ArrowLeft" ? -1 : 1);
        return;
      }
      const step = pianoStep(event.code, event.key);
      if (step === null) return;
      event.preventDefault();
      const id = event.code || event.key.toLowerCase();
      if (event.repeat || keysHeld.current.has(id)) return;
      keysHeld.current.set(id, base + step);
      down(base + step);
    },
    (event) => {
      const id = event.code || event.key.toLowerCase();
      const midi = keysHeld.current.get(id);
      if (midi === undefined) return;
      keysHeld.current.delete(id);
      up(midi);
    },
  );
  // Away (another window) or closed: nothing keeps sounding.
  useEffect(() => {
    if (preview) return;
    const away = () => {
      keysHeld.current.clear();
      pointers.current.clear();
      releaseAllNotes();
    };
    window.addEventListener("blur", away);
    return () => {
      window.removeEventListener("blur", away);
      away();
    };
  }, [preview]);

  const midiAt = (target: EventTarget | null): number | null => {
    const key = (target as Element | null)?.closest?.("[data-midi]") as HTMLElement | null;
    const midi = key ? Number(key.dataset.midi) : NaN;
    return Number.isFinite(midi) ? midi : null;
  };
  const pointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.pointerType === "mouse" && event.button !== 0) return;
    const midi = midiAt(event.target);
    if (midi === null) return;
    event.preventDefault();
    // A finger may slide on to the next keys (a touch would stay on its first key).
    const target = event.target as Element;
    if (target.hasPointerCapture?.(event.pointerId)) target.releasePointerCapture(event.pointerId);
    const before = pointers.current.get(event.pointerId);
    if (before !== undefined) up(before);
    pointers.current.set(event.pointerId, midi);
    down(midi);
  };
  const pointerOver = (event: ReactPointerEvent<HTMLDivElement>) => {
    const now = pointers.current.get(event.pointerId);
    if (now === undefined) return;
    const midi = midiAt(event.target);
    if (midi === null || midi === now) return;
    up(now);
    pointers.current.set(event.pointerId, midi);
    down(midi);
  };
  const pointerEnd = (event: ReactPointerEvent<HTMLDivElement>) => {
    const now = pointers.current.get(event.pointerId);
    if (now === undefined) return;
    pointers.current.delete(event.pointerId);
    up(now);
  };

  return (
    <div className="nova-w-card nova-w-piano-card" data-arrows="off" onPointerDown={takeKeys}>
      <CardHead icon={Piano} title="Klavier">
        <span className="nova-w-piano-note" aria-live="polite">
          {last !== null ? noteName(last) : ""}
        </span>
        <button type="button" className="nova-w-icon-btn" aria-label="Oktave tiefer" disabled={octave <= 2} onClick={() => shiftOctave(-1)}>
          <ChevronLeft size={14} />
        </button>
        <span className="nova-w-piano-range">
          C{octave}–C{octave + 2}
        </span>
        <button type="button" className="nova-w-icon-btn" aria-label="Oktave höher" disabled={octave >= 5} onClick={() => shiftOctave(1)}>
          <ChevronRight size={14} />
        </button>
      </CardHead>
      <Chips<PianoSound>
        label="Klang"
        value={sound}
        options={(Object.keys(PIANO_SOUNDS) as PianoSound[]).map((value) => ({ value, label: PIANO_SOUNDS[value] }))}
        onChange={(next) => {
          setSound(next);
          setConfig({ sound: next });
        }}
      />
      <div className="nova-w-piano-keys" onPointerDown={pointerDown} onPointerOver={pointerOver} onPointerUp={pointerEnd} onPointerCancel={pointerEnd} onPointerLeave={pointerEnd}>
        {PIANO_WHITES.map(({ step }) => {
          const midi = base + step;
          return (
            <button key={step} type="button" tabIndex={-1} className="nova-w-piano-white" data-midi={midi} data-on={held.has(midi) || undefined} aria-label={noteName(midi)}>
              {step % 12 === 0 && <small>{noteName(midi)}</small>}
              <span>{LABEL_BY_STEP.get(step) ?? ""}</span>
            </button>
          );
        })}
        {PIANO_BLACKS.map(({ step, at }) => {
          const midi = base + step;
          return (
            <button key={step} type="button" tabIndex={-1} className="nova-w-piano-black" data-midi={midi} data-on={held.has(midi) || undefined} aria-label={noteName(midi)} style={{ left: `calc(5px + (100% - 10px) * ${at.toFixed(4)})` }}>
              <span>{LABEL_BY_STEP.get(step) ?? ""}</span>
            </button>
          );
        })}
      </div>
      <p className="nova-w-foot">
        Spiel auch mit der Tastatur: <kbd>A</kbd> bis <kbd>#</kbd>, <kbd>←</kbd> <kbd>→</kbd> wechseln die Oktave.
      </p>
    </div>
  );
}

export const pianoWidget = defineWidget<PianoConfig>({
  kind: "piano",
  name: "Klavier",
  description: "Zwei Oktaven zum Spielen – mit Maus, Finger oder Tastatur, als Piano, Glocke oder Synth.",
  category: "creative",
  icon: Piano,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { sound: "piano", octave: 4 },
  keywords: "musik keyboard spielen noten synthesizer töne melodie",
  cardWidth: 320,
  Tile: PianoTile,
  Card: PianoCard,
});

// ---------------------------------------------------------------------------
// Metronom: on the audio clock, going on while its card is closed
// ---------------------------------------------------------------------------

export type Meter = "2/4" | "3/4" | "4/4" | "6/8";
export const METERS: Record<Meter, { beats: number }> = { "2/4": { beats: 2 }, "3/4": { beats: 3 }, "4/4": { beats: 4 }, "6/8": { beats: 6 } };
const METER_IDS = Object.keys(METERS) as Meter[];
type MetroSound = "click" | "wood" | "soft";
const METRO_SOUNDS: Record<MetroSound, string> = { click: "Klick", wood: "Holz", soft: "Sanft" };
export type Accent = "strong" | "medium" | "weak";

export const clampBpm = (bpm: number) => clamp(Math.round(Number.isFinite(bpm) ? bpm : 100), 30, 240);
const meterOf = (value: unknown): Meter => (typeof value === "string" && value in METERS ? (value as Meter) : "4/4");
const metroSoundOf = (value: unknown): MetroSound => (typeof value === "string" && value in METRO_SOUNDS ? (value as MetroSound) : "click");

/** How a beat of the bar sounds: the first strong, in 6/8 the fourth a little, the rest light. */
export function accentOf(meter: Meter, pos: number): Accent {
  const at = mod(pos, METERS[meter].beats);
  if (at === 0) return "strong";
  if (meter === "6/8" && at === 3) return "medium";
  return "weak";
}

export interface BeatAt {
  time: number;
  /** Beats since the start. */
  count: number;
  /** Its place in the bar (0: the first). */
  pos: number;
}

/** The beats from `next` on (one every 60/bpm seconds) that start before `until`, and the one
 * after them. */
export function beatsUntil(next: BeatAt, bpm: number, beats: number, until: number): { beats: BeatAt[]; next: BeatAt } {
  const step = 60 / clampBpm(bpm);
  const out: BeatAt[] = [];
  let { time, count, pos } = next;
  while (time < until) {
    out.push({ time, count, pos });
    time += step;
    count++;
    pos = (pos + 1) % beats;
  }
  return { beats: out, next: { time, count, pos } };
}

/** The tempo of taps (ms, oldest first): the average gap of the last few, or null. */
export function tapTempo(taps: readonly number[]): number | null {
  const recent = taps.slice(-8);
  if (recent.length < 2) return null;
  const gaps = recent.slice(1).map((t, i) => t - recent[i]!);
  if (gaps.some((gap) => gap <= 0 || gap > 2500)) return null;
  const average = gaps.reduce((sum, gap) => sum + gap, 0) / gaps.length;
  return clampBpm(60_000 / average);
}

/** The old Italian word for a tempo. */
export function tempoName(bpm: number): string {
  if (bpm < 60) return "Largo";
  if (bpm < 66) return "Larghetto";
  if (bpm < 76) return "Adagio";
  if (bpm < 108) return "Andante";
  if (bpm < 120) return "Moderato";
  if (bpm < 156) return "Allegro";
  if (bpm < 176) return "Vivace";
  if (bpm < 200) return "Presto";
  return "Prestissimo";
}

const LOOKAHEAD = 0.12;
const TICK_MS = 25;

/** The one metronome. Beats are put on the audio clock a little ahead (never by a drifting
 * interval); a timeout per beat tells the card when one is heard. */
const metro = {
  running: false,
  bpm: 100,
  meter: "4/4" as Meter,
  sound: "click" as MetroSound,
  next: { time: 0, count: 0, pos: 0 } as BeatAt,
  timer: null as ReturnType<typeof setInterval> | null,
  waits: new Set<ReturnType<typeof setTimeout>>(),
  sounds: [] as { gain: GainNode; time: number }[],
  /** The beat heard last (-1: none yet). */
  count: -1,
  pos: -1,
  /** When (performance.now) the beat at `anchorPos` of a bar is heard: the tile's pulse follows. */
  anchor: 0,
  anchorPos: 0,
  session: 0,
  bus: null as { context: AudioContext; gain: GainNode } | null,
  version: 0,
  listeners: new Set<() => void>(),
  beatVersion: 0,
  beatListeners: new Set<() => void>(),
};
const metroChanged = () => {
  metro.version++;
  metro.listeners.forEach((listener) => listener());
};
const metroBeat = () => {
  metro.beatVersion++;
  metro.beatListeners.forEach((listener) => listener());
};
const onMetro = (listener: () => void) => {
  metro.listeners.add(listener);
  return () => metro.listeners.delete(listener);
};
const onMetroBeat = (listener: () => void) => {
  metro.beatListeners.add(listener);
  return () => metro.beatListeners.delete(listener);
};
const onNothing = () => () => {};

const latencyOf = (context: AudioContext) => context.outputLatency || context.baseLatency || 0;

function anchorNext(context: AudioContext): void {
  metro.anchor = performance.now() + (metro.next.time - context.currentTime + latencyOf(context)) * 1000;
  metro.anchorPos = metro.next.pos;
}

function metroBus(context: AudioContext): GainNode {
  if (metro.bus?.context === context) return metro.bus.gain;
  const gain = context.createGain();
  gain.gain.value = 0.7;
  gain.connect(context.destination);
  metro.bus = { context, gain };
  return gain;
}

const CLICK_PITCH: Record<MetroSound, Record<Accent, number>> = {
  click: { strong: 1760, medium: 1320, weak: 1100 },
  wood: { strong: 1250, medium: 1000, weak: 880 },
  soft: { strong: 880, medium: 740, weak: 660 },
};

function clickAt(context: AudioContext, time: number, accent: Accent, sound: MetroSound): void {
  const level = accent === "strong" ? 0.9 : accent === "medium" ? 0.62 : 0.45;
  const pitch = CLICK_PITCH[sound][accent];
  const gain = context.createGain();
  const tone = context.createOscillator();
  let length = 0.06;
  gain.gain.setValueAtTime(0, time);
  if (sound === "wood") {
    tone.type = "triangle";
    tone.frequency.setValueAtTime(pitch * 1.6, time);
    tone.frequency.exponentialRampToValueAtTime(pitch, time + 0.012);
    const body = context.createBiquadFilter();
    body.type = "bandpass";
    body.frequency.value = pitch;
    body.Q.value = 3;
    tone.connect(body).connect(gain);
    gain.gain.linearRampToValueAtTime(level, time + 0.001);
    gain.gain.exponentialRampToValueAtTime(0.001, time + 0.04);
    length = 0.05;
  } else {
    tone.type = "sine";
    tone.frequency.value = pitch;
    tone.connect(gain);
    if (sound === "soft") {
      gain.gain.linearRampToValueAtTime(level * 0.55, time + 0.004);
      gain.gain.exponentialRampToValueAtTime(0.001, time + 0.12);
      length = 0.13;
    } else {
      gain.gain.linearRampToValueAtTime(level * 0.7, time + 0.001);
      gain.gain.exponentialRampToValueAtTime(0.001, time + 0.045);
    }
  }
  gain.connect(metroBus(context));
  tone.start(time);
  tone.stop(time + length + 0.02);
  tone.addEventListener("ended", () => gain.disconnect());
  metro.sounds = [...metro.sounds.filter((s) => s.time > context.currentTime - 0.3), { gain, time }];
}

function scheduleBeats(): void {
  const context = sharedAudio;
  if (!metro.running || !context) return;
  const now = context.currentTime;
  // Fell behind (the page slept a moment): go on from now, not with a burst of beats.
  if (metro.next.time < now) {
    metro.next = { ...metro.next, time: now + 0.04 };
    anchorNext(context);
    metroChanged();
  }
  const { beats, next } = beatsUntil(metro.next, metro.bpm, METERS[metro.meter].beats, now + LOOKAHEAD);
  metro.next = next;
  const latency = latencyOf(context);
  for (const beat of beats) {
    clickAt(context, beat.time, accentOf(metro.meter, beat.pos), metro.sound);
    const session = metro.session;
    const wait = setTimeout(
      () => {
        metro.waits.delete(wait);
        if (!metro.running || metro.session !== session) return;
        metro.count = beat.count;
        metro.pos = beat.pos;
        metroBeat();
        // Now and then the tile's pulse is set to the beat again (two clocks drift apart).
        if (beat.count > 0 && beat.count % 32 === 0) {
          metro.anchor = performance.now();
          metro.anchorPos = beat.pos;
          metroChanged();
        }
      },
      Math.max(0, (beat.time - context.currentTime + latency) * 1000),
    );
    metro.waits.add(wait);
  }
}

export function startMetro(settings: { bpm: number; meter: Meter; sound: MetroSound }): void {
  const context = audioContext();
  if (!context) return;
  stopMetro(false);
  metro.bpm = clampBpm(settings.bpm);
  metro.meter = meterOf(settings.meter);
  metro.sound = metroSoundOf(settings.sound);
  metro.running = true;
  const session = ++metro.session;
  const go = () => {
    if (!metro.running || metro.session !== session) return;
    metro.next = { time: context.currentTime + 0.06, count: 0, pos: 0 };
    anchorNext(context);
    scheduleBeats();
    metro.timer = setInterval(scheduleBeats, TICK_MS);
    metroChanged();
  };
  if (context.state === "running") go();
  else context.resume().then(go, go);
  metroChanged();
  metroBeat();
}

export function stopMetro(notify = true): void {
  metro.running = false;
  metro.session++;
  if (metro.timer) clearInterval(metro.timer);
  metro.timer = null;
  metro.waits.forEach(clearTimeout);
  metro.waits.clear();
  // Beats already on the clock (a tenth of a second ahead) stay silent.
  const context = sharedAudio;
  if (context) for (const s of metro.sounds) if (s.time > context.currentTime) s.gain.disconnect();
  metro.sounds = [];
  metro.count = -1;
  metro.pos = -1;
  if (!notify) return;
  metroChanged();
  metroBeat();
  restLater();
}

function updateMetro(patch: Partial<MetroConfig>): void {
  if (patch.bpm !== undefined) metro.bpm = clampBpm(patch.bpm);
  if (patch.sound !== undefined) metro.sound = metroSoundOf(patch.sound);
  if (patch.meter !== undefined && patch.meter !== metro.meter) {
    metro.meter = meterOf(patch.meter);
    // The next beat is the first of a bar in the new meter.
    metro.next = { ...metro.next, pos: 0 };
  }
  if (metro.running && sharedAudio) anchorNext(sharedAudio);
  metroChanged();
}

/** The metronome, drawn again when it changes (and on every beat with `beats`). */
function useMetro(beats: boolean) {
  useSyncExternalStore(onMetro, () => metro.version);
  useSyncExternalStore(beats ? onMetroBeat : onNothing, () => (beats ? metro.beatVersion : 0));
  return metro;
}

interface MetroConfig {
  bpm: number;
  meter: Meter;
  sound: MetroSound;
}

function MetronomeTile({ config, size }: DockWidgetProps<MetroConfig>) {
  const engine = useMetro(false);
  const running = engine.running;
  const bpm = running ? engine.bpm : clampBpm(config.bpm);
  const meter = running ? engine.meter : meterOf(config.meter);
  const beatMs = 60_000 / bpm;
  const barMs = beatMs * METERS[meter].beats;
  // The pulse is a CSS animation (nothing ticks here), started at the right point of the beat.
  const since = running ? performance.now() - engine.anchor : 0;
  const timing = {
    "--beat": `${beatMs.toFixed(1)}ms`,
    "--bar": `${barMs.toFixed(1)}ms`,
    "--beat-delay": `${(-mod(since, beatMs)).toFixed(1)}ms`,
    "--bar-delay": `${(-mod(since + engine.anchorPos * beatMs, barMs)).toFixed(1)}ms`,
  } as CSSProperties;
  return (
    <TileBox className="nova-w-metro" style={timing}>
      <span key={running ? `on-${engine.version}` : "off"} className="nova-w-metro-orb" data-on={running || undefined} data-size={size}>
        {size === "s" && running ? <b className="nova-w-num">{bpm}</b> : <Metronome size={size === "s" ? "1.4em" : "1.2em"} />}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{bpm} BPM</b>
          <span className="nova-w-small">{running ? `${meter} · läuft` : "Metronom"}</span>
        </span>
      )}
    </TileBox>
  );
}

function MetronomeCard({ config, setConfig, preview, keyboard }: DockWidgetProps<MetroConfig>) {
  const engine = useMetro(true);
  const live = !preview && engine.running;
  const [local, setLocal] = useState<MetroConfig>(() => ({
    bpm: clampBpm(!preview && metro.running ? metro.bpm : config.bpm),
    meter: !preview && metro.running ? metro.meter : meterOf(config.meter),
    sound: !preview && metro.running ? metro.sound : metroSoundOf(config.sound),
  }));
  const bpm = live ? engine.bpm : local.bpm;
  const meter = live ? engine.meter : local.meter;
  const sound = live ? engine.sound : local.sound;
  const beats = METERS[meter].beats;
  const beatMs = 60_000 / bpm;
  const taps = useRef<number[]>([]);

  const change = (patch: Partial<MetroConfig>) => {
    const next = patch.bpm !== undefined ? { ...patch, bpm: clampBpm(patch.bpm) } : patch;
    setLocal((now) => ({ ...now, ...next }));
    setConfig(next);
    if (!preview) updateMetro(next);
  };
  const toggle = () => {
    if (preview) return;
    if (metro.running) stopMetro();
    else startMetro({ bpm, meter, sound });
  };
  const tap = () => {
    const now = performance.now();
    const last = taps.current.at(-1);
    taps.current = last !== undefined && now - last > 2000 ? [now] : [...taps.current, now].slice(-8);
    const tempo = tapTempo(taps.current);
    if (tempo !== null) change({ bpm: tempo });
  };
  const takeKeys = useCardKeys(preview, keyboard, (event) => {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    if (event.code === "Space" || event.key === " ") {
      event.preventDefault();
      toggle();
    } else if (event.key.toLowerCase() === "t") tap();
    else if (event.key === "ArrowUp" || event.key === "ArrowRight") {
      event.preventDefault();
      change({ bpm: bpm + (event.shiftKey ? 10 : 1) });
    } else if (event.key === "ArrowDown" || event.key === "ArrowLeft") {
      event.preventDefault();
      change({ bpm: bpm - (event.shiftKey ? 10 : 1) });
    }
  });

  const count = live ? engine.count : -1;
  const pos = live && engine.pos >= 0 ? engine.pos % beats : -1;
  // The pendulum is at one end on every beat, swinging to the other in time for the next.
  const side = !live ? 0 : count < 0 ? -1 : count % 2 === 0 ? 1 : -1;
  const arm = {
    "--angle": `${side * 24}deg`,
    "--swing": `${live && count >= 0 ? Math.round(beatMs) : 380}ms`,
    "--weight": `${(8 + (1 - (bpm - 30) / 210) * 58).toFixed(1)}%`,
  } as CSSProperties;

  return (
    <div className="nova-w-card nova-w-metro-card" data-arrows="off" onPointerDown={takeKeys}>
      <CardHead icon={Metronome} title="Metronom">
        {tempoName(bpm)}
      </CardHead>
      <div className="nova-w-metro-stage">
        <div className="nova-w-metro-device" aria-hidden>
          <span className="nova-w-metro-body" />
          <span className="nova-w-metro-arm" data-live={live || undefined} style={arm}>
            <i />
          </span>
          <span className="nova-w-metro-pivot" />
        </div>
        <div className="nova-w-metro-readout">
          <b className="nova-w-metro-bpm" onWheel={(event) => change({ bpm: bpm + (event.deltaY < 0 ? 1 : -1) })}>
            {bpm}
          </b>
          <span className="nova-w-small">Schläge pro Minute</span>
          <span className="nova-w-metro-beats" aria-hidden>
            {Array.from({ length: beats }, (_, i) => {
              const accent = accentOf(meter, i);
              return <i key={`${meter}-${i}`} data-accent={accent === "weak" ? undefined : accent} data-on={pos === i || undefined} />;
            })}
          </span>
        </div>
      </div>
      <div className="nova-w-metro-tempo">
        <Btn round label="Langsamer" disabled={bpm <= 30} onClick={() => change({ bpm: bpm - 1 })}>
          <Minus size={15} />
        </Btn>
        <input type="range" min={30} max={240} value={bpm} aria-label="Tempo" onChange={(event) => change({ bpm: Number(event.target.value) })} />
        <Btn round label="Schneller" disabled={bpm >= 240} onClick={() => change({ bpm: bpm + 1 })}>
          <Plus size={15} />
        </Btn>
      </div>
      <Chips<Meter> label="Takt" value={meter} options={METER_IDS.map((value) => ({ value, label: value }))} onChange={(next) => change({ meter: next })} />
      <Chips<MetroSound> label="Klang" value={sound} options={(Object.keys(METRO_SOUNDS) as MetroSound[]).map((value) => ({ value, label: METRO_SOUNDS[value] }))} onChange={(next) => change({ sound: next })} />
      <div className="nova-w-row nova-w-metro-actions">
        <Btn label="Tempo antippen (T)" onClick={tap}>
          <Hand size={14} /> Tippen
        </Btn>
        <Btn tone="primary" onClick={toggle}>
          {live ? <Pause size={15} fill="currentColor" /> : <Play size={15} fill="currentColor" />}
          {live ? "Stopp" : "Start"}
        </Btn>
      </div>
    </div>
  );
}

export const metronomeWidget = defineWidget<MetroConfig>({
  kind: "metronome",
  name: "Metronom",
  description: "Genau im Takt von 30 bis 240 BPM, mit Betonung, Tap-Tempo und Pendel – läuft weiter, wenn die Karte zu ist.",
  category: "creative",
  icon: Metronome,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { bpm: 100, meter: "4/4", sound: "click" },
  keywords: "takt tempo bpm musik üben rhythmus klick tap",
  cardWidth: 296,
  Tile: MetronomeTile,
  Card: MetronomeCard,
});

// ---------------------------------------------------------------------------
// Zeichen & Emojis: a click copies
// ---------------------------------------------------------------------------

export type SymbolTab = "chars" | "smileys" | "gestures" | "hearts" | "nature" | "food" | "travel" | "symbols";

export const CHAR_GROUPS: readonly { name: string; chars: readonly string[] }[] = [
  { name: "Pfeile", chars: [..."→←↑↓↔↕⇒⇐⇔↗↘↩"] },
  { name: "Haken & Punkte", chars: [..."✓✗✔✘•·…◦"] },
  { name: "Striche & Satz", chars: [..."–—§¶†‡№©®™"] },
  { name: "Anführungszeichen", chars: [..."„“”‚‘’«»‹›"] },
  { name: "Währung", chars: [..."€£$¥¢₿"] },
  { name: "Mathe", chars: [..."°±×÷≈≠≤≥∞√∑πΔµΩ‰"] },
  { name: "Brüche & Hochzahlen", chars: [..."½¼¾⅓⅔¹²³"] },
  { name: "Umlaute & Akzente", chars: [..."äöüÄÖÜßẞéèêàçñ"] },
  { name: "Tasten", chars: [..."⌘⌥⇧⌃⏎⌫⇥⎋"] },
  { name: "Deko", chars: [..."★☆♥♪♫☀☁☂☎✉✂✎"] },
];

const emoji = (list: string) => list.split(" ").filter(Boolean);
export const EMOJI: Record<Exclude<SymbolTab, "chars">, readonly string[]> = {
  smileys: emoji("😀 😃 😄 😁 😆 😅 😂 🤣 😊 😇 🙂 🙃 😉 😍 🥰 😘 😋 😜 😎 🤓 🤔 🤨 😐 😴 😮 😬 🙄 😢 😭 😡 🥳 🤯 🤗 🥺"),
  gestures: emoji("👍 👎 👌 ✌️ 🤞 🤟 🤘 🤙 👋 👏 🙌 👐 🙏 🤝 💪 👉 👈 👆 👇 ✋ 👊 ✍️"),
  hearts: emoji("❤️ 🧡 💛 💚 💙 💜 🤎 🖤 🤍 💖 💗 💓 💕 💞 💘 💝 💔 ❣️"),
  nature: emoji("🌸 🌼 🌻 🌹 🌷 🌱 🌿 🍀 🍁 🍂 🌳 🌵 🌊 🔥 ⭐ 🌙 ☀️ 🌈 ❄️ ⚡ 🐶 🐱 🦊 🐼 🐸 🦋 🐝 🐢"),
  food: emoji("🍎 🍐 🍊 🍋 🍌 🍉 🍇 🍓 🍒 🥑 🥕 🌽 🥨 🥐 🍕 🍔 🍟 🌮 🍝 🍣 🍰 🎂 🍫 🍪 ☕ 🍵 🍺 🍷 🥂"),
  travel: emoji("🚗 🚕 🚌 🚲 🛴 🚂 ✈️ 🚀 ⛵ 🚢 🏠 🏡 🏢 🏰 🗼 🗽 🏖️ 🏔️ ⛺ 🌍 🗺️ 🧳 🎡 ⛽"),
  symbols: emoji("✅ ❌ ⚠️ ❓ ❗ 💡 🔔 📌 📎 🔒 🔑 ⏰ 📅 📝 📞 💬 🎉 🎁 🏆 ✨ 💯 ➕ ➖ ♻️ 🔁 🎵"),
};

const SYMBOL_TABS: readonly { id: SymbolTab; label: string; glyph: string }[] = [
  { id: "chars", label: "Zeichen", glyph: "Ω" },
  { id: "smileys", label: "Smileys", glyph: "😀" },
  { id: "gestures", label: "Gesten", glyph: "👋" },
  { id: "hearts", label: "Herzen", glyph: "❤️" },
  { id: "nature", label: "Natur", glyph: "🌿" },
  { id: "food", label: "Essen", glyph: "🍎" },
  { id: "travel", label: "Reisen", glyph: "✈️" },
  { id: "symbols", label: "Symbole", glyph: "✨" },
];

/** "U+2192", "U+1F44D" (the emoji form's selector left out). */
export function codePoints(symbol: string): string {
  return [...symbol]
    .map((char) => char.codePointAt(0) ?? 0)
    .filter((point) => point !== 0xfe0f)
    .map((point) => `U+${point.toString(16).toUpperCase().padStart(4, "0")}`)
    .join(" ");
}

interface SymbolData {
  recent: string[];
  tab: SymbolTab;
}
const SYMBOL_START: SymbolData = { recent: [], tab: "chars" };
const SYMBOL_DEFAULTS = ["→", "€", "✓", "😊", "ß", "°"];

function SymbolsTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useWidgetData<SymbolData>(widget.id, SYMBOL_START, !preview);
  const shown = [...data.recent, ...SYMBOL_DEFAULTS.filter((s) => !data.recent.includes(s))].slice(0, 4);
  return (
    <TileBox className="nova-w-symbols">
      <span className="nova-w-symbols-grid" data-size={size}>
        {shown.map((symbol) => (
          <i key={symbol}>{symbol}</i>
        ))}
      </span>
    </TileBox>
  );
}

function SymbolsCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useWidgetData<SymbolData>(widget.id, SYMBOL_START, !preview);
  const [hover, setHover] = useState<string | null>(null);
  const [copied, setCopied] = useState<{ symbol: string; ok: boolean } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  const tab = SYMBOL_TABS.some((t) => t.id === data.tab) ? data.tab : "chars";
  const copy = async (symbol: string) => {
    setData((now) => ({ ...now, recent: [symbol, ...now.recent.filter((s) => s !== symbol)].slice(0, 16) }));
    const ok = await copyText(symbol, preview ? undefined : keyboard);
    setCopied({ symbol, ok });
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(null), 1500);
  };
  const cell = (symbol: string, key: string) => (
    <button key={key} type="button" className="nova-w-sym-cell" data-copied={copied?.symbol === symbol || undefined} aria-label={`${symbol} kopieren`} onClick={() => void copy(symbol)} onPointerEnter={() => setHover(symbol)} onPointerLeave={() => setHover((now) => (now === symbol ? null : now))}>
      {symbol}
    </button>
  );
  const focus = hover ?? copied?.symbol ?? null;
  return (
    <div className="nova-w-card nova-w-sym-card">
      <CardHead icon={Omega} title="Zeichen & Emojis" />
      {data.recent.length > 0 && (
        <div className="nova-w-sym-recent" aria-label="Zuletzt">
          <span className="nova-w-sym-label">Zuletzt</span>
          {data.recent.slice(0, 8).map((symbol) => cell(symbol, `recent-${symbol}`))}
        </div>
      )}
      <div className="nova-w-sym-tabs" role="tablist" aria-label="Sammlung">
        {SYMBOL_TABS.map((item) => (
          <button key={item.id} type="button" role="tab" aria-selected={item.id === tab} aria-label={item.label} title={item.label} onClick={() => setData((now) => ({ ...now, tab: item.id }))}>
            {item.glyph}
          </button>
        ))}
      </div>
      <div className="nova-w-sym-grid" role="tabpanel" data-emoji={tab !== "chars" || undefined}>
        {tab === "chars"
          ? CHAR_GROUPS.map((group) => (
              <div key={group.name} className="nova-w-sym-group">
                <span className="nova-w-sym-label">{group.name}</span>
                {group.chars.map((symbol) => cell(symbol, `${group.name}-${symbol}`))}
              </div>
            ))
          : EMOJI[tab].map((symbol) => cell(symbol, symbol))}
      </div>
      <div className="nova-w-sym-foot" aria-live="polite">
        <span className="nova-w-sym-big">{focus ?? "✦"}</span>
        <span className="nova-w-stack">
          <b>{copied ? (copied.ok ? `„${copied.symbol}“ kopiert` : "Kopieren ging nicht") : focus ? codePoints(focus) : "Klick kopiert"}</b>
          <span className="nova-w-small">{copied?.ok ? "Mit Strg+V einfügen" : "Ein Klick auf ein Zeichen kopiert es"}</span>
        </span>
        {copied?.ok && <Check size={16} className="nova-w-sym-ok" />}
      </div>
    </div>
  );
}

export const symbolsWidget = defineWidget<Record<string, unknown>>({
  kind: "symbols",
  name: "Zeichen & Emojis",
  description: "Pfeile, Anführungszeichen, €, ß, ½, ⌘ und Emojis – ein Klick kopiert, die letzten bleiben griffbereit.",
  category: "creative",
  icon: Omega,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "sonderzeichen emoji symbole pfeil anführungszeichen kopieren unicode smiley",
  cardWidth: 300,
  Tile: SymbolsTile,
  Card: SymbolsCard,
});

// ---------------------------------------------------------------------------
// Vokabeln: English flashcards in Leitner boxes
// ---------------------------------------------------------------------------

/** English, German (alternatives with commas), level (1 Basis, 2 Mittel, 3 Profi). */
const V: readonly (readonly [string, string, 1 | 2 | 3])[] = [
  // Everyday
  ["appointment", "der Termin", 1],
  ["bill", "die Rechnung", 1],
  ["receipt", "die Quittung, der Kassenbon", 1],
  ["change (money)", "das Wechselgeld", 1],
  ["luggage", "das Gepäck", 1],
  ["delay", "die Verspätung, die Verzögerung", 1],
  ["departure", "die Abfahrt, der Abflug", 1],
  ["arrival", "die Ankunft", 1],
  ["reservation", "die Reservierung", 1],
  ["neighbour", "der Nachbar, die Nachbarin", 1],
  ["advantage", "der Vorteil", 1],
  ["disadvantage", "der Nachteil", 1],
  ["advice", "der Rat, der Ratschlag", 1],
  ["experience", "die Erfahrung, das Erlebnis", 1],
  ["success", "der Erfolg", 1],
  ["meeting", "die Besprechung, das Treffen", 1],
  ["reason", "der Grund", 1],
  ["solution", "die Lösung", 1],
  ["goal", "das Ziel", 1],
  ["mistake", "der Fehler", 1],
  ["gift", "das Geschenk", 1],
  ["mobile phone", "das Handy", 1],
  ["weather forecast", "die Wettervorhersage", 1],
  ["thunderstorm", "das Gewitter", 1],
  ["stairs", "die Treppe", 1],
  ["pillow", "das Kopfkissen", 1],
  ["scissors", "die Schere", 1],
  ["traffic jam", "der Stau", 1],
  ["attempt", "der Versuch", 2],
  ["behaviour", "das Verhalten", 2],
  ["challenge", "die Herausforderung", 2],
  ["knowledge", "das Wissen, die Kenntnis", 2],
  ["opportunity", "die Gelegenheit, die Chance", 2],
  ["environment", "die Umwelt, die Umgebung", 2],
  ["effort", "die Mühe, der Aufwand", 2],
  ["requirement", "die Anforderung, die Voraussetzung", 3],
  ["skill", "die Fähigkeit, die Fertigkeit", 2],
  ["treatment", "die Behandlung", 2],
  ["deadline", "die Frist, der Abgabetermin", 2],
  ["contract", "der Vertrag", 2],
  ["salary", "das Gehalt", 2],
  ["employee", "der Angestellte, die Angestellte", 2],
  ["employer", "der Arbeitgeber", 2],
  ["application", "die Bewerbung, die Anwendung", 2],
  ["survey", "die Umfrage", 2],
  ["evidence", "die Beweise, der Nachweis", 3],
  ["issue", "das Anliegen, das Problem", 2],
  ["purpose", "der Zweck", 2],
  ["bargain", "das Schnäppchen", 2],
  ["hint", "der Hinweis, der Tipp", 2],
  ["chef", "der Koch, die Köchin", 2],
  ["puddle", "die Pfütze", 2],
  ["squirrel", "das Eichhörnchen", 2],
  ["hedgehog", "der Igel", 2],
  ["ladder", "die Leiter", 2],
  ["drawer", "die Schublade", 2],
  ["kettle", "der Wasserkocher, der Kessel", 2],
  ["ceiling", "die Zimmerdecke", 2],
  ["blanket", "die Wolldecke, die Decke", 2],
  ["crossroads", "die Kreuzung", 2],
  ["pavement", "der Bürgersteig, der Gehweg", 2],
  ["lawn", "der Rasen", 2],
  // Verbs
  ["to book", "buchen", 1],
  ["to borrow", "(sich) ausleihen, borgen", 1],
  ["to lend", "(ver)leihen", 1],
  ["to remember", "sich erinnern", 1],
  ["to forget", "vergessen", 1],
  ["to decide", "entscheiden", 1],
  ["to explain", "erklären", 1],
  ["to improve", "verbessern", 1],
  ["to offer", "anbieten", 1],
  ["to agree", "zustimmen, einverstanden sein", 1],
  ["to complain", "sich beschweren", 1],
  ["to apologize", "sich entschuldigen", 1],
  ["to behave", "sich benehmen", 1],
  ["to cancel", "absagen, stornieren", 1],
  ["to compare", "vergleichen", 1],
  ["to deliver", "liefern", 1],
  ["to describe", "beschreiben", 1],
  ["to expect", "erwarten", 1],
  ["to warn", "warnen", 1],
  ["to spend", "ausgeben, verbringen", 1],
  ["to become", "werden", 1],
  ["to avoid", "vermeiden", 2],
  ["to suggest", "vorschlagen", 2],
  ["to admit", "zugeben", 2],
  ["to achieve", "erreichen, leisten", 2],
  ["to afford", "sich leisten", 2],
  ["to consider", "in Betracht ziehen, bedenken", 2],
  ["to deserve", "verdienen", 2],
  ["to doubt", "bezweifeln", 2],
  ["to encourage", "ermutigen", 2],
  ["to estimate", "schätzen", 2],
  ["to fail", "scheitern, versagen", 2],
  ["to increase", "erhöhen, steigen", 2],
  ["to decrease", "verringern, sinken", 2],
  ["to manage", "schaffen, bewältigen", 2],
  ["to persuade", "überreden, überzeugen", 2],
  ["to postpone", "verschieben", 2],
  ["to prevent", "verhindern", 2],
  ["to provide", "bereitstellen, zur Verfügung stellen", 2],
  ["to pretend", "so tun, als ob", 2],
  ["to recognize", "wiedererkennen, erkennen", 2],
  ["to refuse", "ablehnen, sich weigern", 2],
  ["to rely on", "sich verlassen auf", 2],
  ["to replace", "ersetzen", 2],
  ["to require", "erfordern, benötigen", 2],
  ["to succeed", "Erfolg haben, gelingen", 2],
  ["to waste", "verschwenden", 2],
  ["to wonder", "sich fragen", 2],
  ["to whisper", "flüstern", 2],
  ["to sneeze", "niesen", 2],
  ["to yawn", "gähnen", 2],
  ["to shiver", "zittern, frösteln", 2],
  ["to stumble", "stolpern", 2],
  ["to giggle", "kichern", 2],
  ["to overlook", "übersehen", 2],
  ["to hesitate", "zögern", 2],
  ["to realize", "bemerken, sich bewusst werden", 2],
  ["to blush", "erröten, rot werden", 3],
  ["to grasp", "begreifen, erfassen", 3],
  ["to procrastinate", "aufschieben, prokrastinieren", 3],
  // Adjectives
  ["brave", "mutig, tapfer", 1],
  ["careful", "vorsichtig, sorgfältig", 1],
  ["curious", "neugierig", 1],
  ["delicious", "lecker, köstlich", 1],
  ["disappointed", "enttäuscht", 1],
  ["honest", "ehrlich", 1],
  ["lazy", "faul", 1],
  ["nervous", "nervös, aufgeregt", 1],
  ["patient", "geduldig", 1],
  ["polite", "höflich", 1],
  ["proud", "stolz", 1],
  ["shy", "schüchtern", 1],
  ["thirsty", "durstig", 1],
  ["ugly", "hässlich", 1],
  ["weird", "seltsam, komisch", 1],
  ["worried", "besorgt", 1],
  ["reliable", "zuverlässig", 2],
  ["available", "verfügbar, erhältlich", 2],
  ["obvious", "offensichtlich", 2],
  ["accurate", "genau, zutreffend", 2],
  ["aware", "bewusst", 2],
  ["confident", "selbstbewusst, zuversichtlich", 2],
  ["convenient", "praktisch, günstig", 2],
  ["efficient", "effizient, leistungsfähig", 2],
  ["embarrassed", "verlegen, peinlich berührt", 2],
  ["exhausted", "erschöpft", 2],
  ["familiar", "vertraut, bekannt", 2],
  ["generous", "großzügig", 2],
  ["grateful", "dankbar", 2],
  ["jealous", "eifersüchtig, neidisch", 2],
  ["likely", "wahrscheinlich", 2],
  ["narrow", "eng, schmal", 2],
  ["rare", "selten", 2],
  ["rough", "rau, grob", 2],
  ["stubborn", "stur, hartnäckig", 2],
  ["tidy", "ordentlich, aufgeräumt", 2],
  ["tough", "hart, zäh, schwierig", 2],
  ["upset", "aufgebracht, gekränkt", 2],
  ["valuable", "wertvoll", 2],
  ["sustainable", "nachhaltig", 2],
  ["sensible", "vernünftig", 2],
  ["sensitive", "empfindlich, sensibel", 2],
  ["handy", "praktisch, griffbereit", 2],
  ["ordinary", "gewöhnlich", 2],
  ["sufficient", "ausreichend", 3],
  ["awkward", "unangenehm, unbeholfen", 3],
  ["eager", "eifrig, begierig", 3],
  ["vivid", "lebhaft, lebendig", 3],
  ["ambiguous", "mehrdeutig, zweideutig", 3],
  ["reluctant", "widerwillig, zögerlich", 3],
  ["inevitable", "unvermeidlich", 3],
  ["thorough", "gründlich", 3],
  ["tedious", "mühsam, langwierig", 3],
  ["resilient", "widerstandsfähig, belastbar", 3],
  ["meticulous", "akribisch, peinlich genau", 3],
  ["gullible", "leichtgläubig", 3],
  ["ubiquitous", "allgegenwärtig", 3],
  ["ephemeral", "vergänglich, kurzlebig", 3],
  ["eloquent", "redegewandt, wortgewandt", 3],
  ["frugal", "sparsam, genügsam", 3],
  ["versatile", "vielseitig", 3],
  // Little words that hold sentences together (and a few false friends)
  ["actually", "eigentlich, tatsächlich", 1],
  ["although", "obwohl", 1],
  ["however", "jedoch, allerdings", 1],
  ["instead", "stattdessen", 1],
  ["almost", "fast, beinahe", 1],
  ["immediately", "sofort", 1],
  ["recently", "kürzlich, neulich", 1],
  ["eventually", "schließlich, letztendlich", 2],
  ["meanwhile", "inzwischen, währenddessen", 2],
  ["therefore", "deshalb, daher", 2],
  ["nevertheless", "trotzdem, dennoch", 2],
  ["besides", "außerdem", 2],
  ["rather", "eher, ziemlich", 2],
  ["hardly", "kaum", 2],
  ["apparently", "anscheinend, offenbar", 2],
  ["occasionally", "gelegentlich", 2],
  ["whereas", "wohingegen, während", 3],
  // Phrases and idioms
  ["to keep in touch", "in Kontakt bleiben", 1],
  ["to take care of", "sich kümmern um", 1],
  ["to look forward to", "sich freuen auf", 1],
  ["to give up", "aufgeben", 1],
  ["to find out", "herausfinden", 1],
  ["never mind", "macht nichts, schon gut", 1],
  ["better late than never", "besser spät als nie", 1],
  ["no wonder", "kein Wunder", 1],
  ["to get used to", "sich gewöhnen an", 2],
  ["on purpose", "absichtlich", 2],
  ["by accident", "aus Versehen, zufällig", 2],
  ["in the long run", "auf lange Sicht", 2],
  ["it's up to you", "das liegt bei dir", 2],
  ["to be in charge of", "zuständig sein für", 2],
  ["to break the ice", "das Eis brechen", 2],
  ["a piece of cake", "ein Kinderspiel", 2],
  ["to hit the nail on the head", "den Nagel auf den Kopf treffen", 2],
  ["to call it a day", "Feierabend machen", 2],
  ["to let the cat out of the bag", "die Katze aus dem Sack lassen", 2],
  ["it's raining cats and dogs", "es regnet in Strömen", 2],
  ["to sleep on it", "eine Nacht darüber schlafen", 2],
  ["to be fed up with", "die Nase voll haben von", 2],
  ["under the weather", "angeschlagen, nicht ganz fit", 3],
  ["once in a blue moon", "alle Jubeljahre", 3],
  ["to beat around the bush", "um den heißen Brei herumreden", 3],
  ["to cost an arm and a leg", "ein Vermögen kosten", 3],
  ["to pull someone's leg", "jemanden auf den Arm nehmen", 3],
  ["the last straw", "der Tropfen, der das Fass zum Überlaufen bringt", 3],
  ["to have butterflies in one's stomach", "ein flaues Gefühl im Magen haben (vor Aufregung)", 3],
  ["to take for granted", "für selbstverständlich halten", 3],
  ["to make ends meet", "über die Runden kommen", 3],
  ["to go Dutch", "getrennt bezahlen", 3],
];

export interface VocabWord {
  en: string;
  de: string;
  level: 1 | 2 | 3;
}
export const VOCAB: readonly VocabWord[] = V.map(([en, de, level]) => ({ en, de, level }));
const VOCAB_BY_EN = new Map(VOCAB.map((word) => [word.en, word]));
/** The order new words come in: mostly easy ones first, mixed. */
const VOCAB_ORDER: readonly VocabWord[] = (() => {
  const random = seeded(11);
  return VOCAB.map((word) => ({ word, key: word.level + random() * 1.6 }))
    .sort((a, b) => a.key - b.key)
    .map((entry) => entry.word);
})();
const LEVELS = { 1: "Basis", 2: "Mittel", 3: "Profi" } as const;

export interface LeitnerCard {
  box: number;
  due: string;
}
export interface VocabData {
  cards: Record<string, LeitnerCard>;
  /** Today's counts (a new day starts at 0). */
  day: string;
  reviewed: number;
  added: number;
  extra: number;
  goal: number;
  dir: "en" | "de";
  typing: boolean;
  streak: number;
  streakDay: string;
}
const VOCAB_START: VocabData = { cards: {}, day: "", reviewed: 0, added: 0, extra: 0, goal: 20, dir: "en", typing: false, streak: 0, streakDay: "" };
const GOALS = [10, 20, 30, 50] as const;

/** Days until a card in a box (1–5) is asked again. */
export const LEITNER_DAYS: Record<number, number> = { 1: 0, 2: 1, 3: 3, 4: 7, 5: 14 };

/** A card after an answer: known, one box up (and later again); not known, back to box 1, today. */
export function leitnerNext(card: LeitnerCard | undefined, knew: boolean, today: string): LeitnerCard {
  if (!knew) return { box: 1, due: today };
  const from = clamp(card?.box ?? 1, 1, 5);
  if (from >= 5) return { box: 5, due: addDays(today, 30) };
  const box = from + 1;
  return { box, due: addDays(today, LEITNER_DAYS[box] ?? 1) };
}

/** New words a day: half the goal, at least five. */
export const newPerDay = (goal: number) => Math.max(5, Math.round(goal / 2));

/** Today's cards: the due ones (lowest box first), then new ones up to today's share. */
export function vocabQueue(data: VocabData, today: string): string[] {
  const added = data.day === today ? data.added : 0;
  const extra = data.day === today ? data.extra : 0;
  const due = VOCAB.filter((word) => {
    const card = data.cards[word.en];
    return card !== undefined && card.due <= today;
  }).sort((a, b) => {
    const ca = data.cards[a.en]!;
    const cb = data.cards[b.en]!;
    return ca.box - cb.box || ca.due.localeCompare(cb.due);
  });
  const room = Math.max(0, newPerDay(data.goal) + extra - added);
  const fresh = VOCAB_ORDER.filter((word) => data.cards[word.en] === undefined).slice(0, room);
  return [...due, ...fresh].map((word) => word.en);
}

const ANSWER_LEAD = /^(?:der|die|das|den|dem|des|ein|eine|einen|the|a|an|to|sich)\s+/;
const tidyAnswer = (text: string) =>
  text
    .toLowerCase()
    .replace(/[.!?„“”"'’‚‘,;:…–—-]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
const dropLead = (text: string) => {
  let now = text;
  for (let i = 0; i < 3 && ANSWER_LEAD.test(now); i++) now = now.replace(ANSWER_LEAD, "");
  return now;
};

/** The ways an answer may be written: each alternative, with and without what is in brackets,
 * without articles and "to"/"sich". */
function answerForms(expected: string): Set<string> {
  const forms = new Set<string>();
  const add = (text: string) => {
    const tidy = tidyAnswer(text);
    if (!tidy) return;
    forms.add(tidy);
    forms.add(dropLead(tidy));
  };
  const variants = (text: string) => {
    add(text.replace(/[()]/g, ""));
    add(text.replace(/\([^)]*\)/g, " "));
  };
  variants(expected);
  for (const part of expected.split(",")) variants(part);
  return forms;
}

function distance(a: string, b: string): number {
  if (a === b) return 0;
  let row = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const next = [i];
    for (let j = 1; j <= b.length; j++) next[j] = Math.min(next[j - 1]! + 1, row[j]! + 1, row[j - 1]! + (a[i - 1] === b[j - 1] ? 0 : 1));
    row = next;
  }
  return row[b.length]!;
}

/** Is a typed answer right? Articles, brackets and case don't matter, a small typo is forgiven. */
export function checkAnswer(typed: string, expected: string): boolean {
  const given = dropLead(tidyAnswer(typed.replace(/[()]/g, "")));
  if (!given) return false;
  for (const form of answerForms(expected)) {
    if (form === given) return true;
    const slack = form.length >= 10 ? 2 : form.length >= 5 ? 1 : 0;
    if (slack && distance(form, given) <= slack) return true;
  }
  return false;
}

function todayOf(data: VocabData, today: string): VocabData {
  return data.day === today ? data : { ...data, day: today, reviewed: 0, added: 0, extra: 0 };
}

function VocabTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useWidgetData<VocabData>(widget.id, VOCAB_START, !preview);
  useNow(MINUTE_TICK);
  const today = todayKey();
  const due = vocabQueue(data, today).length;
  const reviewed = data.day === today ? data.reviewed : 0;
  const streak = data.streakDay === today || data.streakDay === addDays(today, -1) ? data.streak : 0;
  return (
    <TileBox className="nova-w-vocab">
      <Ring value={reviewed / Math.max(1, data.goal)} color="#34d399" size={size === "s" ? 3 : 2.9}>
        {due === 0 ? <Check size="1.1em" strokeWidth={3} /> : <b className="nova-w-num nova-w-num-small">{due > 99 ? "99+" : due}</b>}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{due ? `${due} fällig` : "Geschafft"}</b>
          <span className="nova-w-small">{streak > 1 ? `${streak} Tage am Stück` : "Vokabeln"}</span>
        </span>
      )}
    </TileBox>
  );
}
function VocabCardView({ widget, preview, keyboard }: DockWidgetProps) {
  const [stored, setData] = useWidgetData<VocabData>(widget.id, VOCAB_START, !preview);
  useNow(MINUTE_TICK);
  const today = todayKey();
  const data = todayOf(stored, today);
  // Cards not known this time come back at the end of the round.
  const [later, setLater] = useState<string[]>([]);
  const [flipped, setFlipped] = useState(false);
  const [typed, setTyped] = useState("");
  const [verdict, setVerdict] = useState<boolean | null>(null);
  const queue = vocabQueue(data, today);
  const ordered = [...queue.filter((id) => !later.includes(id)), ...later.filter((id) => queue.includes(id))];
  const current = ordered[0] ? VOCAB_BY_EN.get(ordered[0]) : undefined;
  const front = current ? (data.dir === "en" ? current.en : current.de) : "";
  const back = current ? (data.dir === "en" ? current.de : current.en) : "";

  const answer = (knew: boolean) => {
    if (!current) return;
    const id = current.en;
    setData((saved) => {
      const now = todayOf(saved, today);
      const isNew = now.cards[id] === undefined;
      const reviewed = now.reviewed + 1;
      let { streak, streakDay } = now;
      if (reviewed >= now.goal && streakDay !== today) {
        streak = streakDay === addDays(today, -1) ? streak + 1 : 1;
        streakDay = today;
      }
      return { ...now, cards: { ...now.cards, [id]: leitnerNext(now.cards[id], knew, today) }, reviewed, added: now.added + (isNew ? 1 : 0), streak, streakDay };
    });
    setLater((now) => (knew ? now.filter((x) => x !== id) : [...now.filter((x) => x !== id), id]));
    setFlipped(false);
    setTyped("");
    setVerdict(null);
  };
  const check = () => {
    if (!current || !typed.trim()) return;
    setVerdict(checkAnswer(typed, back));
    setFlipped(true);
  };
  const takeKeys = useCardKeys(preview, keyboard, (event) => {
    if (event.ctrlKey || event.altKey || event.metaKey || !current) return;
    if (!flipped && (event.code === "Space" || event.key === "Enter")) {
      event.preventDefault();
      setFlipped(true);
    } else if (flipped && (event.key === "1" || event.key === "ArrowLeft")) {
      event.preventDefault();
      answer(false);
    } else if (flipped && (event.key === "2" || event.key === "ArrowRight" || event.key === "Enter")) {
      event.preventDefault();
      answer(true);
    }
  });

  const counts = [0, 0, 0, 0, 0];
  let seen = 0;
  for (const [en, card] of Object.entries(data.cards)) {
    if (!VOCAB_BY_EN.has(en)) continue;
    seen++;
    const box = clamp(Math.round(card.box) || 1, 1, 5) - 1;
    counts[box] = (counts[box] ?? 0) + 1;
  }
  const most = Math.max(1, ...counts);
  const unseen = VOCAB.length - seen;
  const streak = data.streakDay === today || data.streakDay === addDays(today, -1) ? data.streak : 0;
  const size = front.length > 26 ? 15 : front.length > 15 ? 18 : 23;
  const backSize = back.length > 30 ? 14 : back.length > 16 ? 17 : 22;

  return (
    <div className="nova-w-card nova-w-vocab-card" onPointerDown={takeKeys}>
      <CardHead icon={Languages} title="Vokabeln">
        {streak > 0 && (
          <span className="nova-w-vocab-streak" title={`${streak} ${streak === 1 ? "Tag" : "Tage"} in Folge geschafft`}>
            <Flame size={12} /> {streak}
          </span>
        )}
        <button type="button" className="nova-w-icon-btn" aria-pressed={data.typing} aria-label="Antwort eintippen" title="Antwort eintippen" data-on={data.typing || undefined} onClick={() => setData((now) => ({ ...todayOf(now, today), typing: !now.typing }))}>
          <Keyboard size={13} />
        </button>
        <button
          type="button"
          className="nova-w-link"
          title="Richtung wechseln"
          onClick={() => {
            setData((now) => ({ ...todayOf(now, today), dir: now.dir === "en" ? "de" : "en" }));
            setFlipped(false);
            setVerdict(null);
            setTyped("");
          }}
        >
          {data.dir === "en" ? "EN → DE" : "DE → EN"}
        </button>
      </CardHead>
      {current ? (
        <>
          <button type="button" key={`${current.en}-${data.dir}`} className="nova-w-vocab-flash" data-flipped={flipped || undefined} data-verdict={verdict === null ? undefined : verdict ? "right" : "wrong"} aria-label={flipped ? `${front}: ${back}` : `${front} – umdrehen`} onClick={() => setFlipped((on) => !on)}>
            <span className="nova-w-vocab-turn">
              <span className="nova-w-vocab-face" data-side="front">
                <small>{data.dir === "en" ? "Englisch" : "Deutsch"}</small>
                <b style={{ fontSize: size }}>{front}</b>
                <em data-level={current.level}>{LEVELS[current.level]}</em>
              </span>
              <span className="nova-w-vocab-face" data-side="back">
                <small>{front}</small>
                <b style={{ fontSize: backSize }}>{back}</b>
                {verdict !== null && <em>{verdict ? "Richtig!" : "Nicht ganz"}</em>}
              </span>
            </span>
          </button>
          {data.typing && (
            <form
              className="nova-w-add nova-w-vocab-type"
              onSubmit={(event) => {
                event.preventDefault();
                if (verdict === null) check();
                else answer(verdict);
              }}
            >
              <input value={typed} placeholder={data.dir === "en" ? "Auf Deutsch …" : "In English …"} spellCheck={false} autoComplete="off" maxLength={80} data-verdict={verdict === null ? undefined : verdict ? "right" : "wrong"} onPointerDown={takeKeys} onFocus={takeKeys} onChange={(event) => setTyped(event.target.value)} />
              <button type="submit" aria-label={verdict === null ? "Prüfen" : "Weiter"} disabled={verdict === null && !typed.trim()}>
                {verdict === null ? <Check size={15} /> : <ChevronRight size={15} />}
              </button>
            </form>
          )}
          {flipped ? (
            <div className="nova-w-row nova-w-vocab-answer">
              <Btn tone={verdict === false ? "danger" : "plain"} onClick={() => answer(false)}>
                <RotateCcw size={14} /> Nochmal
              </Btn>
              <Btn tone={verdict === false ? "plain" : "primary"} onClick={() => answer(true)}>
                <Check size={14} /> Gewusst
              </Btn>
            </div>
          ) : (
            <Btn wide onClick={() => setFlipped(true)}>
              Umdrehen
            </Btn>
          )}
        </>
      ) : (
        <div className="nova-w-vocab-done">
          <span className="nova-w-vocab-done-badge">
            <Check size={26} strokeWidth={3} />
          </span>
          <b>Für heute geschafft!</b>
          <span className="nova-w-small">{data.reviewed ? `${data.reviewed} Karten wiederholt` : "Nichts mehr fällig – schön."}</span>
          {unseen > 0 && (
            <Btn onClick={() => setData((now) => ({ ...todayOf(now, today), extra: todayOf(now, today).extra + 5 }))}>
              <Plus size={14} /> 5 neue Wörter
            </Btn>
          )}
        </div>
      )}
      <div className="nova-w-vocab-progress">
        <div className="nova-w-vocab-boxes" aria-label="Lernfächer">
          {counts.map((count, i) => (
            <span key={i} title={`Fach ${i + 1}: ${count} ${count === 1 ? "Karte" : "Karten"}`}>
              <i>
                <i style={{ height: `${(count / most) * 100}%` }} data-box={i + 1} />
              </i>
              <small>{i + 1}</small>
            </span>
          ))}
          <span className="nova-w-vocab-new" title={`${unseen} Wörter noch nicht gelernt`}>
            <b>{unseen}</b>
            <small>neu</small>
          </span>
        </div>
        <div className="nova-w-vocab-goal">
          <span>
            Heute <b>{data.reviewed}</b> von {data.goal}
          </span>
          <span className="nova-w-bar">
            <i style={{ width: `${Math.min(100, (data.reviewed / Math.max(1, data.goal)) * 100)}%` }} />
          </span>
          <button type="button" className="nova-w-link" title="Tagesziel ändern" onClick={() => setData((now) => ({ ...todayOf(now, today), goal: GOALS[(GOALS.indexOf(now.goal as (typeof GOALS)[number]) + 1) % GOALS.length] ?? 20 }))}>
            Ziel {data.goal}
          </button>
        </div>
      </div>
    </div>
  );
}

export const vocabWidget = defineWidget<Record<string, unknown>>({
  kind: "vocab",
  name: "Vokabeln",
  description: "Englisch mit Karteikarten: umdrehen, „Gewusst“ oder „Nochmal“ – fünf Lernfächer sorgen für den richtigen Abstand.",
  category: "learn",
  icon: Languages,
  sizes: ["s", "m"],
  defaultSize: "m",
  defaults: {},
  keywords: "englisch lernen karteikarten wörter sprache vokabeltrainer leitner",
  cardWidth: 300,
  Tile: VocabTile,
  Card: VocabCardView,
});

// ---------------------------------------------------------------------------
// Wort des Tages: a rare or beautiful German word
// ---------------------------------------------------------------------------

export interface DayWord {
  word: string;
  article: string;
  meaning: string;
  example: string;
}

export const WORDS_OF_DAY: readonly DayWord[] = [
  { word: "Fernweh", article: "das", meaning: "Die Sehnsucht nach fernen Ländern – der Drang, einfach loszufahren und die Welt zu sehen.", example: "Jedes Mal, wenn ein Flugzeug über die Stadt zieht, packt sie das Fernweh." },
  { word: "Kummerspeck", article: "der", meaning: "Die Pfunde, die man sich aus Kummer oder Frust angefuttert hat.", example: "Nach der Trennung hat er sich ein bisschen Kummerspeck angegessen." },
  { word: "Treppenwitz", article: "der", meaning: "Die schlagfertige Antwort, die einem erst auf der Treppe nach draußen einfällt – also zu spät. Auch: eine Ironie des Schicksals.", example: "Die perfekte Antwort fiel mir erst im Bus ein – ein echter Treppenwitz." },
  { word: "Schnapsidee", article: "die", meaning: "Ein verrückter, wenig durchdachter Einfall – als wäre er nach ein paar Schnäpsen entstanden.", example: "Um vier Uhr früh zum Sonnenaufgang auf den Berg? Eine Schnapsidee – aber eine wunderbare." },
  { word: "Feierabend", article: "der", meaning: "Das Ende des Arbeitstags – und die freie Zeit, die danach beginnt.", example: "Endlich Feierabend: Laptop zu, Füße hoch." },
  { word: "Weltschmerz", article: "der", meaning: "Eine tiefe Traurigkeit über die Unvollkommenheit der Welt.", example: "Beim Blick auf die Nachrichten überkommt ihn manchmal ein leiser Weltschmerz." },
  { word: "Zugzwang", article: "der", meaning: "Eine Lage, in der man handeln muss, obwohl jeder Schritt Nachteile hat – ursprünglich aus dem Schach.", example: "Nach dem Angebot der Konkurrenz ist die Firma in Zugzwang." },
  { word: "Ohrwurm", article: "der", meaning: "Eine Melodie, die einem einfach nicht mehr aus dem Kopf geht.", example: "Seit dem Radio heute früh habe ich einen hartnäckigen Ohrwurm." },
  { word: "Schadenfreude", article: "die", meaning: "Die heimliche Freude über das Missgeschick eines anderen.", example: "Als der Angeber in die Pfütze trat, blitzte ein wenig Schadenfreude in ihren Augen." },
  { word: "Gemütlichkeit", article: "die", meaning: "Ein Gefühl von Wärme, Behaglichkeit und Zufriedenheit.", example: "Kerzen, Tee und Regen am Fenster – pure Gemütlichkeit." },
  { word: "Fingerspitzengefühl", article: "das", meaning: "Ein feines Gespür dafür, wie man mit einer heiklen Lage oder einem Menschen umgeht.", example: "Für dieses Gespräch braucht es viel Fingerspitzengefühl." },
  { word: "Torschlusspanik", article: "die", meaning: "Die Angst, im Leben etwas Wichtiges zu verpassen, bevor es zu spät ist.", example: "Kurz vor seinem Vierzigsten bekam er Torschlusspanik und kaufte ein Motorrad." },
  { word: "Verschlimmbesserung", article: "die", meaning: "Eine gut gemeinte Verbesserung, die alles nur schlimmer macht.", example: "Das neue Menü in der App ist eine echte Verschlimmbesserung." },
  { word: "Kopfkino", article: "das", meaning: "Lebhafte Bilder, die sich ganz von selbst in der Vorstellung abspielen.", example: "Als er vom Urlaub erzählte, ging bei mir sofort das Kopfkino los." },
  { word: "Backpfeifengesicht", article: "das", meaning: "Scherzhaft für ein Gesicht, das so selbstgefällig wirkt, dass man ihm am liebsten eine Ohrfeige geben würde.", example: "Der Bösewicht im Film hat ein richtiges Backpfeifengesicht." },
  { word: "Wanderlust", article: "die", meaning: "Die Lust, loszuziehen und die Welt zu Fuß zu erkunden.", example: "Mit den ersten warmen Tagen erwacht ihre Wanderlust." },
  { word: "Fremdschämen", article: "das", meaning: "Sich stellvertretend für das peinliche Verhalten eines anderen schämen.", example: "Bei der Rede des Trauzeugen war kollektives Fremdschämen angesagt." },
  { word: "Sehnsucht", article: "die", meaning: "Ein tiefes, zugleich schmerzliches und schönes Verlangen nach etwas Fernem oder Verlorenem.", example: "Ihre Briefe waren voller Sehnsucht nach dem Meer." },
  { word: "Lampenfieber", article: "das", meaning: "Die Aufregung und Nervosität vor einem Auftritt.", example: "Selbst nach zwanzig Jahren auf der Bühne hat sie noch Lampenfieber." },
  { word: "Geistesblitz", article: "der", meaning: "Ein plötzlicher, genialer Einfall.", example: "Unter der Dusche kam mir der entscheidende Geistesblitz." },
  { word: "Waldeinsamkeit", article: "die", meaning: "Das stille Gefühl, allein und geborgen im Wald zu sein – ein Lieblingswort der Romantik.", example: "Er sucht die Waldeinsamkeit, um den Kopf frei zu bekommen." },
  { word: "Luftschloss", article: "das", meaning: "Ein schöner, aber unrealistischer Plan oder Traum.", example: "Die Weltumsegelung blieb leider ein Luftschloss." },
  { word: "Kuddelmuddel", article: "das", meaning: "Ein heilloses Durcheinander.", example: "Nach dem Umzug herrschte in der Küche ein einziges Kuddelmuddel." },
  { word: "Eselsbrücke", article: "die", meaning: "Ein Merksatz oder kleiner Trick, mit dem man sich etwas leichter merkt.", example: "„Nie ohne Seife waschen“ ist eine Eselsbrücke für Norden, Osten, Süden, Westen." },
  { word: "Purzelbaum", article: "der", meaning: "Eine Rolle vorwärts über den Kopf – meist aus purer Freude.", example: "Vor Begeisterung schlug der Kleine einen Purzelbaum nach dem anderen." },
  { word: "Stelldichein", article: "das", meaning: "Ein verabredetes, oft romantisches Treffen.", example: "Die beiden hatten ein heimliches Stelldichein im Park." },
  { word: "Zeitgeist", article: "der", meaning: "Die Denkweise und Stimmung, die eine bestimmte Epoche prägt.", example: "Das Lied trifft genau den Zeitgeist." },
  { word: "Habseligkeiten", article: "die", meaning: "Die wenigen Dinge, die jemand besitzt.", example: "Er packte seine Habseligkeiten in einen alten Rucksack." },
  { word: "Schlaraffenland", article: "das", meaning: "Ein märchenhaftes Land, in dem man ohne Arbeit im Überfluss lebt.", example: "Das Frühstücksbuffet im Hotel war das reinste Schlaraffenland." },
  { word: "Wolkenkuckucksheim", article: "das", meaning: "Eine Fantasiewelt fern jeder Wirklichkeit – das Wort stammt aus einer Komödie des Aristophanes.", example: "Mit solchen Plänen lebt er in einem Wolkenkuckucksheim." },
  { word: "Sitzfleisch", article: "das", meaning: "Die Ausdauer, lange bei einer Sache sitzen zu bleiben.", example: "Für die Steuererklärung braucht man vor allem Sitzfleisch." },
  { word: "Hüftgold", article: "das", meaning: "Scherzhaft für kleine Fettpölsterchen an den Hüften.", example: "Die Weihnachtsplätzchen landen direkt als Hüftgold." },
  { word: "Erklärbär", article: "der", meaning: "Scherzhaft für jemanden, der gern und ausführlich alles erklärt – auch ungefragt.", example: "Na, spielst du wieder den Erklärbär?" },
  { word: "Gänsehaut", article: "die", meaning: "Die kleinen Hügel auf der Haut, die bei Kälte, Angst oder Rührung entstehen.", example: "Bei diesem Lied bekomme ich jedes Mal Gänsehaut." },
  { word: "Muße", article: "die", meaning: "Freie Zeit, die man in Ruhe und ohne Pflichten genießt.", example: "Im Urlaub findet sie endlich Muße zum Lesen." },
  { word: "Kleinod", article: "das", meaning: "Ein kleines, kostbares Schmuckstück – oder ein besonders schöner Ort.", example: "Das Dorf am See ist ein echtes Kleinod." },
  { word: "Geborgenheit", article: "die", meaning: "Das Gefühl, sicher, behütet und angenommen zu sein.", example: "In Omas Küche spürt er immer noch Geborgenheit." },
  { word: "Tausendsassa", article: "der", meaning: "Ein Mensch, der vieles kann und überall geschickt ist.", example: "Sie kocht, programmiert und spielt Cello – ein echter Tausendsassa." },
  { word: "Dreikäsehoch", article: "der", meaning: "Liebevoll scherzhaft für ein kleines Kind.", example: "Der kleine Dreikäsehoch wollte unbedingt beim Backen helfen." },
  { word: "Abendrot", article: "das", meaning: "Die rote Färbung des Himmels bei Sonnenuntergang.", example: "„Abendrot – Gutwetterbot“, sagt eine alte Bauernregel." },
  { word: "Augenmaß", article: "das", meaning: "Die Fähigkeit, ohne Messgerät gut abzuschätzen – und ein Sinn für das richtige Maß.", example: "Bei solchen Entscheidungen beweist sie viel Augenmaß." },
  { word: "Feuereifer", article: "der", meaning: "Großer Eifer und Begeisterung bei einer Sache.", example: "Die Kinder bauten mit Feuereifer an ihrer Sandburg." },
  { word: "Fisimatenten", article: "die", meaning: "Unnötige Umstände, Ausflüchte oder Unfug (nur in der Mehrzahl).", example: "Mach keine Fisimatenten und komm jetzt ins Bett!" },
  { word: "Firlefanz", article: "der", meaning: "Überflüssiger Kram, Tand – oder einfach Unsinn.", example: "Weg mit dem ganzen Firlefanz auf dem Regal!" },
  { word: "Plaudertasche", article: "die", meaning: "Jemand, der gern und viel redet – und dabei auch mal Geheimnisse ausplaudert.", example: "Erzähl ihm nichts, er ist eine Plaudertasche." },
  { word: "Zwielicht", article: "das", meaning: "Das Dämmerlicht zwischen Tag und Nacht; übertragen eine undurchsichtige Lage.", example: "Im Zwielicht sah der Wald fast verzaubert aus." },
  { word: "Ohrenschmaus", article: "der", meaning: "Etwas, das wunderschön klingt.", example: "Das Konzert gestern war ein echter Ohrenschmaus." },
  { word: "Augenschmaus", article: "der", meaning: "Ein besonders schöner Anblick.", example: "Das bunte Herbstlaub ist ein Augenschmaus." },
  { word: "Zweisamkeit", article: "die", meaning: "Die vertraute Zeit, die zwei Menschen miteinander verbringen.", example: "Sie genießen die Zweisamkeit am Kamin." },
  { word: "Wehmut", article: "die", meaning: "Eine sanfte Traurigkeit beim Gedanken an Vergangenes.", example: "Mit Wehmut denkt er an die Sommer seiner Kindheit." },
  { word: "Heimweh", article: "das", meaning: "Die Sehnsucht nach dem Zuhause.", example: "In der ersten Nacht im Ferienlager hatte sie schlimmes Heimweh." },
  { word: "Lebenskünstler", article: "der", meaning: "Jemand, der es versteht, das Leben mit Leichtigkeit und wenig Mitteln zu genießen.", example: "Wenig Geld, aber jeden Tag gute Laune – ein echter Lebenskünstler." },
  { word: "Bärendienst", article: "der", meaning: "Eine gut gemeinte Hilfe, die mehr schadet als nützt.", example: "Mit seiner Ausrede hat er ihr einen Bärendienst erwiesen." },
  { word: "Schweinehund", article: "der", meaning: "Meist der „innere Schweinehund“: die eigene Bequemlichkeit, die einen von guten Vorsätzen abhält.", example: "Heute habe ich meinen inneren Schweinehund besiegt und war joggen." },
  { word: "Sommerfrische", article: "die", meaning: "Ein Erholungsaufenthalt auf dem Land oder in den Bergen im Sommer – ein schönes altes Wort.", example: "Früher fuhr die Familie jedes Jahr zur Sommerfrische an den See." },
  { word: "Kauderwelsch", article: "das", meaning: "Eine wirre, unverständliche Sprache oder Ausdrucksweise.", example: "Die Anleitung ist ein Kauderwelsch aus drei Sprachen." },
  { word: "Fernsicht", article: "die", meaning: "Die klare Sicht weit in die Ferne.", example: "Bei Föhn hat man von hier oben eine herrliche Fernsicht." },
  { word: "Hagestolz", article: "der", meaning: "Veraltet für einen älteren, eingefleischten Junggesellen.", example: "Der alte Hagestolz lebte allein mit seinen drei Katzen." },
  { word: "Kabbelei", article: "die", meaning: "Ein harmloser kleiner Streit, oft eher zum Spaß.", example: "Die Geschwister haben ihre tägliche Kabbelei ums Badezimmer." },
  { word: "Tohuwabohu", article: "das", meaning: "Ein völliges Durcheinander – das Wort kommt aus dem Hebräischen der Schöpfungsgeschichte.", example: "Nach der Party herrschte in der Küche ein einziges Tohuwabohu." },
  { word: "Glückspilz", article: "der", meaning: "Jemand, der oft und unverhofft Glück hat.", example: "Schon wieder gewonnen? Du Glückspilz!" },
  { word: "Pechvogel", article: "der", meaning: "Jemand, dem ständig Missgeschicke passieren.", example: "Der Pechvogel hat sich gleich am ersten Urlaubstag den Fuß verstaucht." },
  { word: "Nestwärme", article: "die", meaning: "Die Geborgenheit und Zuwendung in der Familie.", example: "Kinder brauchen vor allem Nestwärme." },
  { word: "Morgengrauen", article: "das", meaning: "Der Beginn der Dämmerung am frühen Morgen.", example: "Wir brachen im Morgengrauen zur Wanderung auf." },
  { word: "Mumpitz", article: "der", meaning: "Unsinn, dummes Zeug.", example: "Das ist doch alles Mumpitz!" },
  { word: "Flausen", article: "die", meaning: "Verrückte Ideen und Unsinn im Kopf (meist in der Mehrzahl).", example: "Der Junge hat nur Flausen im Kopf." },
  { word: "Wonneproppen", article: "der", meaning: "Ein pausbäckiges, fröhliches Kleinkind.", example: "Das Baby ist ein richtiger Wonneproppen." },
  { word: "Hirngespinst", article: "das", meaning: "Eine unrealistische, eingebildete Vorstellung.", example: "Die angebliche Verschwörung ist ein reines Hirngespinst." },
  { word: "Lichtung", article: "die", meaning: "Eine baumfreie, helle Stelle mitten im Wald.", example: "Auf der Lichtung grasten zwei Rehe." },
  { word: "Mitbringsel", article: "das", meaning: "Ein kleines Geschenk, das man von einer Reise oder zu einem Besuch mitbringt.", example: "Aus Italien gab es als Mitbringsel Olivenöl." },
  { word: "Zungenbrecher", article: "der", meaning: "Ein Satz, der sich nur schwer schnell und fehlerfrei aussprechen lässt.", example: "„Fischers Fritz fischt frische Fische“ ist ein bekannter Zungenbrecher." },
  { word: "Siebensachen", article: "die", meaning: "Die persönlichen Dinge, die man bei sich hat (Mehrzahl).", example: "Pack deine Siebensachen, wir fahren gleich los!" },
  { word: "Dämmerstunde", article: "die", meaning: "Die stille Zeit in der Abenddämmerung, bevor man das Licht anknipst.", example: "In der Dämmerstunde erzählte Opa am liebsten Geschichten." },
  { word: "Wechselbad", article: "das", meaning: "Eigentlich ein Bad abwechselnd in warmem und kaltem Wasser – meist im Bild „Wechselbad der Gefühle“.", example: "Das Elfmeterschießen war ein Wechselbad der Gefühle." },
  { word: "Schlummertrunk", article: "der", meaning: "Ein Getränk, das man vor dem Schlafengehen genießt.", example: "Zum Abschluss des Abends gab es noch einen Schlummertrunk." },
  { word: "Herzensangelegenheit", article: "die", meaning: "Etwas, das einem ganz besonders am Herzen liegt.", example: "Der Tierschutz ist ihr eine Herzensangelegenheit." },
  { word: "Sammelsurium", article: "das", meaning: "Eine bunte, ungeordnete Ansammlung verschiedenster Dinge.", example: "Auf dem Dachboden fand sich ein Sammelsurium alter Schätze." },
  { word: "Gretchenfrage", article: "die", meaning: "Eine direkte Gewissensfrage, die den Kern der Sache trifft – nach Gretchen in Goethes „Faust“.", example: "Und jetzt die Gretchenfrage: Wer soll das bezahlen?" },
  { word: "Morgenmuffel", article: "der", meaning: "Jemand, der morgens nach dem Aufstehen schlecht gelaunt und wortkarg ist.", example: "Sprich ihn vor dem ersten Kaffee nicht an – er ist ein Morgenmuffel." },
  { word: "Erbsenzähler", article: "der", meaning: "Ein übertrieben kleinlicher, pedantischer Mensch.", example: "Unser Buchhalter ist ein echter Erbsenzähler." },
];

const gcd = (a: number, b: number): number => (b === 0 ? a : gcd(b, a % b));
/** A step through the list that reaches every word before one comes again. */
const WORD_STEP = [37, 41, 43, 47, 53, 59, 61].find((step) => gcd(step, WORDS_OF_DAY.length) === 1) ?? 1;

/** The word of a day (`offset`: how many times "Noch eins" was pressed). */
export function wordOfDay(day: number, offset = 0): DayWord {
  return WORDS_OF_DAY[mod(day * WORD_STEP + offset, WORDS_OF_DAY.length)]!;
}

function useWordOfDay({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<{ day: number; offset: number }>(widget.id, { day: dayNumber(), offset: 0 }, !preview);
  useNow(15 * MINUTE_TICK);
  const day = dayNumber();
  const offset = data.day === day ? data.offset : 0;
  return { word: wordOfDay(day, offset), offset, next: () => setData({ day, offset: offset + 1 }) };
}

/** A word as big as `largest`, smaller when it is long, so it fits on one line of `room` (in the
 * same unit; a letter of the serif is about 0.6 of its size wide). */
const wordSize = (word: string, largest: number, room: number) => Math.min(largest, room / (word.length * 0.6));

function WordDayTile(props: DockWidgetProps) {
  const { word } = useWordOfDay(props);
  const { size } = props;
  return (
    <TileBox className="nova-w-wordday">
      {size === "s" ? (
        <span className="nova-w-wordday-book">
          <BookOpen size="1.45em" strokeWidth={2} />
        </span>
      ) : (
        <span className="nova-w-stack nova-w-wordday-stack">
          <b className="nova-w-wordday-tile-word" lang="de" style={{ fontSize: `${wordSize(word.word, size === "l" ? 1.3 : 1.18, size === "l" ? 13 : 7.9).toFixed(2)}em` }}>
            {word.word}
          </b>
          <span className="nova-w-small">{size === "l" ? `${word.article} · Wort des Tages` : "Wort des Tages"}</span>
        </span>
      )}
    </TileBox>
  );
}

function WordDayCard(props: DockWidgetProps) {
  const { word, offset, next } = useWordOfDay(props);
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  const copy = async () => {
    if (!(await copyText(`${word.article} ${word.word} – ${word.meaning}`, props.preview ? undefined : props.keyboard))) return;
    setCopied(true);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), 1300);
  };
  const date = new Date().toLocaleDateString("de-DE", { day: "numeric", month: "long" });
  return (
    <div className="nova-w-card nova-w-wordday-card">
      <CardHead icon={BookOpen} title="Wort des Tages">
        <span>{offset > 0 ? `${offset + 1}. Wort heute` : date}</span>
        <button type="button" className="nova-w-icon-btn" aria-label="Wort kopieren" onClick={() => void copy()}>
          {copied ? <Check size={13} /> : <Copy size={13} />}
        </button>
      </CardHead>
      <div key={word.word} className="nova-w-wordday-hero" lang="de">
        <span className="nova-w-wordday-article">{word.article}</span>
        <b className="nova-w-wordday-word" style={{ fontSize: Math.round(wordSize(word.word, 34, 232)) }}>
          {word.word}
        </b>
        <p className="nova-w-wordday-meaning">{word.meaning}</p>
        <p className="nova-w-wordday-example">{word.example}</p>
      </div>
      <Btn onClick={next}>
        <RefreshCw size={14} /> Noch eins
      </Btn>
    </div>
  );
}

export const wordDayWidget = defineWidget<Record<string, unknown>>({
  kind: "wordday",
  name: "Wort des Tages",
  description: "Jeden Tag ein seltenes oder schönes deutsches Wort – mit Erklärung und Beispielsatz.",
  category: "learn",
  icon: BookOpen,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "deutsch sprache wort bedeutung lernen fernweh wortschatz",
  cardWidth: 296,
  Tile: WordDayTile,
  Card: WordDayCard,
});
