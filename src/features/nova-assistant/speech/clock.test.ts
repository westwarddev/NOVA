import { describe, expect, it, vi } from "vitest";
import { DEFAULT_MS_PER_CHAR, SpeechClock } from "./clock";

describe("the speaking clock", () => {
  it("knows nothing until something is said", () => {
    expect(new SpeechClock().read(1000)).toBeNull();
  });

  it("leaves the end open while the reply is still coming in", () => {
    const clock = new SpeechClock();
    clock.handed(40);
    clock.scheduled(40, 1000, 2000);
    expect(clock.read(1500)).toEqual({ startedAt: 1000, endsAt: null });
  });

  it("ends when the last piece ends, once all of the reply is with the voice", () => {
    const clock = new SpeechClock();
    clock.handed(40);
    clock.scheduled(40, 1000, 2000);
    clock.handed(20);
    clock.scheduled(20, 3000, 1000);
    clock.finish();
    expect(clock.read(1500)).toEqual({ startedAt: 1000, endsAt: 4000 });
  });

  it("adds what is still being made into sound, at the pace measured so far", () => {
    const clock = new SpeechClock();
    clock.handed(50);
    clock.scheduled(50, 1000, 2500); // 50 ms a character
    clock.handed(30); // not on the timeline yet
    clock.finish();
    // 1000 + 2500, plus 30 × 50 ms
    expect(clock.read(1200)!.endsAt).toBe(5000);
  });

  it("guesses a usual pace for voices that don't say how long a piece lasts", () => {
    const clock = new SpeechClock();
    clock.handed(100);
    clock.scheduled(100, 0);
    clock.finish();
    expect(clock.read(0)!.endsAt).toBe(Math.round((100 * DEFAULT_MS_PER_CHAR) / 100) * 100);
  });

  it("starts over and tells its listeners", () => {
    const clock = new SpeechClock();
    const told = vi.fn();
    clock.subscribe(told);
    clock.scheduled(10, 0, 500);
    clock.reset();
    expect(clock.read(0)).toBeNull();
    expect(told).toHaveBeenCalledTimes(2);
    // Nothing to reset: nobody is bothered.
    clock.reset();
    expect(told).toHaveBeenCalledTimes(2);
  });
});
