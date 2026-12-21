/**
 * The maths of the pulse overlay: no canvas and no clock of its own, so every part of the
 * motion can be checked by itself. Lengths are in CSS pixels, times in milliseconds.
 */

/** How many bands a frame carries, from low to high sound. */
export const BANDS = 48;

/** What the desktop app sends about sixty times a second (event `pulse:frame`). */
export interface PulseFrame {
  bands: number[];
  bass: number;
  beat: boolean;
}

export function clamp01(value: number): number {
  return Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
}

/** A frame as it arrives may be short, long or broken: this is always BANDS values in 0..1. */
export function cleanBands(bands: unknown): number[] {
  const given = Array.isArray(bands) ? bands : [];
  return Array.from({ length: BANDS }, (_, index) => clamp01(Number(given[index] ?? 0)));
}

/**
 * One step of a value following its target: up fast, down softly. The step depends on the
 * time that passed, not on how many pictures were drawn, so 60 Hz and 144 Hz move alike.
 */
export function follow(current: number, target: number, elapsed: number, attack = 26, release = 230): number {
  const pace = target > current ? attack : release;
  return current + (target - current) * (1 - Math.exp(-Math.max(0, elapsed) / pace));
}

/**
 * The level at a place along an edge (`along` runs 0..1 from one end to the other): low
 * sound sits in the middle, high sound at both ends, and neighbours blend into each other.
 */
export function levelAt(levels: ArrayLike<number>, along: number): number {
  const last = levels.length - 1;
  if (last < 0) return 0;
  const place = Math.min(1, Math.abs(clamp01(along) - 0.5) * 2) * last;
  const low = Math.floor(place);
  const high = Math.min(last, low + 1);
  const blend = place - low;
  return (levels[low] ?? 0) * (1 - blend) + (levels[high] ?? 0) * blend;
}

/** The jump on a bass hit: a spring that is knocked towards the middle and swings back. */
export interface Kick {
  /** How far it is out: about 1 at the top of a full hit, a little below 0 on the way back. */
  value: number;
  /** Per second. */
  velocity: number;
}

export const REST: Kick = { value: 0, velocity: 0 };

const KNOCK = 22;
const STIFFNESS = 170;
const DAMPING = 15;

/** A bass hit of a strength in 0..1 knocks the spring. */
export function hit(kick: Kick, strength: number): Kick {
  return { value: kick.value, velocity: kick.velocity + KNOCK * clamp01(strength) };
}

/** Lets the spring move for `elapsed` ms, in small steps so a slow picture can't blow it up. */
export function stepKick(kick: Kick, elapsed: number): Kick {
  let { value, velocity } = kick;
  let left = Math.min(Math.max(0, elapsed), 250) / 1000;
  while (left > 0) {
    const step = Math.min(left, 0.004);
    velocity += (-STIFFNESS * value - DAMPING * velocity) * step;
    value += velocity * step;
    left -= step;
  }
  if (Math.abs(value) < 0.0005 && Math.abs(velocity) < 0.005) return REST;
  return { value, velocity };
}

/** How an edge is drawn: how far a full spike goes and how far a hit throws the spikes. */
export interface EdgeShape {
  /** Share of the screen (across the edge) a spike at full level takes. */
  share: number;
  /** Share of the screen a full hit adds to a loud spike. */
  jump: number;
}

export const SIDE: EdgeShape = { share: 0.2, jump: 0.11 };
export const CAP: EdgeShape = { share: 0.075, jump: 0.03 };

/**
 * How long a spike is, in px from the edge. A hit throws every spike towards the middle,
 * the loud ones furthest, and on the swing back they are a little shorter than at rest.
 */
export function spikeLength(level: number, kick: number, span: number, shape: EdgeShape): number {
  const sound = clamp01(level);
  const stretch = Math.max(0.6, 1 + 0.35 * kick);
  const thrown = Math.max(0, kick) * (0.35 + 0.65 * Math.sqrt(sound));
  return Math.max(0, span * (shape.share * sound * stretch + shape.jump * thrown));
}

/**
 * The mark a spike leaves where it reached furthest: it stays out for a moment and then
 * falls back at a steady pace (a share of the screen per second), never below the spike.
 */
export function settle(mark: number, length: number, elapsed: number, span: number, pace = 0.2): number {
  return Math.max(length, mark - span * pace * (Math.max(0, elapsed) / 1000));
}

/**
 * The entrance: 0 at the start, 1 at `peak` seconds, then gone within about a second.
 * The spikes shoot in once and fall back to what the sound gives them.
 */
export function surge(seconds: number, peak = 0.16): number {
  if (seconds <= 0) return 0;
  const x = seconds / peak;
  return x * Math.exp(1 - x);
}

export function easeOutCubic(t: number): number {
  const x = 1 - clamp01(t);
  return 1 - x * x * x;
}

export function easeInCubic(t: number): number {
  const x = clamp01(t);
  return x * x * x;
}

/** With no sound: a slow swell that wanders along the edge, 0..1. */
export function breath(along: number, seconds: number): number {
  return 0.5 + 0.25 * Math.sin(seconds * 0.9 + along * 7) + 0.25 * Math.sin(seconds * 0.53 - along * 13);
}

/** The same "random" number for the same spike every time, 0..1: no flicker between pictures. */
export function grain(index: number): number {
  const x = Math.sin(index * 12.9898) * 43758.5453;
  return x - Math.floor(x);
}

/** How many spikes fit an edge of this length. */
export function spikeCount(length: number, pitch: number): number {
  return Math.min(260, Math.max(24, Math.round(length / pitch)));
}

/**
 * One edge as separate blades, each a triangle standing on the edge with a gap to its
 * neighbours. Four numbers a blade: where its base starts along the edge, how far its tip
 * reaches, where the tip is along the edge, where its base ends. `fill` is the share of its
 * slot a base takes. `out` is reused when it has the right size, so drawing makes no garbage.
 */
export function blades(lengths: ArrayLike<number>, edge: number, fill = 0.8, out?: Float32Array): Float32Array {
  const spikes = lengths.length;
  const points = out && out.length === spikes * 4 ? out : new Float32Array(spikes * 4);
  const pitch = edge / Math.max(1, spikes);
  const half = (pitch * clamp01(fill)) / 2;
  for (let index = 0; index < spikes; index++) {
    const middle = (index + 0.5) * pitch;
    const at = index * 4;
    points[at] = middle - half;
    points[at + 1] = lengths[index] ?? 0;
    points[at + 2] = middle;
    points[at + 3] = middle + half;
  }
  return points;
}
