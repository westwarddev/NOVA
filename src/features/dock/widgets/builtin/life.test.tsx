import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DockWidget, DockWidgetSize } from "../../types";
import { forgetWidgetData, todayKey } from "../runtime";
import type { DockWidgetDefinition } from "../types";
import {
  aquariumWidget,
  birthdayIn,
  birthdaysWidget,
  birthdayWhen,
  charGroups,
  clockMinutes,
  convertUnit,
  convertWidget,
  crackTime,
  daysBetween,
  formatAmount,
  generatePassphrase,
  generatePassword,
  hoursMinutes,
  isoWeekNumber,
  leftText,
  nextBirthday,
  parseAmount,
  parseBirthday,
  passwordBits,
  passwordWidget,
  periodRange,
  periodsAt,
  type Person,
  plantState,
  plantWidget,
  progressWidget,
  seasonText,
  secureRandom,
  SIMILAR,
  snowglobeWidget,
  strengthOf,
  UNIT_KINDS,
  upcomingBirthdays,
  WORDS,
  workdaysText,
  workdayState,
  workdayWidget,
} from "./life";

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const LIFE: readonly DockWidgetDefinition[] = [progressWidget, workdayWidget, birthdaysWidget, aquariumWidget, plantWidget, snowglobeWidget, convertWidget, passwordWidget];
const propsFor = (definition: DockWidgetDefinition, size: DockWidgetSize, keyboard = vi.fn()) => {
  const widget: DockWidget = { id: `${definition.kind}-test`, kind: definition.kind, size, zone: "tail", index: 0, config: {} };
  return { widget, config: definition.defaults, setConfig: vi.fn(), size, vertical: false, preview: true, keyboard, closeCard: vi.fn() };
};
const WORK = { start: "09:00", end: "17:00", days: [1, 2, 3, 4, 5], lunch: false, lunchAt: "12:30", lunchMinutes: 30 };
const HOUR = 3_600_000;

afterEach(() => {
  vi.useRealTimers();
  forgetWidgetData();
});

describe("Fortschritt", () => {
  it("counts the week from Monday and numbers it the ISO way", () => {
    const sunday = new Date(2026, 11, 13, 12);
    const [start, end] = periodRange("week", sunday);
    expect(start).toEqual(new Date(2026, 11, 7));
    expect(end).toEqual(new Date(2026, 11, 14));
    expect(periodsAt(new Date(2026, 11, 14))[1]!.fraction).toBe(0);
    expect(periodsAt(sunday)[1]!.fraction).toBeGreaterThan(0.9);
    expect(isoWeekNumber(sunday)).toBe(50);
    expect(isoWeekNumber(new Date(2025, 11, 29))).toBe(1);
    expect(isoWeekNumber(new Date(2027, 0, 1))).toBe(53);
  });

  it("knows day, month and year, leap years included", () => {
    const evening = periodsAt(new Date(2026, 11, 13, 18));
    expect(evening[0]!.fraction).toBeCloseTo(0.75, 5);
    expect(evening[0]!.left).toBe(6 * HOUR);
    expect(evening.map((p) => p.detail)).toEqual(["Sonntag", "KW 50", "Dezember", "2026"]);
    expect(evening[3]!.of).toBe("Tag 347 von 365");
    // 2028 has 366 days and a 29-day February.
    expect(periodsAt(new Date(2028, 6, 1))[3]!.fraction).toBeCloseTo(182 / 366, 3);
    expect(periodsAt(new Date(2027, 6, 2))[3]!.fraction).toBeCloseTo(182 / 365, 3);
    expect(periodsAt(new Date(2028, 1, 15))[2]!.fraction).toBeCloseTo(14 / 29, 3);
    expect(periodsAt(new Date(2028, 11, 31))[3]!.of).toBe("Tag 366 von 366");
  });

  it("says how long is left", () => {
    expect(leftText(14 * 60_000)).toBe("noch 14 Min.");
    expect(leftText(2 * HOUR + 14 * 60_000)).toBe("noch 2 Std. 14 Min.");
    expect(leftText(5 * HOUR)).toBe("noch 5 Std.");
    expect(leftText(27 * HOUR)).toBe("noch 1 Tag 3 Std.");
    expect(leftText(3 * 24 * HOUR + 5 * HOUR)).toBe("noch 3 Tage 5 Std.");
    expect(leftText(18 * 24 * HOUR + 6 * HOUR)).toBe("noch 18 Tage");
  });
});

