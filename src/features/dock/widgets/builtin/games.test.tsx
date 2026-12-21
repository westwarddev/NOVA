import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DockWidget, DockWidgetSize } from "../../types";
import { forgetWidgetData } from "../runtime";
import {
  BONUS_STEPS,
  CAPITALS,
  CAPITALS_PER_ROUND,
  capitalRound,
  capitalsWidget,
  freeCell,
  MATH_TOP_LEVEL,
  type Mark,
  mathLevel,
  mathTask,
  mathquizWidget,
  ORACLE_ANSWERS,
  oracleIndex,
  oracleWidget,
  PAIRS_CARDS,
  pairsDeck,
  pairsFlip,
  pairsGame,
  pairsHide,
  pairsTime,
  pairsWidget,
  SNAKE_COLS,
  type SnakeState,
  snakeInterval,
  snakeShape,
  snakeStart,
  snakeStep,
  snakeWidget,
  tictactoeWidget,
  tttBest,
  tttMove,
  tttTurn,
  tttWinner,
  WHEEL_MAX,
  wheelColor,
  wheelSegmentAt,
  wheelTarget,
  wheelWidget,
} from "./games";

/** A chance that comes out the same every time (mulberry32). */
function seeded(seed: number) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const widget = (kind: string, id = `${kind}-test`, size: DockWidgetSize = "s"): DockWidget => ({ id, kind, size, zone: "tail", index: 0, config: {} });
const props = (kind: string, change: { preview?: boolean; keyboard?: (on: boolean) => void; id?: string; size?: DockWidgetSize } = {}) => ({
  widget: widget(kind, change.id, change.size),
  config: {},
  setConfig: () => {},
  size: change.size ?? ("s" as DockWidgetSize),
  vertical: false,
  preview: change.preview ?? true,
  keyboard: change.keyboard ?? (() => {}),
  closeCard: () => {},
});
const board = (cells: string) => [...cells].map((c) => (c === "X" || c === "O" ? c : null)) as (Mark | null)[];

afterEach(() => {
  forgetWidgetData();
  vi.useRealTimers();
});

describe("Schlange", () => {
  it("moves a cell each step, never straight back, and grows by a spark", () => {
    const start = snakeStart();
    expect(snakeStep(start, null).snake[0]).toEqual({ x: 5, y: 6 });
    expect(snakeStep(start, null).snake).toHaveLength(3);
    expect(snakeStep(start, "left").snake[0]).toEqual({ x: 5, y: 6 });
    expect(snakeStep(start, "up").snake[0]).toEqual({ x: 4, y: 5 });
    const fed = snakeStep({ ...start, food: { x: 5, y: 6 } }, null, seeded(1));
    expect(fed).toMatchObject({ score: 1, ate: "food", alive: true });
    expect(fed.snake).toHaveLength(4);
    expect(fed.snake.some((c) => c.x === fed.food.x && c.y === fed.food.y)).toBe(false);
    expect(snakeStep(fed, null).snake).toHaveLength(4);
  });

  it("ends at a wall or its own body, but may follow its own tail", () => {
    const atWall: SnakeState = { ...snakeStart(), snake: [{ x: SNAKE_COLS - 1, y: 2 }, { x: SNAKE_COLS - 2, y: 2 }], food: { x: 0, y: 0 } };
    expect(snakeStep(atWall, null).alive).toBe(false);
    expect(snakeStep({ ...atWall, dir: "up", snake: [{ x: 3, y: 0 }, { x: 3, y: 1 }] }, null).alive).toBe(false);
    const ring: SnakeState = { ...snakeStart(), dir: "down", food: { x: 9, y: 9 }, snake: [{ x: 2, y: 2 }, { x: 3, y: 2 }, { x: 3, y: 3 }, { x: 2, y: 3 }, { x: 1, y: 3 }] };
    expect(snakeStep(ring, null).alive).toBe(false);
    expect(snakeStep({ ...ring, snake: ring.snake.slice(0, 4) }, null).alive).toBe(true);
    // Over is over.
    const over = snakeStep(ring, null);
    expect(snakeStep(over, "up")).toBe(over);
  });

  it("brings a golden spark with every fifth one; it is worth three and fades", () => {
    const fifth = snakeStep({ ...snakeStart(), score: 4, food: { x: 5, y: 6 } }, null, seeded(3));
    expect(fifth.score).toBe(5);
    expect(fifth.bonus?.left).toBe(BONUS_STEPS);
    expect(snakeStep({ ...fifth, food: { x: 15, y: 0 }, bonus: { at: { x: 0, y: 0 }, left: 1 } }, null).bonus).toBeNull();
    const gold = snakeStep({ ...snakeStart(), food: { x: 15, y: 0 }, bonus: { at: { x: 5, y: 6 }, left: 10 } }, null);
    expect(gold).toMatchObject({ score: 3, ate: "bonus", bonus: null });
    expect(gold.snake).toHaveLength(4);
  });

  it("glides from step to step and speeds up a little with every spark", () => {
    const a = snakeStart();
    const b = snakeStep(a, null);
    expect(snakeShape(a.snake, a.snake, 0.5)).toEqual(a.snake);
    expect(snakeShape(a.snake, b.snake, 0.5)).toEqual([
      { x: 4.5, y: 6 },
      { x: 4, y: 6 },
      { x: 3, y: 6 },
      { x: 2.5, y: 6 },
    ]);
    expect(snakeInterval(0)).toBe(150);
    for (let score = 1; score < 80; score++) expect(snakeInterval(score)).toBeLessThanOrEqual(snakeInterval(score - 1));
    expect(snakeInterval(10_000)).toBe(62);
    expect(freeCell([{ x: 0, y: 0 }], () => 0)).toEqual({ x: 1, y: 0 });
  });
});

