import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { DockWidget, DockWidgetSize } from "../../types";
import type { DockWidgetDefinition } from "../types";
import { forgetWidgetData } from "../runtime";
import {
  CHAR_GROUPS,
  EMOJI,
  HARMONIES,
  PIANO_KEYS,
  VOCAB,
  WORDS_OF_DAY,
  accentOf,
  addDays,
  beatsUntil,
  checkAnswer,
  clampBpm,
  codePoints,
  encodeSketch,
  harmonyHues,
  hexHsl,
  hslHex,
  inkOn,
  leitnerNext,
  makePalette,
  metronomeWidget,
  newPerDay,
  nextPalette,
  noteFrequency,
  noteName,
  paletteWidget,
  pianoStep,
  pianoWidget,
  seeded,
  sketchWidget,
  symbolsWidget,
  tapTempo,
  tempoName,
  vocabQueue,
  vocabWidget,
  wordDayWidget,
  wordOfDay,
  type Harmony,
  type VocabData,
} from "./creative";

const WIDGETS = [sketchWidget, paletteWidget, pianoWidget, metronomeWidget, symbolsWidget, vocabWidget, wordDayWidget];
const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const instance = (definition: DockWidgetDefinition, size: DockWidgetSize, id = `${definition.kind}-test`): DockWidget => ({ id, kind: definition.kind, size, zone: "tail", index: 0, config: {} });
const propsOf = (definition: DockWidgetDefinition, size: DockWidgetSize, change: { preview?: boolean; id?: string; keyboard?: (on: boolean) => void } = {}) => ({
  widget: instance(definition, size, change.id),
  config: definition.defaults,
  setConfig: () => {},
  size,
  vertical: false,
  preview: change.preview ?? true,
  keyboard: change.keyboard ?? (() => {}),
  closeCard: () => {},
});

// jsdom draws nothing: no canvas, no sound. The widgets must not mind.
const realGetContext = HTMLCanvasElement.prototype.getContext;
const realAudio = (window as unknown as { AudioContext?: unknown }).AudioContext;
const audioMade = vi.fn();
beforeAll(() => {
  Object.defineProperty(HTMLCanvasElement.prototype, "getContext", { configurable: true, value: () => null });
  (window as unknown as { AudioContext?: unknown }).AudioContext = function AudioContext() {
    audioMade();
    throw new Error("no audio in tests");
  };
});
afterAll(() => {
  Object.defineProperty(HTMLCanvasElement.prototype, "getContext", { configurable: true, value: realGetContext });
  (window as unknown as { AudioContext?: unknown }).AudioContext = realAudio;
});
afterEach(() => forgetWidgetData());

const today = "2026-12-13";
const vocabData = (change: Partial<VocabData> = {}): VocabData => ({ cards: {}, day: today, reviewed: 0, added: 0, extra: 0, goal: 20, dir: "en", typing: false, streak: 0, streakDay: "", ...change });