describe("Feierabend", () => {
  it("counts down a working day, before it and after it", () => {
    const work = workdayState(new Date(2026, 11, 14, 10, 30), WORK);
    expect(work.phase).toBe("work");
    expect(work.fraction).toBeCloseTo(1.5 / 8, 5);
    expect(work.left).toBe(6.5 * HOUR);
    expect(hoursMinutes(work.left)).toBe("6:30");
    const early = workdayState(new Date(2026, 11, 14, 8), WORK);
    expect(early).toMatchObject({ phase: "before", left: HOUR, fraction: 0 });
    const done = workdayState(new Date(2026, 11, 14, 17), WORK);
    expect(done).toMatchObject({ phase: "after", fraction: 1 });
    expect(done.next?.days).toBe(1);
    expect(hoursMinutes(83 * 60_000)).toBe("1:23");
    expect(hoursMinutes(30_000)).toBe("0:01");
  });

  it("knows weekends and free days", () => {
    const friday = workdayState(new Date(2026, 11, 18, 18), WORK);
    expect(friday.phase).toBe("after");
    expect(friday.next).toEqual({ days: 3, at: new Date(2026, 11, 21, 9).getTime() });
    expect(workdayState(new Date(2026, 11, 19, 12), WORK)).toMatchObject({ phase: "off", fraction: 0, next: { days: 2 } });
    expect(workdayState(new Date(2026, 11, 13, 12), WORK).phase).toBe("off");
    expect(workdayState(new Date(2026, 11, 13, 12), { ...WORK, days: [] }).next).toBeNull();
    expect(workdayState(new Date(2026, 11, 19, 12), { ...WORK, days: [1, 2, 3, 4, 5, 6] }).phase).toBe("work");
  });

  it("takes a lunch break and makes sense of odd times", () => {
    const lunch = { ...WORK, lunch: true };
    expect(workdayState(new Date(2026, 11, 14, 12, 40), lunch)).toMatchObject({ phase: "lunch", lunchLeft: 20 * 60_000, left: (4 * 60 + 20) * 60_000 });
    expect(workdayState(new Date(2026, 11, 14, 11), lunch)).toMatchObject({ phase: "work", lunchLeft: 90 * 60_000 });
    expect(workdayState(new Date(2026, 11, 14, 12, 40), WORK).phase).toBe("work");
    // An end before the start: eight hours later (at most midnight).
    expect(workdayState(new Date(2026, 11, 14, 23), { ...WORK, start: "22:00", end: "06:00" })).toMatchObject({ phase: "work", endMinutes: 1440 });
    expect(clockMinutes("09:30")).toBe(570);
    expect(clockMinutes("24:00")).toBe(1440);
    expect(clockMinutes("25:00")).toBeNull();
    expect(clockMinutes("")).toBeNull();
    expect(workdaysText([1, 2, 3, 4, 5])).toBe("Mo–Fr");
    expect(workdaysText([5, 1, 3])).toBe("Mo, Mi, Fr");
    expect(workdaysText([0, 1, 2, 3, 4, 5, 6])).toBe("täglich");
    expect(workdaysText([])).toBe("keine Arbeitstage");
  });
});

