import { parseHex } from "@/design/color";
import type { PulseColors } from "./colors";
import { BANDS, blades, breath, CAP, clamp01, cleanBands, easeInCubic, easeOutCubic, type EdgeShape, follow, grain, hit, type Kick, levelAt, type PulseFrame, REST, settle, SIDE, spikeCount, spikeLength, stepKick, surge } from "./motion";

/** Without a frame for this long the sound counts as gone (ms). */
const STALE = 350;
/** The entrance takes this long to be fully there (s); the surge on top lasts about a second. */
const ENTER = 0.45;
/** The goodbye (ms): the desktop app closes the window 700 ms after `pulse:bye`. */
const LEAVE = 520;
/** How wide a blade's slot is along its edge (px), and how much of it the blade fills. */
const SIDE_PITCH = 15;
const CAP_PITCH = 20;
const FILL = 0.74;

type Rgb = readonly [number, number, number];

interface Ink {
  accent: Rgb;
  companion: Rgb;
  /** The accent, almost white: the tips. */
  light: Rgb;
}

export interface Pulse {
  /** What the sound is doing right now. */
  frame: (frame: PulseFrame) => void;
  /** Plays the goodbye; afterwards nothing is drawn any more. */
  bye: () => void;
  recolor: (colors: PulseColors) => void;
  stop: () => void;
}

function inkOf(colors: PulseColors): Ink {
  const rgb = (hex: string): Rgb => {
    const { r, g, b } = parseHex(hex);
    return [r, g, b];
  };
  const accent = rgb(colors.accent);
  return { accent, companion: rgb(colors.companion), light: [0, 1, 2].map((channel) => Math.round(accent[channel]! + (255 - accent[channel]!) * 0.82)) as unknown as Rgb };
}

const paint = ([r, g, b]: Rgb, alpha: number) => `rgba(${r},${g},${b},${clamp01(alpha).toFixed(3)})`;

/**
 * The overlay itself: blades that stand on the screen's edges and grow towards the middle
 * with the sound, low tones in the middle of an edge and high ones at its ends. On a bass
 * hit they all jump inwards and swing back, and the edge flares. Behind them a faint copy
 * stays where they reached furthest and sinks back. One canvas, one picture per display
 * frame, three fills an edge. `calm` (the system asks for less motion) keeps the blades and
 * drops the jump to a nudge.
 */
