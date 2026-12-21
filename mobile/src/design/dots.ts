// Big numbers as dots, like on a display (Kiln). Five columns by seven rows per digit;
// drawn as one path, so even a running countdown is a single shape.

const DIGITS: Record<string, readonly string[]> = {
  "0": ["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
  "1": ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
  "2": ["01110", "10001", "00001", "00110", "01000", "10000", "11111"],
  "3": ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
  "4": ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
  "5": ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
  "6": ["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
  "7": ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
  "8": ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
  "9": ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
  ":": ["0", "0", "1", "0", "1", "0", "0"],
  " ": ["00", "00", "00", "00", "00", "00", "00"],
};

const RADIUS = 0.4;

const dot = (x: number, y: number) => `M${(x + 0.5 - RADIUS).toFixed(2)} ${y + 0.5}a${RADIUS} ${RADIUS} 0 1 0 ${RADIUS * 2} 0a${RADIUS} ${RADIUS} 0 1 0 ${-RADIUS * 2} 0`;

export interface Dots {
  width: number;
  height: number;
  lit: string;
  /** The dots that are off, as faint as on a real display. */
  unlit: string;
}

/** `null` for anything but digits, colons and spaces: that stays type. */
export function dotsFor(value: string): Dots | null {
  if (!value || [...value].some((c) => !DIGITS[c])) return null;
  let left = 0;
  let lit = "";
  let unlit = "";
  for (const c of value) {
    const rows = DIGITS[c]!;
    rows.forEach((row, y) => {
      [...row].forEach((on, x) => {
        if (on === "1") lit += dot(left + x, y);
        else if (c !== ":" && c !== " ") unlit += dot(left + x, y);
      });
    });
    left += rows[0]!.length + 1;
  }
  return { width: left - 1, height: 7, lit, unlit };
}