describe("Geburtstage", () => {
  const person = (name: string, day: number, month: number, year: number | null = null): Person => ({ id: name, name, day, month, year });

  it("put the next birthday first, today included, 29 February on the 28th in other years", () => {
    const today = new Date(2026, 11, 13, 15);
    const people = [person("Opa", 29, 2, 1948), person("Lena", 1, 1), person("Anna", 24, 12, 1990), person("Ben", 13, 12)];
    const list = upcomingBirthdays(people, today);
    expect(list.map((b) => `${b.person.name}:${b.days}`)).toEqual(["Ben:0", "Anna:11", "Lena:19", "Opa:77"]);
    expect(list[1]!.age).toBe(36);
    expect(list[3]!.date).toEqual(new Date(2027, 1, 28));
    expect(list[3]!.age).toBe(79);
    expect(nextBirthday(person("Opa", 29, 2, 1948), new Date(2028, 0, 10)).date).toEqual(new Date(2028, 1, 29));
    expect(birthdayIn({ day: 29, month: 2 }, 2100)).toEqual(new Date(2100, 1, 28));
    expect(nextBirthday(person("Gestern", 12, 12), today).date).toEqual(new Date(2027, 11, 12));
    expect(upcomingBirthdays([person("Zoe", 1, 1), person("Ali", 1, 1)], today).map((b) => b.person.name)).toEqual(["Ali", "Zoe"]);
  });

  it("read dates the German way and say when", () => {
    const today = new Date(2026, 11, 13);
    expect(parseBirthday("24.12.", today)).toEqual({ day: 24, month: 12, year: null });
    expect(parseBirthday("24.12", today)).toEqual({ day: 24, month: 12, year: null });
    expect(parseBirthday(" 3.1.1994 ", today)).toEqual({ day: 3, month: 1, year: 1994 });
    expect(parseBirthday("3.1.94", today)).toEqual({ day: 3, month: 1, year: 1994 });
    expect(parseBirthday("3.1.08", today)).toEqual({ day: 3, month: 1, year: 2008 });
    expect(parseBirthday("29.2.", today)).toEqual({ day: 29, month: 2, year: null });
    expect(parseBirthday("29.2.2024", today)).toEqual({ day: 29, month: 2, year: 2024 });
    expect(parseBirthday("29.2.2023", today)).toBeNull();
    expect(parseBirthday("31.4.", today)).toBeNull();
    expect(parseBirthday("1.13.", today)).toBeNull();
    expect(parseBirthday("1.1.2030", today)).toBeNull();
    expect(parseBirthday("morgen", today)).toBeNull();
    expect(birthdayWhen(0)).toBe("heute!");
    expect(birthdayWhen(1)).toBe("morgen");
    expect(birthdayWhen(2)).toBe("übermorgen");
    expect(birthdayWhen(11)).toBe("in 11 Tagen");
  });
});

describe("Pflänzchen", () => {
  const today = new Date(2026, 11, 13, 9);
  const day = (offset: number) => todayKey(new Date(2026, 11, 13 + offset));
  const run = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, i) => day(from + i));

  it("grows a stage with the waterings", () => {
    expect(plantState({ born: "", days: [] }, today)).toMatchObject({ stage: 0, growth: 0, since: null, wilt: 0, age: 0, toNext: 1 });
    expect(plantState({ born: day(0), days: [day(0)] }, today)).toMatchObject({ stage: 1, thirst: "fresh", wateredToday: true, age: 1, streak: 1 });
    expect(plantState({ born: day(-2), days: run(-2, 0) }, today)).toMatchObject({ stage: 2, streak: 3, age: 3, toNext: 4 });
    expect(plantState({ born: day(-6), days: run(-6, 0) }, today).stage).toBe(3);
    const bloom = plantState({ born: day(-20), days: run(-11, 0) }, today);
    expect(bloom).toMatchObject({ stage: 4, toNext: null, into: 1, age: 21 });
    // Twice a day is still one day; days still to come don't count.
    expect(plantState({ born: day(0), days: [day(0), day(0), day(3)] }, today).growth).toBe(1);
  });

  it("wilts from the third dry day, never dies and stands up again with water", () => {
    const days = run(-12, -1);
    expect(plantState({ born: day(-12), days }, today)).toMatchObject({ since: 1, thirst: "ok", wilt: 0, streak: 12 });
    expect(plantState({ born: day(-14), days: run(-14, -3) }, today)).toMatchObject({ since: 3, thirst: "wilting", wilt: 0.25, stage: 4, streak: 0 });
    const dry = plantState({ born: day(-40), days: run(-40, -30) }, today);
    expect(dry).toMatchObject({ wilt: 1, stage: 3, thirst: "wilting" });
    expect(plantState({ born: day(-40), days: [...run(-40, -30), day(0)] }, today)).toMatchObject({ wilt: 0, stage: 4, thirst: "fresh" });
    expect(plantState({ born: day(-2), days: [day(-2)] }, today).thirst).toBe("thirsty");
  });
});