export function createPulse(canvas: HTMLCanvasElement, colors: PulseColors, options: { calm?: boolean } = {}): Pulse {
  const found = canvas.getContext("2d");
  if (!found) throw new Error("NOVA pulse: this window can't draw");
  const context: CanvasRenderingContext2D = found;
  const calm = options.calm ?? false;

  let ink = inkOf(colors);
  const target = new Float32Array(BANDS);
  const levels = new Float32Array(BANDS);
  let bassTarget = 0;
  let bass = 0;
  let kick: Kick = REST;
  /** 1 while nothing plays: the edges breathe. */
  let idle = 1;
  let lastFrame = Number.NEGATIVE_INFINITY;
  let leavingAt: number | null = null;
  const started = performance.now();
  let last = started;
  let request = 0;
  let stopped = false;

  let width = 0;
  let height = 0;
  let ratio = 1;
  let sideLengths = new Float32Array(0);
  let capLengths = new Float32Array(0);
  /** Where each blade reached furthest lately: the faint copy behind it. */
  let sideMarks = new Float32Array(0);
  let capMarks = new Float32Array(0);
  let sideShape = new Float32Array(0);
  let capShape = new Float32Array(0);

  const resize = () => {
    ratio = Math.min(2, window.devicePixelRatio || 1);
    width = window.innerWidth;
    height = window.innerHeight;
    canvas.width = Math.max(1, Math.round(width * ratio));
    canvas.height = Math.max(1, Math.round(height * ratio));
    sideLengths = new Float32Array(spikeCount(height, SIDE_PITCH));
    capLengths = new Float32Array(spikeCount(width, CAP_PITCH));
    sideMarks = new Float32Array(sideLengths.length);
    capMarks = new Float32Array(capLengths.length);
    sideShape = new Float32Array(sideLengths.length * 4);
    capShape = new Float32Array(capLengths.length * 4);
  };

  /** The length of every blade of one edge, for this moment. */
  const measure = (out: Float32Array, span: number, shape: EdgeShape, seconds: number, rush: number, presence: number) => {
    const count = out.length;
    for (let index = 0; index < count; index++) {
      const along = (index + 0.5) / count;
      // Lifted a little, so sound at an everyday level already reaches well into the screen.
      const sound = levelAt(levels, along) ** 0.7;
      const swell = idle * (0.05 + 0.07 * breath(along, seconds));
      const entrance = rush * (0.5 + 0.7 * grain(index));
      out[index] = (spikeLength(Math.max(sound, swell), kick.value, span, shape) + span * shape.share * 1.25 * entrance) * presence;
    }
  };

  /** One path of all the blades of an edge; a blade too short to see is left out. */
  const trace = (shape: Float32Array) => {
    context.beginPath();
    for (let at = 0; at < shape.length; at += 4) {
      const reach = shape[at + 1]!;
      if (reach < 1.5) continue;
      // The base sits a little behind the edge, so no seam shows there.
      context.moveTo(-2, shape[at]!);
      context.lineTo(reach, shape[at + 2]!);
      context.lineTo(-2, shape[at + 3]!);
      context.closePath();
    }
  };

  /**
   * Draws one edge in its own frame: x runs from the edge inwards, y along the edge. The
   * caller has turned the canvas so that this fits the edge it means.
   */
  const edge = (lengths: Float32Array, marks: Float32Array, shape: Float32Array, along: number, span: number, kind: EdgeShape, presence: number, weight: number) => {
    const out = Math.max(0, kick.value);
    const strength = presence * weight;
    let longest = 0;
    for (let index = 0; index < lengths.length; index++) longest = Math.max(longest, lengths[index]!);
    const reach = Math.max(span * 0.04, longest);

    // The edge itself glows: a little always, more with the bass, brightest on a hit.
    const heat = clamp01(0.1 + 0.3 * bass + 0.75 * out) * strength;
    const band = span * (0.05 + 0.05 * bass + 0.09 * out) * (kind === SIDE ? 1 : 1.5);
    const glow = context.createLinearGradient(0, 0, band, 0);
    glow.addColorStop(0, paint(ink.accent, 0.5 * heat));
    glow.addColorStop(0.35, paint(ink.accent, 0.16 * heat));
    glow.addColorStop(1, paint(ink.accent, 0));
    context.fillStyle = glow;
    context.fillRect(0, 0, band, along);

    // Behind the blades: a faint copy of where they reached furthest.
    blades(marks, along, FILL, shape);
    trace(shape);
    context.fillStyle = paint(ink.accent, 0.2 * strength);
    context.fill();

    // The blades: the accent at the edge, almost white at the tips, with a glow of their own.
    blades(lengths, along, FILL, shape);
    trace(shape);
    const blade = context.createLinearGradient(0, 0, reach, 0);
    blade.addColorStop(0, paint(ink.accent, 0.96 * strength));
    blade.addColorStop(0.55, paint(ink.companion, 0.96 * strength));
    blade.addColorStop(1, paint(ink.light, strength));
    context.fillStyle = blade;
    context.shadowColor = paint(ink.accent, 0.85 * strength);
    context.shadowBlur = (10 + 8 * bass + 22 * out) * ratio;
    context.fill();
    context.shadowColor = "transparent";
    context.shadowBlur = 0;
  };

  const clear = () => {
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.clearRect(0, 0, canvas.width, canvas.height);
  };

  const draw = (now: number) => {
    if (stopped) return;
    const elapsed = Math.min(64, Math.max(0, now - last));
    last = now;
    const seconds = (now - started) / 1000;
    const stale = now - lastFrame > STALE;

    let loudest = 0;
    for (let index = 0; index < BANDS; index++) {
      levels[index] = follow(levels[index]!, stale ? 0 : target[index]!, elapsed);
      loudest = Math.max(loudest, levels[index]!);
    }
    bass = follow(bass, stale ? 0 : bassTarget, elapsed, 20, 180);
    // Slow to settle into breathing, quick to wake when the sound returns.
    idle = follow(idle, loudest < 0.04 ? 1 : 0, elapsed, 900, 220);
    kick = stepKick(kick, elapsed);

    let presence = easeOutCubic(seconds / ENTER);
    const rush = seconds < 1.6 ? surge(seconds) : 0;
    if (leavingAt !== null) {
      const gone = (now - leavingAt) / LEAVE;
      if (gone >= 1) {
        clear();
        stopped = true;
        return;
      }
      presence *= 1 - easeInCubic(gone);
    }

    measure(sideLengths, width, SIDE, seconds, rush, presence);
    measure(capLengths, height, CAP, seconds, rush, presence);
    for (let index = 0; index < sideMarks.length; index++) sideMarks[index] = settle(sideMarks[index]!, sideLengths[index]!, elapsed, width);
    for (let index = 0; index < capMarks.length; index++) capMarks[index] = settle(capMarks[index]!, capLengths[index]!, elapsed, height);

    clear();
    // Top and bottom, quieter; then the two sides over them.
    context.setTransform(0, ratio, ratio, 0, 0, 0);
    edge(capLengths, capMarks, capShape, width, height, CAP, presence, 0.7);
    context.setTransform(0, -ratio, ratio, 0, 0, height * ratio);
    edge(capLengths, capMarks, capShape, width, height, CAP, presence, 0.7);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    edge(sideLengths, sideMarks, sideShape, height, width, SIDE, presence, 1);
    context.setTransform(-ratio, 0, 0, ratio, width * ratio, 0);
    edge(sideLengths, sideMarks, sideShape, height, width, SIDE, presence, 1);

    request = requestAnimationFrame(draw);
  };

  resize();
  window.addEventListener("resize", resize);
  request = requestAnimationFrame(draw);

  return {
    frame(next) {
      const bands = cleanBands(next?.bands);
      for (let index = 0; index < BANDS; index++) target[index] = bands[index]!;
      bassTarget = clamp01(Number(next?.bass));
      lastFrame = performance.now();
      // A bass hit knocks every blade towards the middle, harder the stronger the bass.
      if (next?.beat === true && leavingAt === null) kick = hit(kick, (0.6 + 0.4 * bassTarget) * (calm ? 0.3 : 1));
    },
    bye() {
      if (leavingAt !== null) return;
      leavingAt = performance.now();
      // One last flick towards the middle on the way out.
      kick = hit(kick, calm ? 0.15 : 0.5);
    },
    recolor(next) {
      ink = inkOf(next);
    },
    stop() {
      stopped = true;
      cancelAnimationFrame(request);
      window.removeEventListener("resize", resize);
    },
  };
}
