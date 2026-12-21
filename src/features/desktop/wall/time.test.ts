import { describe, expect, it } from "vitest";
import { timeWords } from "@/features/dock/widgets/builtin/clocks";
import { dayShare, greetingOf, litLetters, WORD_BOARD } from "./time";

/** What one reads on the board, in order. */
function read(hours: number, minutes: number): string {
  const lit = litLetters(timeWords(hours, minutes));
  return WORD_BOARD.map((row, r) => [...row].map((letter, c) => (lit.has(`${r}:${c}`) ? letter : " ")).join(""))
    .join(" ")
    .trim()
    .split(/\s+/)
    .join(" ");
}

describe("the word clock", () => {
  it("has a full board", () => {
    expect(WORD_BOARD.map((row) => [...row].length)).toEqual(Array(10).fill(11));
  });

  it("reads as one says the time", () => {
    expect(read(1, 0)).toBe("ES IST EIN UHR");
    expect(read(10, 30)).toBe("ES IST HALB ELF");
    expect(read(15, 25)).toBe("ES IST FÜNF VOR HALB VIER");
    expect(read(23, 57)).toBe("ES IST FÜNF VOR ZWÖLF");
  });

  it("finds every word on the board at every time of the day, in reading order", () => {
    for (let hour = 0; hour < 24; hour++) {
      for (let minute = 0; minute < 60; minute += 5) {
        expect(read(hour, minute)).toBe(
          timeWords(hour, minute)
            .map((word) => word.replace("·", ""))
            .join(" "),
        );
      }
    }
  });
});

it("greets by the hour", () => {
  expect([3, 8, 13, 20].map(greetingOf)).toEqual(["Gute Nacht", "Guten Morgen", "Guten Tag", "Guten Abend"]);
  expect(dayShare(new Date(2026, 0, 1, 12, 0))).toBe(0.5);
});