describe("Schneekugel", () => {
  it("counts down to Christmas, then wishes a good new year", () => {
    expect(seasonText(new Date(2026, 11, 13))).toEqual({ title: "Noch 11 Tage", sub: "bis Heiligabend", short: "11 Tage", shortSub: "bis zum Fest" });
    expect(seasonText(new Date(2026, 11, 23)).title).toBe("Noch 1 Tag");
    expect(seasonText(new Date(2026, 10, 24)).title).toBe("Noch 30 Tage");
    expect(seasonText(new Date(2026, 11, 24)).title).toBe("Frohe Weihnachten!");
    expect(seasonText(new Date(2026, 11, 29))).toMatchObject({ title: "Guten Rutsch!", sub: "noch 2 Tage bis Silvester", short: "2 Tage" });
    expect(seasonText(new Date(2027, 0, 2)).title).toBe("Frohes neues Jahr!");
    expect(seasonText(new Date(2027, 6, 2)).title).toBe("Ein Stück Winter");
    expect(daysBetween(new Date(2026, 2, 28, 23), new Date(2026, 2, 30, 1))).toBe(2);
  });
});

describe("Umrechner", () => {
  it("converts lengths, weights, areas, volumes, speeds and times", () => {
    expect(convertUnit(1, "length", "mi", "km")).toBeCloseTo(1.609344, 9);
    expect(convertUnit(10, "length", "km", "mi")).toBeCloseTo(6.21371192, 6);
    expect(convertUnit(1, "length", "in", "cm")).toBeCloseTo(2.54, 9);
    expect(convertUnit(1, "length", "nmi", "m")).toBe(1852);
    expect(convertUnit(1, "mass", "lb", "g")).toBeCloseTo(453.59237, 6);
    expect(convertUnit(1, "mass", "st", "lb")).toBeCloseTo(14, 6);
    expect(convertUnit(1, "area", "ha", "m2")).toBe(10_000);
    expect(convertUnit(1, "area", "ac", "m2")).toBeCloseTo(4046.8564224, 6);
    expect(convertUnit(1, "area", "km2", "pitch")).toBeCloseTo(140.056, 2);
    expect(convertUnit(1, "volume", "galus", "l")).toBeCloseTo(3.785411784, 9);
    expect(convertUnit(1, "volume", "m3", "l")).toBe(1000);
    expect(convertUnit(100, "speed", "kmh", "ms")).toBeCloseTo(27.7778, 4);
    expect(convertUnit(1, "speed", "kn", "kmh")).toBeCloseTo(1.852, 9);
    expect(convertUnit(1, "time", "h", "min")).toBe(60);
    expect(convertUnit(1, "time", "y", "d")).toBeCloseTo(365.2425, 9);
    expect(convertUnit(1, "length", "km", "parsec")).toBeNull();
    // Every unit goes there and back.
    for (const [kind, { units }] of Object.entries(UNIT_KINDS) as [keyof typeof UNIT_KINDS, (typeof UNIT_KINDS)["length"]][]) {
      for (const a of units) for (const b of units) expect(convertUnit(convertUnit(42, kind, a.id, b.id)!, kind, b.id, a.id)).toBeCloseTo(42, 6);
    }
  });

  it("converts temperatures through zero, not by a factor", () => {
    expect(convertUnit(100, "temp", "c", "f")).toBeCloseTo(212, 9);
    expect(convertUnit(-40, "temp", "c", "f")).toBeCloseTo(-40, 9);
    expect(convertUnit(32, "temp", "f", "c")).toBeCloseTo(0, 9);
    expect(convertUnit(0, "temp", "c", "k")).toBeCloseTo(273.15, 9);
    expect(convertUnit(300, "temp", "k", "c")).toBeCloseTo(26.85, 9);
    expect(convertUnit(0, "temp", "k", "f")).toBeCloseTo(-459.67, 9);
  });

  it("tells kilobytes from kibibytes, and bits from bytes", () => {
    expect(convertUnit(1, "data", "kib", "b")).toBe(1024);
    expect(convertUnit(1, "data", "kb", "b")).toBe(1000);
    expect(convertUnit(1, "data", "gb", "gib")).toBeCloseTo(0.931322575, 8);
    expect(convertUnit(1, "data", "gib", "mb")).toBeCloseTo(1073.741824, 6);
    expect(convertUnit(1, "data", "tib", "gib")).toBe(1024);
    expect(convertUnit(8, "data", "bit", "b")).toBe(1);
    expect(convertUnit(1, "data", "gbit", "mb")).toBeCloseTo(125, 9);
    expect(formatAmount(convertUnit(1, "data", "gb", "gib")!)).toBe("0,931323");
  });

  it("reads and writes numbers the German way", () => {
    expect(parseAmount("1,5")).toBe(1.5);
    expect(parseAmount("1.234,5")).toBe(1234.5);
    expect(parseAmount("1234.5")).toBe(1234.5);
    expect(parseAmount("1.000")).toBe(1000);
    expect(parseAmount("1.000.000")).toBe(1_000_000);
    expect(parseAmount("0.125")).toBe(0.125);
    expect(parseAmount("−40")).toBe(-40);
    expect(parseAmount(" 2 500 ")).toBe(2500);
    expect(parseAmount("")).toBeNull();
    expect(parseAmount("1,2,3")).toBeNull();
    expect(parseAmount("zehn")).toBeNull();
    expect(formatAmount(1609.344)).toBe("1.609,34");
    expect(formatAmount(6.21371192)).toBe("6,21371");
    expect(formatAmount(0.000621371192)).toBe("0,000621371");
    expect(formatAmount(0.1 + 0.2)).toBe("0,3");
    expect(formatAmount(12_345_678)).toBe("12.345.678");
    expect(formatAmount(-40)).toBe("-40");
    expect(formatAmount(0)).toBe("0");
    expect(formatAmount(1e-9)).toBe("1 × 10⁻⁹");
    expect(formatAmount(1.5e20)).toBe("1,5 × 10²⁰");
    expect(formatAmount(6.21371192, 4)).toBe("6,214");
  });
});