describe("Memory", () => {
  it("deals eight pairs", () => {
    const deck = pairsDeck(seeded(5));
    expect(deck).toHaveLength(PAIRS_CARDS);
    const counts = new Map<number, number>();
    for (const face of deck) counts.set(face, (counts.get(face) ?? 0) + 1);
    expect(counts.size).toBe(PAIRS_CARDS / 2);
    expect([...counts.values()].every((n) => n === 2)).toBe(true);
  });

  it("keeps pairs up, turns the others back and stops its clock once all are found", () => {
    const game = pairsGame(seeded(9));
    const first = game.deck[0]!;
    const twin = game.deck.indexOf(first, 1);
    const other = game.deck.findIndex((face) => face !== first);
    const one = pairsFlip(game, 0, 1000);
    expect(one).toMatchObject({ open: [0], since: 1000, moves: 0 });
    expect(pairsFlip(one, 0, 1100)).toBe(one);
    const miss = pairsFlip(one, other, 1200);
    expect(miss.moves).toBe(1);
    expect(miss.open).toHaveLength(2);
    expect(pairsHide(miss).open).toEqual([]);
    expect(pairsFlip(miss, twin, 1300).open).toEqual([twin]);
    let all = pairsFlip(one, twin, 1500);
    expect(all).toMatchObject({ found: [0, twin], open: [], moves: 1 });
    let t = 2000;
    for (let i = 0; i < PAIRS_CARDS; i++) {
      if (all.found.includes(i)) continue;
      const now = all;
      const mate = now.deck.findIndex((face, j) => j !== i && face === now.deck[i]);
      all = pairsFlip(pairsFlip(now, i, t), mate, t + 100);
      t += 1000;
    }
    expect(all).toMatchObject({ done: true, moves: PAIRS_CARDS / 2, since: null });
    expect(all.ms).toBe(t - 1000 + 100 - 1000);
    expect(pairsTime(all, 10_000_000)).toBe(all.ms);
    expect(pairsFlip(all, 0, t)).toBe(all);
  });
});