describe("the creative and learning widgets", () => {
  it("build palettes on harmonious hues and keep a held colour", () => {
    expect(harmonyHues("complement", 30)).toEqual([30, 30, 30, 210, 210]);
    expect(harmonyHues("triad", 300)).toEqual([300, 60, 180, 300, 180]);
    expect(harmonyHues("analog", 10)).toEqual([330, 350, 10, 30, 50]);
    expect(harmonyHues("split", 0)).toEqual([0, 150, 210, 0, 0]);
    expect(hslHex(0, 100, 50)).toBe("#ff0000");
    expect(hslHex(120, 100, 25)).toBe("#008000");
    expect(hslHex(240, 100, 50)).toBe("#0000ff");
    expect(hslHex(-120, 100, 50)).toBe("#0000ff");
    expect(hslHex(0, 0, 100)).toBe("#ffffff");
    expect(hexHsl("#008000").h).toBe(120);
    expect(hexHsl("#008000").s).toBeCloseTo(100, 0);
    expect(hexHsl("#008000").l).toBeCloseTo(25.1, 0);
    // No jitter (the random always in the middle): the recipe's hues exactly.
    const still = () => 0.5;
    const triad = makePalette("triad", 200, still);
    for (const [i, hue] of [200, 320, 80].entries()) expect(Math.abs(hexHsl(triad[i]!).h - hue)).toBeLessThan(2);
    const held = hslHex(100, 62, 26);
    const next = nextPalette([held, "#000000", "#000000", "#000000", "#000000"], [true, false, false, false, false], "complement", still);
    expect(next[0]).toBe(held);
    expect(Math.abs(hexHsl(next[3]!).h - 280)).toBeLessThan(3);
    for (const harmony of Object.keys(HARMONIES) as Harmony[]) {
      const palette = makePalette(harmony, 123, seeded(1));
      expect(palette).toHaveLength(5);
      expect(palette.every((color) => /^#[0-9a-f]{6}$/.test(color))).toBe(true);
    }
    expect(seeded(3)()).toBe(seeded(3)());
    expect(inkOn("#ffffff")).toBe("#14161c");
    expect(inkOn("#fde68a")).toBe("#14161c");
    expect(inkOn("#101318")).toBe("#ffffff");
  });

  it("move cards through five Leitner boxes and fill today's round", () => {
    expect(leitnerNext(undefined, true, today)).toEqual({ box: 2, due: "2026-12-14" });
    expect(leitnerNext({ box: 2, due: today }, true, today)).toEqual({ box: 3, due: "2026-12-16" });
    expect(leitnerNext({ box: 3, due: today }, true, today)).toEqual({ box: 4, due: "2026-12-20" });
    expect(leitnerNext({ box: 4, due: today }, true, today)).toEqual({ box: 5, due: "2026-12-27" });
    expect(leitnerNext({ box: 5, due: today }, true, today)).toEqual({ box: 5, due: "2027-01-12" });
    expect(leitnerNext({ box: 4, due: today }, false, today)).toEqual({ box: 1, due: today });
    expect(leitnerNext(undefined, false, today)).toEqual({ box: 1, due: today });
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
    expect(addDays("2026-03-01", -1)).toBe("2026-02-28");

    const data = vocabData({ cards: { "to book": { box: 3, due: "2026-12-10" }, luggage: { box: 1, due: today }, bill: { box: 2, due: "2026-12-20" } } });
    const queue = vocabQueue(data, today);
    // Due first (the lowest box first), the not-yet-due one not at all, then today's new words.
    expect(queue.slice(0, 2)).toEqual(["luggage", "to book"]);
    expect(queue).not.toContain("bill");
    expect(queue).toHaveLength(2 + newPerDay(20));
    expect(new Set(queue).size).toBe(queue.length);
    expect(vocabQueue({ ...data, added: newPerDay(20) }, today)).toEqual(["luggage", "to book"]);
    expect(vocabQueue({ ...data, added: newPerDay(20), extra: 5 }, today)).toHaveLength(7);
    // A new day: today's counts start again.
    expect(vocabQueue({ ...data, day: "2026-12-12", added: 99 }, today)).toHaveLength(2 + newPerDay(20));
    expect(newPerDay(10)).toBe(5);
    expect(newPerDay(50)).toBe(25);
  });

  it("know at least 150 English words and phrases, each once, each with a translation", () => {
    expect(VOCAB.length).toBeGreaterThanOrEqual(150);
    const english = VOCAB.map((word) => word.en.toLowerCase());
    expect(new Set(english).size).toBe(english.length);
    for (const word of VOCAB) {
      expect(word.en.trim()).toBe(word.en);
      expect(word.en.length).toBeGreaterThan(0);
      expect(word.de.trim()).toBe(word.de);
      expect(word.de.length).toBeGreaterThan(0);
      expect(word.de).not.toMatch(/(^,|,\s*,|,$)/);
      expect([1, 2, 3]).toContain(word.level);
      // Its own answer, typed, is always right (both ways).
      expect(checkAnswer(word.de, word.de)).toBe(true);
      expect(checkAnswer(word.en, word.en)).toBe(true);
    }
    expect(new Set(VOCAB.map((word) => word.level))).toEqual(new Set([1, 2, 3]));
  });

  it("check typed answers kindly: no articles needed, brackets optional, a small typo forgiven", () => {
    expect(checkAnswer("Termin", "der Termin")).toBe(true);
    expect(checkAnswer("  der termin ", "der Termin")).toBe(true);
    expect(checkAnswer("beschweren", "sich beschweren")).toBe(true);
    expect(checkAnswer("vergesen", "vergessen")).toBe(true);
    expect(checkAnswer("verleihen", "(ver)leihen")).toBe(true);
    expect(checkAnswer("leihen", "(ver)leihen")).toBe(true);
    expect(checkAnswer("borgen", "(sich) ausleihen, borgen")).toBe(true);
    expect(checkAnswer("so tun als ob", "so tun, als ob")).toBe(true);
    expect(checkAnswer("book", "to book")).toBe(true);
    expect(checkAnswer("change", "change (money)")).toBe(true);
    expect(checkAnswer("it's up to you", "it's up to you")).toBe(true);
    expect(checkAnswer("Hund", "der Termin")).toBe(false);
    expect(checkAnswer("", "der Termin")).toBe(false);
    expect(checkAnswer("faul", "fein")).toBe(false);
    expect(checkAnswer("Glatze", "die Katze")).toBe(false);
  });

  it("have a word for every day: at least 60, each once, each explained with an example", () => {
    expect(WORDS_OF_DAY.length).toBeGreaterThanOrEqual(60);
    expect(new Set(WORDS_OF_DAY.map((w) => w.word)).size).toBe(WORDS_OF_DAY.length);
    for (const word of WORDS_OF_DAY) {
      expect(["der", "die", "das"]).toContain(word.article);
      expect(word.word).toMatch(/^[A-ZÄÖÜ][a-zäöüß]+$/);
      expect(word.meaning.length).toBeGreaterThan(15);
      expect(word.example.toLowerCase()).toContain(word.word.toLowerCase());
    }
    // Every word comes once before one comes again; "Noch eins" gives another.
    const days = Array.from({ length: WORDS_OF_DAY.length }, (_, d) => wordOfDay(20_000 + d).word);
    expect(new Set(days).size).toBe(WORDS_OF_DAY.length);
    expect(wordOfDay(20_000, 1).word).not.toBe(wordOfDay(20_000).word);
    expect(wordOfDay(-3).word).toBeTruthy();
  });

  it("count beats on the audio clock without losing or doubling one", () => {
    const { beats, next } = beatsUntil({ time: 10, count: 0, pos: 0 }, 120, 4, 12.01);
    expect(beats.map((b) => b.time)).toEqual([10, 10.5, 11, 11.5, 12]);
    expect(beats.map((b) => b.pos)).toEqual([0, 1, 2, 3, 0]);
    expect(next).toEqual({ time: 12.5, count: 5, pos: 1 });
    // In pieces (as the scheduler goes): the same beats as at once.
    const first = beatsUntil({ time: 0, count: 0, pos: 0 }, 90, 3, 1);
    const second = beatsUntil(first.next, 90, 3, 2.1);
    const pieces = [...first.beats, ...second.beats];
    expect(pieces.map((b) => b.count)).toEqual([0, 1, 2, 3]);
    pieces.forEach((beat, i) => expect(beat.time).toBeCloseTo((i * 60) / 90, 9));
    expect(pieces.map((b) => b.pos)).toEqual([0, 1, 2, 0]);
    expect(beatsUntil({ time: 5, count: 0, pos: 0 }, 60, 4, 5).beats).toHaveLength(0);
    expect(accentOf("4/4", 0)).toBe("strong");
    expect(accentOf("4/4", 4)).toBe("strong");
    expect(accentOf("3/4", 1)).toBe("weak");
    expect(accentOf("6/8", 3)).toBe("medium");
    expect(accentOf("6/8", 6)).toBe("strong");
    expect(tapTempo([0, 500, 1000, 1500])).toBe(120);
    expect(tapTempo([0, 1000])).toBe(60);
    expect(tapTempo([0])).toBeNull();
    expect(tapTempo([0, 3000])).toBeNull();
    expect(tapTempo([0, 100])).toBe(240);
    expect(clampBpm(10)).toBe(30);
    expect(clampBpm(300)).toBe(240);
    expect(clampBpm(Number.NaN)).toBe(100);
    expect(tempoName(40)).toBe("Largo");
    expect(tempoName(90)).toBe("Andante");
    expect(tempoName(120)).toBe("Allegro");
  });

  it("play the piano with a German keyboard (QWERTZ: Z and Y swapped)", () => {
    expect(PIANO_KEYS.map((k) => k.label).join("")).toBe("AWSEDFTGZHUJKOLPÖÄ+#");
    expect(PIANO_KEYS.map((k) => k.step)).toEqual(Array.from({ length: 20 }, (_, i) => i));
    expect(pianoStep("KeyA", "a")).toBe(0);
    expect(pianoStep("KeyW", "w")).toBe(1);
    expect(pianoStep("KeyY", "z")).toBe(8);
    expect(pianoStep("KeyZ", "y")).toBeNull();
    expect(pianoStep("KeyK", "k")).toBe(12);
    expect(pianoStep("Semicolon", "ö")).toBe(16);
    expect(pianoStep("Quote", "ä")).toBe(17);
    expect(pianoStep("Backslash", "#")).toBe(19);
    expect(pianoStep("KeyQ", "q")).toBeNull();
    // Where the key's place isn't known, its letter decides.
    expect(pianoStep("", "Z")).toBe(8);
    expect(pianoStep("Unidentified", "ö")).toBe(16);
    expect(noteFrequency(69)).toBeCloseTo(440, 6);
    expect(noteFrequency(60)).toBeCloseTo(261.626, 2);
    expect(noteName(60)).toBe("C4");
    expect(noteName(66)).toBe("Fis4");
    expect(noteName(70)).toBe("B4");
    expect(noteName(71)).toBe("H4");
  });

  it("offer plenty of characters and emoji, each once, and name their code points", () => {
    const chars = CHAR_GROUPS.flatMap((group) => group.chars);
    expect(chars.length).toBeGreaterThanOrEqual(90);
    expect(new Set(chars).size).toBe(chars.length);
    for (const symbol of ["→", "✓", "…", "–", "—", "€", "≈", "©", "§", "„", "«", "ß", "ẞ", "½", "²", "µ", "∞", "⌘", "⇧"]) expect(chars).toContain(symbol);
    const emoji = Object.values(EMOJI).flat();
    expect(emoji.length).toBeGreaterThanOrEqual(150);
    expect(new Set(emoji).size).toBe(emoji.length);
    expect(codePoints("→")).toBe("U+2192");
    expect(codePoints("👍")).toBe("U+1F44D");
    expect(codePoints("❤️")).toBe("U+2764");
  });

  it("keep a drawing small, or not at all", () => {
    const canvas = (url: string) => ({ width: 560, height: 350, toDataURL: () => url }) as unknown as HTMLCanvasElement;
    expect(encodeSketch(canvas("data:image/webp;base64,AAAA"))).toBe("data:image/webp;base64,AAAA");
    expect(encodeSketch(canvas(`data:image/webp;base64,${"A".repeat(80_000)}`))).toBeNull();
    expect(encodeSketch(canvas("data:,"))).toBeNull();
  });

  it("all draw every tile size and their card as a picture: no keys, no sound, nothing kept", () => {
    // jsdom's selector engine listens to keys itself the first time it is used: before we watch.
    document.body.querySelector(".nova-w-card");
    const listen = vi.spyOn(window, "addEventListener");
    for (const definition of WIDGETS) {
      expect(definition.kind).toMatch(/^[a-z0-9-]{1,40}$/);
      expect(definition.sizes).toContain(definition.defaultSize);
      expect(definition.cardWidth ?? 300).toBeLessThanOrEqual(320);
      expect(["creative", "learn"]).toContain(definition.category);
      for (const size of definition.sizes) {
        const tile = render(wrap(<definition.Tile {...propsOf(definition, size)} />));
        expect(tile.container.querySelector(`.nova-dock-tile`)).not.toBeNull();
        tile.unmount();
      }
      const Card = definition.Card!;
      const card = render(wrap(<Card {...propsOf(definition, definition.defaultSize)} />));
      expect(card.container.querySelector(".nova-w-card .nova-w-head")).not.toBeNull();
      card.unmount();
    }
    const types = listen.mock.calls.map(([type]) => type);
    expect(types).not.toContain("keydown");
    expect(types).not.toContain("keyup");
    expect(types).not.toContain("blur");
    listen.mockRestore();
    expect(audioMade).not.toHaveBeenCalled();
  });

  it("let a picture's piano light up without a sound, and a picture's palette change only itself", () => {
    const PianoCard = pianoWidget.Card!;
    const piano = render(wrap(<PianoCard {...propsOf(pianoWidget, "s")} />));
    const c4 = screen.getAllByRole("button", { name: "C4" })[0]!;
    fireEvent.pointerDown(c4, { button: 0, pointerId: 1, pointerType: "mouse" });
    expect(c4).toHaveAttribute("data-on");
    fireEvent.pointerUp(c4, { pointerId: 1, pointerType: "mouse" });
    expect(c4).not.toHaveAttribute("data-on");
    fireEvent.keyDown(window, { key: "a", code: "KeyA" });
    expect(c4).not.toHaveAttribute("data-on");
    expect(audioMade).not.toHaveBeenCalled();
    piano.unmount();

    const PaletteCard = paletteWidget.Card!;
    const palette = render(wrap(<PaletteCard {...propsOf(paletteWidget, "m")} />));
    const before = [...palette.container.querySelectorAll(".nova-w-palette-swatch")].map((s) => (s as HTMLElement).style.backgroundColor);
    expect(before).toHaveLength(5);
    fireEvent.keyDown(window, { key: " ", code: "Space" });
    expect([...palette.container.querySelectorAll(".nova-w-palette-swatch")].map((s) => (s as HTMLElement).style.backgroundColor)).toEqual(before);
    fireEvent.click(screen.getByRole("button", { name: /Neue Palette/ }));
    expect([...palette.container.querySelectorAll(".nova-w-palette-swatch")].map((s) => (s as HTMLElement).style.backgroundColor)).not.toEqual(before);
    palette.unmount();
  });

  it("learn a card in the dock: flip, know it, count it, and give the keyboard back", () => {
    const keyboard = vi.fn();
    const VocabCard = vocabWidget.Card!;
    const card = render(wrap(<VocabCard {...propsOf(vocabWidget, "m", { preview: false, id: "vocab-live", keyboard })} />));
    expect(screen.getByText(/Heute/).textContent).toContain("0 von 20");
    fireEvent.pointerDown(screen.getByRole("button", { name: "Umdrehen" }));
    expect(keyboard).toHaveBeenLastCalledWith(true);
    fireEvent.click(screen.getByRole("button", { name: "Umdrehen" }));
    fireEvent.click(screen.getByRole("button", { name: /Gewusst/ }));
    expect(screen.getByText(/Heute/).textContent).toContain("1 von 20");
    // Keys too: Space turns the next card, → knows it.
    act(() => {
      fireEvent.keyDown(window, { key: " ", code: "Space" });
    });
    act(() => {
      fireEvent.keyDown(window, { key: "ArrowRight" });
    });
    expect(screen.getByText(/Heute/).textContent).toContain("2 von 20");
    card.unmount();
    expect(keyboard).toHaveBeenLastCalledWith(false);
  });
});