describe("Passwort", () => {
  const ALL = { length: 20, upper: true, digits: true, symbols: true, avoidSimilar: false };
  const BASE = { mode: "chars" as const, ...ALL, words: 6, separator: "-", capital: true, number: true };

  it("draws evenly from the secure source", () => {
    const counts = [0, 0, 0];
    for (let i = 0; i < 3000; i++) counts[secureRandom(3)]!++;
    for (const count of counts) expect(count).toBeGreaterThan(850);
    expect(() => secureRandom(0)).toThrow();
    const spy = vi.spyOn(crypto, "getRandomValues");
    secureRandom(10);
    expect(spy).toHaveBeenCalled();
  });

  it("makes passwords of the length and characters asked for", () => {
    for (let round = 0; round < 40; round++) {
      const password = generatePassword(ALL);
      expect(password).toHaveLength(20);
      expect(password).toMatch(/[a-z]/);
      expect(password).toMatch(/[A-Z]/);
      expect(password).toMatch(/\d/);
      expect(password).toMatch(/[^A-Za-z0-9]/);
    }
    expect(generatePassword({ ...ALL, upper: false, digits: false, symbols: false })).toMatch(/^[a-z]{20}$/);
    expect(generatePassword({ ...ALL, digits: false, symbols: false, length: 64 })).toMatch(/^[A-Za-z]{64}$/);
    expect(generatePassword({ ...ALL, length: 3 })).toHaveLength(8);
    expect(generatePassword({ ...ALL, length: 500 })).toHaveLength(64);
    const similar = new Set(SIMILAR);
    for (let round = 0; round < 40; round++) expect([...generatePassword({ ...ALL, length: 64, avoidSimilar: true })].some((c) => similar.has(c))).toBe(false);
    expect(charGroups({ ...ALL, avoidSimilar: true }).join("")).not.toMatch(/[Il1|O0o]/);
  });

  it("makes passphrases from its German words", () => {
    expect(WORDS.length).toBeGreaterThanOrEqual(200);
    expect(new Set(WORDS).size).toBe(WORDS.length);
    for (const word of WORDS) expect(word).toMatch(/^[a-z]{4,}$/);
    const phrase = generatePassphrase({ words: 6, separator: "-", capital: true, number: true });
    const parts = phrase.split("-");
    expect(parts).toHaveLength(6);
    expect(parts.every((part) => /^[A-Z][a-z]+\d?$/.test(part))).toBe(true);
    expect(phrase.match(/\d/g)).toHaveLength(1);
    for (const part of parts) expect(WORDS).toContain(part.replace(/\d/, "").toLowerCase());
    const plain = generatePassphrase({ words: 3, separator: " ", capital: false, number: false });
    expect(plain.split(" ")).toHaveLength(3);
    expect(plain).toMatch(/^[a-z ]+$/);
    expect(generatePassphrase({ words: 40, separator: ".", capital: false, number: false }).split(".")).toHaveLength(10);
  });

  it("measures strength in bits of chance", () => {
    expect(passwordBits(BASE)).toBeCloseTo(20 * Math.log2(90), 6);
    expect(passwordBits({ ...BASE, avoidSimilar: true })).toBeCloseTo(20 * Math.log2(83), 6);
    expect(passwordBits({ ...BASE, upper: false, digits: false, symbols: false, length: 8 })).toBeCloseTo(8 * Math.log2(26), 6);
    expect(passwordBits({ ...BASE, mode: "phrase" })).toBeCloseTo(6 * Math.log2(WORDS.length) + Math.log2(60), 6);
    expect(passwordBits({ ...BASE, mode: "phrase", number: false, words: 4 })).toBeCloseTo(4 * Math.log2(WORDS.length), 6);
    expect(strengthOf(30).label).toBe("Schwach");
    expect(strengthOf(50).label).toBe("Mittel");
    expect(strengthOf(70).label).toBe("Stark");
    expect(strengthOf(130).label).toBe("Sehr stark");
    expect(crackTime(20)).toBe("sofort");
    expect(crackTime(60)).toBe("≈ 2 Jahre");
    expect(crackTime(130)).toBe("länger, als das Universum alt ist");
  });
});