describe("Drei in einer Reihe", () => {
  it("sees a line, takes its win and blocks one", () => {
    expect(tttWinner(board("XXX......"))?.line).toEqual([0, 1, 2]);
    expect(tttWinner(board("O...O...O"))?.mark).toBe("O");
    expect(tttWinner(board("XOXOXOOXO"))).toBeNull();
    expect(tttBest(board("OO.XX...."), "O")).toBe(2);
    expect(tttBest(board("XX..O...."), "O")).toBe(2);
    expect(tttTurn(board("........."), "O")).toBe("O");
    expect(tttTurn(board("X........"), "X")).toBe("O");
    expect(tttBest(board("XOXOXOOXO"), "O")).toBe(-1);
  });

  it("never loses on Unschlagbar, against every possible game, whoever starts", () => {
    const losses: string[] = [];
    let games = 0;
    const explore = (cells: (Mark | null)[], turn: Mark, rand?: () => number) => {
      const won = tttWinner(cells);
      if (won || cells.every(Boolean)) {
        games++;
        if (won?.mark === "X") losses.push(cells.map((c) => c ?? "-").join(""));
        return;
      }
      if (turn === "O") {
        const next = [...cells];
        next[rand ? tttMove(cells, "O", "hard", rand) : tttBest(cells, "O")] = "O";
        return explore(next, "X", rand);
      }
      for (let i = 0; i < 9; i++) {
        if (cells[i]) continue;
        const next = [...cells];
        next[i] = "X";
        explore(next, "O", rand);
      }
    };
    for (const rand of [undefined, seeded(7)]) {
      explore(board("........."), "X", rand);
      explore(board("........."), "O", rand);
    }
    expect(games).toBeGreaterThan(100);
    expect(losses).toEqual([]);
  });

  it("errs now and then on Einfach", () => {
    const rolls = [0.1, 0.99];
    let roll = 0;
    // A low roll: any free field (here the last one), not the win.
    expect(tttMove(board("OO.XX...."), "O", "easy", () => rolls[roll++ % rolls.length]!)).toBe(8);
    expect(tttMove(board("OO.XX...."), "O", "easy", () => 0.9)).toBe(2);
  });
});

describe("Kopfrechnen", () => {
  const solve = (text: string) => {
    const [a, op, b] = text.split(" ");
    const x = Number(a);
    const y = Number(b);
    return op === "+" ? x + y : op === "−" ? x - y : op === "×" ? x * y : x / y;
  };

  it("asks only whole, positive results, at every level", () => {
    const rand = seeded(42);
    for (let level = 0; level <= MATH_TOP_LEVEL + 2; level++) {
      for (let i = 0; i < 400; i++) {
        const task = mathTask(level, rand);
        expect(Number.isInteger(task.answer)).toBe(true);
        expect(task.answer).toBeGreaterThan(0);
        expect(solve(task.text)).toBe(task.answer);
      }
    }
  });

  it("starts with plus and minus and gets harder every four right answers", () => {
    const rand = seeded(2);
    expect(new Set(Array.from({ length: 300 }, () => mathTask(1, rand).op))).toEqual(new Set(["+", "−"]));
    expect(new Set(Array.from({ length: 300 }, () => mathTask(3, rand).op))).toEqual(new Set(["+", "−", "×", "÷"]));
    expect(mathLevel(0)).toBe(1);
    expect(mathLevel(3)).toBe(1);
    expect(mathLevel(4)).toBe(2);
    expect(mathLevel(999)).toBe(MATH_TOP_LEVEL);
  });
});

describe("Hauptstädte", () => {
  it("know at least 60 countries, each once, each with its own capital", () => {
    expect(CAPITALS.length).toBeGreaterThanOrEqual(60);
    expect(new Set(CAPITALS.map((c) => c.country)).size).toBe(CAPITALS.length);
    expect(new Set(CAPITALS.map((c) => c.capital)).size).toBe(CAPITALS.length);
    for (const c of CAPITALS) {
      expect(c.country.trim()).not.toBe("");
      expect(c.capital.trim()).not.toBe("");
      expect(c.capital).not.toBe(c.country);
    }
    const capital = new Map(CAPITALS.map((c) => [c.country, c.capital]));
    expect(capital.get("Australien")).toBe("Canberra");
    expect(capital.get("Kanada")).toBe("Ottawa");
    expect(capital.get("Schweiz")).toBe("Bern");
    expect(capital.get("Türkei")).toBe("Ankara");
    expect(capital.get("Brasilien")).toBe("Brasília");
    expect(capital.get("Japan")).toBe("Tokio");
  });

  it("ask ten different countries, each with four different cities, the right one among them", () => {
    for (let seed = 1; seed <= 30; seed++) {
      const round = capitalRound(seeded(seed));
      expect(round).toHaveLength(CAPITALS_PER_ROUND);
      expect(new Set(round.map((q) => q.country)).size).toBe(CAPITALS_PER_ROUND);
      for (const q of round) {
        expect(q.options).toHaveLength(4);
        expect(new Set(q.options).size).toBe(4);
        expect(q.options).toContain(q.capital);
      }
    }
  });
});

