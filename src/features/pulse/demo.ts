import { BANDS, type PulseFrame } from "./motion";
import type { Pulse } from "./stage";

const BEAT = 60_000 / 128;

/** A made-up frame for a moment in a made-up song: a kick on every beat, a hat between. */
export function demoFrame(now: number, previous: number): PulseFrame {
  const sinceBeat = (now % BEAT) / 1000;
  const sinceHat = ((now + BEAT / 2) % BEAT) / 1000;
  const bass = Math.exp(-sinceBeat * 6.5);
  const hat = Math.exp(-sinceHat * 14);
  const seconds = now / 1000;
  const bands = Array.from({ length: BANDS }, (_, index) => {
    const place = index / (BANDS - 1);
    const low = bass * Math.max(0, 1 - place * 5);
    const melody = 0.5 + 0.5 * Math.sin(seconds * 2.3 + index * 0.42) * Math.sin(seconds * 0.7 + index * 0.13);
    const mid = place > 0.1 && place < 0.75 ? (0.18 + 0.42 * melody) * (0.55 + 0.45 * bass) : 0;
    const high = place >= 0.6 ? hat * 0.55 * (0.5 + 0.5 * Math.random()) : 0;
    return Math.min(1, low + mid + high + 0.03 * Math.random());
  });
  return { bands, bass, beat: Math.floor(now / BEAT) !== Math.floor(previous / BEAT) };
}

/**
 * Feeds the overlay made-up sound, for a look without the desktop app. `?demo=quiet` sends
 * nothing (the breathing), and the page event `pulse-demo-bye` plays the goodbye.
 */
export function runDemo(pulse: Pulse): void {
  window.addEventListener("pulse-demo-bye", () => pulse.bye());
  if (new URLSearchParams(window.location.search).get("demo") === "quiet") return;
  let previous = performance.now();
  window.setInterval(() => {
    const now = performance.now();
    pulse.frame(demoFrame(now, previous));
    previous = now;
  }, 16);
}
