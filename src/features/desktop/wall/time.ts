import { useEffect, useState } from "react";

/** The time now, again at every full minute (or second): nothing wakes up in between. */
export function useClock(seconds = false, active = true): Date {
  const [, turn] = useState(0);
  useEffect(() => {
    if (!active) return;
    const step = seconds ? 1000 : 60_000;
    let timer: ReturnType<typeof setTimeout>;
    const next = () => {
      // A little after the full minute: timers may come a hair early.
      timer = setTimeout(() => {
        turn((n) => n + 1);
        next();
      }, step - (Date.now() % step) + 15);
    };
    next();
    return () => clearTimeout(timer);
  }, [seconds, active]);
  return new Date();
}

export const two = (n: number) => String(n).padStart(2, "0");
export const dateText = (at: Date) => at.toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long" });
export const weekdayText = (at: Date) => at.toLocaleDateString("de-DE", { weekday: "long" });
/** "Mi, 16. Dezember": where the weather stands beside it. */
export const shortDateText = (at: Date) => `${at.toLocaleDateString("de-DE", { weekday: "short" }).replace(".", "")}, ${dayText(at)}`;
export const dayText = (at: Date) => at.toLocaleDateString("de-DE", { day: "numeric", month: "long" });
/** How much of the day has gone by, 0 to 1. */
export const dayShare = (at: Date) => (at.getHours() * 60 + at.getMinutes()) / 1440;

export function greetingOf(hour: number): string {
  if (hour < 5) return "Gute Nacht";
  if (hour < 11) return "Guten Morgen";
  if (hour < 18) return "Guten Tag";
  return "Guten Abend";
}

// ---------------------------------------------------------------------------
// The word clock: a board of letters, the time lit in it
// ---------------------------------------------------------------------------

export const WORD_BOARD = ["ESNISTOFÜNF", "ZEHNZWANZIG", "VIERTELNOVA", "NACHLIVORTE", "HALBAEINSKO", "ZWEIDREIELF", "VIERSFÜNFOT", "SECHSAACHTE", "SIEBENZWÖLF", "ZEHNEUNOUHR"] as const;

/** Where each word is: row, first letter, length. "FÜNF·" and "ZEHN·" are the minutes. */
const WORD_PLACES: Record<string, readonly [number, number, number]> = {
  ES: [0, 0, 2],
  IST: [0, 3, 3],
  "FÜNF·": [0, 7, 4],
  "ZEHN·": [1, 0, 4],
  ZWANZIG: [1, 4, 7],
  VIERTEL: [2, 0, 7],
  NACH: [3, 0, 4],
  VOR: [3, 6, 3],
  HALB: [4, 0, 4],
  EIN: [4, 5, 3],
  EINS: [4, 5, 4],
  ZWEI: [5, 0, 4],
  DREI: [5, 4, 4],
  ELF: [5, 8, 3],
  VIER: [6, 0, 4],
  FÜNF: [6, 5, 4],
  SECHS: [7, 0, 5],
  ACHT: [7, 6, 4],
  SIEBEN: [8, 0, 6],
  ZWÖLF: [8, 6, 5],
  NEUN: [9, 3, 4],
  ZEHN: [9, 0, 4],
  UHR: [9, 8, 3],
};

/** The lit letters ("row:column") for these words. */
export function litLetters(words: readonly string[]): Set<string> {
  const lit = new Set<string>();
  for (const word of words) {
    const place = WORD_PLACES[word];
    if (place) for (let i = 0; i < place[2]; i++) lit.add(`${place[0]}:${place[1] + i}`);
  }
  return lit;
}