describe("Orakel", () => {
  it("has twenty-odd answers of its own and keeps its word on a question that day", () => {
    expect(ORACLE_ANSWERS.length).toBeGreaterThanOrEqual(20);
    expect(new Set(ORACLE_ANSWERS.map((a) => a.text)).size).toBe(ORACLE_ANSWERS.length);
    expect(new Set(ORACLE_ANSWERS.map((a) => a.mood))).toEqual(new Set(["yes", "maybe", "no"]));
    const answer = oracleIndex("Soll ich heute Pizza essen?", "2026-12-13");
    expect(answer).toBeGreaterThanOrEqual(0);
    expect(answer).toBeLessThan(ORACLE_ANSWERS.length);
    expect(oracleIndex("  soll ich HEUTE   pizza essen ", "2026-12-13")).toBe(answer);
    for (let last = 0; last < ORACLE_ANSWERS.length; last++) expect(oracleIndex("", "2026-12-13", () => last / ORACLE_ANSWERS.length, last)).not.toBe(last);
  });
});

describe("Glücksrad", () => {
  it("knows the segment under the pointer at the top", () => {
    expect(wheelSegmentAt(0, 4)).toBe(0);
    expect(wheelSegmentAt(-100, 4)).toBe(1);
    expect(wheelSegmentAt(10, 4)).toBe(3);
    expect(wheelSegmentAt(370, 4)).toBe(3);
    expect(wheelSegmentAt(-725, 6)).toBe(0);
    expect(wheelSegmentAt(0, 0)).toBe(-1);
  });

  it("stops on the segment it chose, well inside it, after full turns", () => {
    for (let seed = 1; seed < 300; seed++) {
      const rand = seeded(seed);
      const total = 2 + Math.floor(rand() * (WHEEL_MAX - 1));
      const winner = Math.floor(rand() * total);
      const from = rand() * 720 - 360;
      const to = wheelTarget(from, total, winner, rand);
      expect(to - from).toBeGreaterThanOrEqual(360 * 5);
      expect(wheelSegmentAt(to, total)).toBe(winner);
      expect(wheelSegmentAt(to + (360 / total) * 0.1, total)).toBe(winner);
      expect(wheelSegmentAt(to - (360 / total) * 0.1, total)).toBe(winner);
    }
  });

  it("gives every segment its own colour", () => {
    for (let total = 2; total <= WHEEL_MAX; total++) expect(new Set(Array.from({ length: total }, (_, i) => wheelColor(i, total))).size).toBe(total);
  });
});

const GAMES = [snakeWidget, pairsWidget, tictactoeWidget, mathquizWidget, capitalsWidget, oracleWidget, wheelWidget];