describe("the life widgets", () => {
  it("draw every tile in every size and every card as a picture", () => {
    for (const definition of LIFE) {
      expect(definition.kind).toMatch(/^[a-z0-9-]{1,40}$/);
      expect(definition.sizes).toContain(definition.defaultSize);
      expect(definition.cardWidth).toBeLessThanOrEqual(320);
      for (const size of definition.sizes) {
        const { container, unmount } = render(wrap(<definition.Tile {...propsFor(definition, size)} />));
        expect(container.querySelector(`.nova-dock-tile.nova-w-${definition.kind}`)).not.toBeNull();
        unmount();
      }
      const Card = definition.Card!;
      const keyboard = vi.fn();
      const card = render(wrap(<Card {...propsFor(definition, definition.defaultSize, keyboard)} />));
      expect(card.container.querySelector(".nova-w-card .nova-w-head")).not.toBeNull();
      for (const field of card.container.querySelectorAll("input")) {
        fireEvent.pointerDown(field);
        fireEvent.focus(field);
      }
      card.unmount();
      // A picture never takes the keyboard.
      expect(keyboard).not.toHaveBeenCalledWith(true);
    }
  });

  it("convert as you type and swap the units", () => {
    const Card = convertWidget.Card!;
    render(wrap(<Card {...propsFor(convertWidget, "s")} />));
    expect(screen.getByText("6,21371")).toBeInTheDocument();
    fireEvent.change(screen.getByRole("textbox", { name: "Wert in Kilometer" }), { target: { value: "42,195" } });
    expect(screen.getByText("26,2188")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Einheiten tauschen" }));
    expect(screen.getByText("67,9063")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("radio", { name: "Temperatur" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Wert in Grad Celsius" }), { target: { value: "100" } });
    expect(screen.getByText("212")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Nach: Grad Fahrenheit" }));
    fireEvent.click(screen.getByRole("option", { name: /Kelvin/ }));
    expect(screen.getByText("373,15")).toBeInTheDocument();
  });

  it("show a new password on request and never keep it", () => {
    const Card = passwordWidget.Card!;
    const props = propsFor(passwordWidget, "s");
    render(wrap(<Card {...props} />));
    const first = screen.getByLabelText("Erzeugtes Passwort").textContent!;
    expect(first).toHaveLength(20);
    fireEvent.click(screen.getByRole("button", { name: "Neu erzeugen" }));
    const second = screen.getByLabelText("Erzeugtes Passwort").textContent!;
    expect(second).toHaveLength(20);
    expect(second).not.toBe(first);
    fireEvent.click(screen.getByRole("button", { name: "Ziffern" }));
    expect(props.setConfig).toHaveBeenCalledWith({ digits: false });
    expect(JSON.stringify(props.setConfig.mock.calls)).not.toContain(second);
  });

  it("count down to the evening in the card, and greet the weekend", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 14, 15, 30));
    const Card = workdayWidget.Card!;
    const first = render(wrap(<Card {...propsFor(workdayWidget, "m")} />));
    expect(screen.getByText("Feierabend in")).toBeInTheDocument();
    expect(screen.getByText("1:30:00")).toBeInTheDocument();
    first.unmount();
    vi.setSystemTime(new Date(2026, 11, 18, 17, 10));
    render(wrap(<Card {...propsFor(workdayWidget, "m")} />));
    expect(screen.getByText("Feierabend! 🎉")).toBeInTheDocument();
    expect(screen.getByText(/Schönes Wochenende!/)).toBeInTheDocument();
    expect(document.querySelector(".nova-w-workday-confetti")).not.toBeNull();
  });

  it("list sample birthdays in a picture and water a picture's plant only in the picture", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 11, 13, 12));
    const Birthdays = birthdaysWidget.Card!;
    const birthdays = render(wrap(<Birthdays {...propsFor(birthdaysWidget, "m")} />));
    expect(screen.getByText("Mama")).toBeInTheDocument();
    expect(screen.getByText("in 11 Tagen")).toBeInTheDocument();
    birthdays.unmount();
    const Plant = plantWidget.Card!;
    render(wrap(<Plant {...propsFor(plantWidget, "s")} />));
    expect(screen.getByText("Samen")).toBeInTheDocument();
    act(() => {
      fireEvent.click(screen.getByRole("button", { name: /Gießen/ }));
    });
    expect(screen.getByText("Keimling")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Heute gegossen/ })).toBeDisabled();
  });
});