describe("the games' widgets", () => {
  it("are seven of the games area, with kinds Rust can keep and cards that fit", () => {
    expect(GAMES.map((w) => w.kind)).toEqual(["snake", "pairs", "tictactoe", "mathquiz", "capitals", "oracle", "wheel"]);
    for (const definition of GAMES) {
      expect(definition.category).toBe("games");
      expect(definition.kind).toMatch(/^[a-z0-9-]{1,40}$/);
      expect(definition.sizes).toContain(definition.defaultSize);
      expect(definition.cardWidth).toBeLessThanOrEqual(320);
      expect(definition.Card).toBeTypeOf("function");
    }
  });

  it("all draw their tile in every size and their card, as a picture", () => {
    for (const definition of GAMES) {
      for (const size of definition.sizes) {
        const tile = render(wrap(<definition.Tile {...props(definition.kind, { size })} />));
        expect(tile.container.querySelector(".nova-dock-tile")).not.toBeNull();
        tile.unmount();
      }
      const Card = definition.Card!;
      const card = render(wrap(<Card {...props(definition.kind)} />));
      expect(card.container.querySelector(".nova-w-card .nova-w-head")).not.toBeNull();
      card.unmount();
    }
  });

  it("as a picture take no keyboard and listen to no keys, even while playing", () => {
    const keyboard = vi.fn();
    const listen = vi.spyOn(window, "addEventListener");
    const Snake = snakeWidget.Card!;
    const snake = render(wrap(<Snake {...props("snake", { keyboard })} />));
    fireEvent.pointerDown(snake.container.querySelector(".nova-w-snake-board")!, { button: 0 });
    expect(screen.getByRole("button", { name: "Pause" })).toBeInTheDocument();
    snake.unmount();
    const MathCard = mathquizWidget.Card!;
    const math = render(wrap(<MathCard {...props("mathquiz", { keyboard })} />));
    fireEvent.click(screen.getByRole("button", { name: /Los geht/ }));
    fireEvent.click(screen.getByRole("button", { name: "7" }));
    expect(screen.getByRole("button", { name: "Prüfen" })).toBeInTheDocument();
    math.unmount();
    expect(keyboard).not.toHaveBeenCalledWith(true);
    expect(listen.mock.calls.filter(([type]) => type === "keydown")).toEqual([]);
  });

  it("in the dock take the keyboard on a press in the game, listen while it runs and give both back", () => {
    const keyboard = vi.fn();
    const listen = vi.spyOn(window, "addEventListener");
    const unlisten = vi.spyOn(window, "removeEventListener");
    const Snake = snakeWidget.Card!;
    const card = render(wrap(<Snake {...props("snake", { keyboard, preview: false, id: "snake-dock" })} />));
    expect(listen.mock.calls.filter(([type]) => type === "keydown")).toEqual([]);
    fireEvent.pointerDown(card.container.querySelector(".nova-w-snake-board")!, { button: 0 });
    expect(keyboard).toHaveBeenCalledWith(true);
    fireEvent.keyDown(window, { key: " " });
    expect(screen.getByRole("button", { name: "Weiter" })).toBeInTheDocument();
    card.unmount();
    expect(keyboard).toHaveBeenLastCalledWith(false);
    const added = listen.mock.calls.filter(([type]) => type === "keydown").map(([, fn]) => fn);
    const removed = unlisten.mock.calls.filter(([type]) => type === "keydown").map(([, fn]) => fn);
    expect(added.length).toBeGreaterThan(0);
    expect(added.every((fn) => removed.includes(fn))).toBe(true);
  });

  it("let you play against NOVA, who answers after a moment", () => {
    vi.useFakeTimers();
    const Card = tictactoeWidget.Card!;
    render(wrap(<Card {...props("tictactoe", { id: "ttt-play" })} />));
    fireEvent.click(screen.getByRole("button", { name: "Feld 5" }));
    expect(screen.getByRole("button", { name: "Feld 5: du" })).toBeInTheDocument();
    expect(screen.getByText("NOVA überlegt …")).toBeInTheDocument();
    act(() => void vi.advanceTimersByTime(900));
    expect(screen.getAllByRole("button", { name: /: NOVA$/ })).toHaveLength(1);
    expect(screen.getByText("Du bist dran")).toBeInTheDocument();
  });

  it("count right and wrong answers in Kopfrechnen, typed on the pad", () => {
    const Card = mathquizWidget.Card!;
    const { container } = render(wrap(<Card {...props("mathquiz", { id: "math-play" })} />));
    fireEvent.click(screen.getByRole("button", { name: /Los geht/ }));
    const answer = () => {
      const [a, op, b] = container.querySelector(".nova-w-mathquiz-task")!.textContent!.replace(" =", "").split(" ");
      const x = Number(a);
      const y = Number(b);
      return op === "+" ? x + y : op === "−" ? x - y : op === "×" ? x * y : x / y;
    };
    const type = (value: number) => {
      for (const digit of String(value)) fireEvent.click(screen.getByRole("button", { name: digit }));
    };
    type(answer());
    type(answer());
    expect(container.querySelector(".nova-w-mathquiz-score b")?.textContent).toBe("2");
    expect(container.querySelector(".nova-w-mathquiz-streak")?.textContent).toContain("Serie 2");
    // Wrong: the right answer shows a moment, the streak is gone.
    const right = answer();
    type(right + 1 >= 10 ** String(right).length ? right - 1 : right + 1);
    expect(container.querySelector(".nova-w-mathquiz-entry")?.textContent).toBe(String(right));
    expect(container.querySelector(".nova-w-mathquiz-streak")?.textContent).toContain("Serie 0");
  });

  it("turn memory cards and spin the wheel in a picture, too", () => {
    const Pairs = pairsWidget.Card!;
    const pairs = render(wrap(<Pairs {...props("pairs", { id: "pairs-play" })} />));
    fireEvent.click(screen.getByRole("button", { name: "Karte 1" }));
    expect(screen.getByRole("button", { name: "Karte 1, aufgedeckt" })).toBeInTheDocument();
    pairs.unmount();
    const Wheel = wheelWidget.Card!;
    render(wrap(<Wheel {...props("wheel", { id: "wheel-play" })} />));
    fireEvent.click(screen.getByRole("button", { name: /Drehen/ }));
    expect(screen.getByText("Das Rad dreht sich …")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Optionen bearbeiten" }));
    expect(screen.queryByRole("textbox", { name: "Neue Option" })).toBeNull();
  });
});
