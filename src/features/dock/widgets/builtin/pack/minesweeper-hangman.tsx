import { Bomb, Flag, Heart, Lightbulb, RotateCcw, SpellCheck } from "lucide-react";
import { type CSSProperties, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { formatSpan, useNow, useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./minesweeper-hangman.css";

// ---------------------------------------------------------------------------
// Shared: chance, what a game keeps
// ---------------------------------------------------------------------------

type Rand = () => number;

/** A kept count, whatever was kept (a broken entry counts as 0). */
const count = (value: unknown) => (typeof value === "number" && Number.isFinite(value) && value > 0 ? Math.floor(value) : 0);

/** What a game kept over its start values; something that isn't an object (a broken entry) gives the start values. */
function tidy<T extends object>(raw: unknown, fallback: T): T {
  return raw && typeof raw === "object" && !Array.isArray(raw) ? { ...fallback, ...(raw as Partial<T>) } : fallback;
}

/** A game's kept numbers (shared by its tile and card). A picture keeps nothing. */
function useKeptData<T extends object>(id: string, fallback: T, preview: boolean) {
  const [raw, setRaw] = useWidgetData<T>(id, fallback, !preview);
  const data = useMemo(() => tidy(raw, fallback), [raw, fallback]);
  const setData = useCallback((change: (now: T) => T) => setRaw((now) => change(tidy(now, fallback))), [setRaw, fallback]);
  return [data, setData] as const;
}

// ---------------------------------------------------------------------------
// Minesweeper
// ---------------------------------------------------------------------------

type Level = "easy" | "mid" | "hard";
const LEVELS: Record<Level, { w: number; h: number; mines: number; label: string }> = {
  easy: { w: 7, h: 7, mines: 6, label: "Leicht" },
  mid: { w: 8, h: 8, mines: 10, label: "Mittel" },
  hard: { w: 9, h: 9, mines: 16, label: "Schwer" },
};
const LEVEL_OPTIONS = (Object.keys(LEVELS) as Level[]).map((value) => ({ value, label: LEVELS[value].label }));
const levelOf = (value: unknown): Level => (value === "easy" || value === "mid" || value === "hard" ? value : "mid");

interface Mines {
  level: Level;
  mine: boolean[];
  open: boolean[];
  flag: boolean[];
  status: "ready" | "play" | "won" | "lost";
  /** Time played before `since`. */
  ms: number;
  /** When it last went on (null: it waits). */
  since: number | null;
}

function newMines(level: Level): Mines {
  const { w, h } = LEVELS[level];
  const blank = () => Array<boolean>(w * h).fill(false);
  return { level, mine: blank(), open: blank(), flag: blank(), status: "ready", ms: 0, since: null };
}

function around(i: number, w: number, h: number): number[] {
  const x = i % w;
  const y = Math.floor(i / w);
  const out: number[] = [];
  for (let dy = -1; dy <= 1; dy++) {
    for (let dx = -1; dx <= 1; dx++) {
      if (!dx && !dy) continue;
      const nx = x + dx;
      const ny = y + dy;
      if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
      out.push(ny * w + nx);
    }
  }
  return out;
}

/** How many mines touch a field. */
function adjacent(g: Mines, i: number): number {
  const { w, h } = LEVELS[g.level];
  return around(i, w, h).filter((j) => g.mine[j] === true).length;
}

/** The mines, laid after the first click so that field and its neighbours are free. */
function placeMines(level: Level, safe: number, rand: Rand): boolean[] {
  const { w, h, mines } = LEVELS[level];
  const keep = new Set([safe, ...around(safe, w, h)]);
  const free: number[] = [];
  for (let i = 0; i < w * h; i++) if (!keep.has(i)) free.push(i);
  const mine = Array<boolean>(w * h).fill(false);
  for (let k = 0; k < mines && free.length > 0; k++) {
    const [pick] = free.splice(Math.floor(rand() * free.length), 1);
    if (pick !== undefined) mine[pick] = true;
  }
  return mine;
}

/** Opens fields (and what is empty around them); a mine ends it, the last free field wins it. */
function expand(g: Mines, starts: readonly number[], now: number): Mines {
  const { w, h } = LEVELS[g.level];
  const open = [...g.open];
  const stack = [...starts];
  let hit = false;
  for (;;) {
    const i = stack.pop();
    if (i === undefined) break;
    if (open[i] === true || g.flag[i] === true) continue;
    open[i] = true;
    if (g.mine[i] === true) {
      hit = true;
      continue;
    }
    if (adjacent(g, i) === 0) stack.push(...around(i, w, h));
  }
  const ms = g.ms + (g.since !== null ? Math.max(0, now - g.since) : 0);
  if (hit) return { ...g, open: open.map((o, i) => o || (g.mine[i] === true && g.flag[i] !== true)), status: "lost", ms, since: null };
  if (g.mine.every((m, i) => m || open[i] === true)) return { ...g, open, flag: [...g.mine], status: "won", ms, since: null };
  return { ...g, open };
}

function revealField(g: Mines, i: number, now: number, rand: Rand = Math.random): Mines {
  if (g.status === "won" || g.status === "lost") return g;
  if (g.open[i] === true || g.flag[i] === true) return g;
  const base: Mines = g.status === "ready" ? { ...g, mine: placeMines(g.level, i, rand), status: "play", since: now } : g;
  return expand(base, [i], now);
}

/** A click on a number whose flags are all set opens the rest around it. */
function chordField(g: Mines, i: number, now: number): Mines {
  if (g.status !== "play" || g.open[i] !== true || g.mine[i] === true) return g;
  const { w, h } = LEVELS[g.level];
  const near = around(i, w, h);
  const flags = near.filter((j) => g.flag[j] === true).length;
  const number = adjacent(g, i);
  if (number === 0 || flags !== number) return g;
  const targets = near.filter((j) => g.open[j] !== true && g.flag[j] !== true);
  return targets.length ? expand(g, targets, now) : g;
}

function flagField(g: Mines, i: number): Mines {
  if ((g.status !== "ready" && g.status !== "play") || g.open[i] === true) return g;
  const flag = [...g.flag];
  flag[i] = flag[i] !== true;
  return { ...g, flag };
}

const playedMs = (g: Mines, now: number) => g.ms + (g.since !== null ? Math.max(0, now - g.since) : 0);

/** A board half played, for pictures. */
function sampleMines(): Mines {
  let s = 7;
  const rand: Rand = () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 4294967296;
  };
  let g = revealField(newMines("mid"), 27, 0, rand);
  const spot = g.mine.findIndex((m, i) => m && g.open[i] !== true);
  if (spot >= 0) g = flagField(g, spot);
  return { ...g, ms: 47000, since: null };
}

/** The game in progress per widget: closing the card keeps it (it is not worth the database). */
const SAVED_MINES = new Map<string, Mines>();

interface MinesConfig {
  level: Level;
}
interface MinesData {
  wins: number;
  losses: number;
  /** The fastest win per level (ms). */
  best: Partial<Record<Level, number>>;
}
const MINES_DATA: MinesData = { wins: 0, losses: 0, best: {} };

function bestTime(data: MinesData, level: Level): number | null {
  const best = data.best && typeof data.best === "object" ? (data.best as Record<string, unknown>)[level] : undefined;
  return typeof best === "number" && Number.isFinite(best) && best > 0 ? best : null;
}

const TILE_ART: readonly { k: "n" | "c" | "b" | "e"; n?: number }[] = [
  { k: "n", n: 1 },
  { k: "n", n: 2 },
  { k: "e" },
  { k: "c" },
  { k: "b" },
  { k: "n", n: 1 },
  { k: "c" },
  { k: "n", n: 2 },
  { k: "e" },
];

function MinesTile({ widget, config, preview, size }: DockWidgetProps<MinesConfig>) {
  const [data] = useKeptData(widget.id, MINES_DATA, preview);
  const best = bestTime(data, levelOf(config.level));
  return (
    <TileBox>
      <span className="pk-minesweeper-hangman-art" aria-hidden>
        {TILE_ART.map((cell, i) => (
          <i key={i} data-k={cell.k} data-n={cell.n}>
            {cell.k === "n" ? cell.n : cell.k === "b" ? <Bomb size="1em" strokeWidth={2.6} /> : null}
          </i>
        ))}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{best !== null ? formatSpan(best) : "Minesweeper"}</b>
          <span className="nova-w-small">{best !== null ? "Bestzeit" : "Felder aufdecken"}</span>
        </span>
      )}
    </TileBox>
  );
}

function MinesCard({ widget, config, setConfig, preview }: DockWidgetProps<MinesConfig>) {
  const [data, setData] = useKeptData(widget.id, MINES_DATA, preview);
  const [game, setGame] = useState<Mines>(() => {
    if (preview) return sampleMines();
    const saved = SAVED_MINES.get(widget.id);
    if (!saved) return newMines(levelOf(config.level));
    return saved.status === "play" && saved.since === null ? { ...saved, since: Date.now() } : saved;
  });
  const [flagMode, setFlagMode] = useState(false);
  const { w, h, mines } = LEVELS[game.level];
  const running = game.status === "play" && game.since !== null;
  const now = useNow(1000, running);
  const elapsed = playedMs(game, now);

  // Closed, the clock waits (and goes on when the card is opened again).
  const live = useRef(game);
  live.current = game;
  useEffect(
    () => () => {
      const g = live.current;
      if (!preview && g.status === "play" && g.since !== null) SAVED_MINES.set(widget.id, { ...g, ms: playedMs(g, Date.now()), since: null });
    },
    [preview, widget.id],
  );

  const commit = (next: Mines) => {
    if (next === game) return;
    setGame(next);
    if (preview) return;
    SAVED_MINES.set(widget.id, next);
    if (game.status !== "won" && next.status === "won") {
      setData((d) => {
        const old = bestTime(d, next.level);
        const best: Partial<Record<Level, number>> = { ...(d.best && typeof d.best === "object" ? d.best : {}) };
        if (old === null || next.ms < old) best[next.level] = Math.max(1, Math.round(next.ms));
        return { ...d, wins: count(d.wins) + 1, best };
      });
    } else if (game.status !== "lost" && next.status === "lost") {
      setData((d) => ({ ...d, losses: count(d.losses) + 1 }));
    }
  };
  const start = (level: Level) => {
    setFlagMode(false);
    const next = newMines(level);
    setGame(next);
    if (!preview) SAVED_MINES.set(widget.id, next);
  };
  const click = (i: number) => {
    const at = Date.now();
    if (game.open[i] === true) return commit(chordField(game, i, at));
    if (flagMode) return commit(flagField(game, i));
    commit(revealField(game, i, at));
  };

  const flags = game.flag.filter(Boolean).length;
  const best = bestTime(data, game.level);
  const over = game.status === "won" || game.status === "lost";
  const record = game.status === "won" && best !== null && best === Math.max(1, Math.round(game.ms));
  const status =
    game.status === "won" ? (record ? "Geschafft – neue Bestzeit!" : `Geschafft in ${formatSpan(game.ms)}.`) : game.status === "lost" ? "Boom. Versuch es nochmal." : game.status === "ready" ? "Tippe ein Feld an. Der erste Zug ist sicher." : "Rechtsklick oder Flaggen-Modus setzt Flaggen.";

  return (
    <div className="nova-w-card pk-minesweeper-hangman-card">
      <CardHead icon={Bomb} title="Minesweeper">
        <span className="pk-minesweeper-hangman-stat" title="Noch nicht markierte Minen">
          <Flag size={12} /> {mines - flags}
        </span>
        <span className="pk-minesweeper-hangman-stat">{formatSpan(elapsed)}</span>
        <button type="button" className="nova-w-icon-btn" aria-label="Neues Spiel" title="Neues Spiel" onClick={() => start(game.level)}>
          <RotateCcw size={13} />
        </button>
      </CardHead>
      <Chips
        label="Größe"
        value={game.level}
        options={LEVEL_OPTIONS}
        onChange={(level) => {
          setConfig({ level });
          start(level);
        }}
      />
      <div className="pk-minesweeper-hangman-board" data-over={game.status} style={{ "--cols": w, "--rows": h } as CSSProperties} role="grid" aria-label="Minenfeld">
        {game.open.map((open, i) => {
          const mine = game.mine[i] === true;
          const flagged = game.flag[i] === true;
          const number = open && !mine ? adjacent(game, i) : 0;
          return (
            <button
              key={i}
              type="button"
              role="gridcell"
              className="pk-minesweeper-hangman-cell"
              data-open={open || undefined}
              data-flag={flagged || undefined}
              data-mine={(open && mine) || undefined}
              data-wrong={(game.status === "lost" && flagged && !mine) || undefined}
              data-n={number || undefined}
              disabled={over && !open && !flagged}
              aria-label={open ? (mine ? "Mine" : number ? `${number}` : "leer") : flagged ? "Flagge" : "verdeckt"}
              onClick={() => click(i)}
              onContextMenu={(event) => {
                event.preventDefault();
                commit(flagField(game, i));
              }}
            >
              {open && mine ? <Bomb size={15} strokeWidth={2.4} /> : flagged ? <Flag size={14} strokeWidth={2.4} /> : number ? number : null}
            </button>
          );
        })}
      </div>
      <p className="pk-minesweeper-hangman-status" data-state={game.status}>
        {status}
      </p>
      <div className="nova-w-row">
        <Btn tone={flagMode ? "primary" : "plain"} onClick={() => setFlagMode((on) => !on)} label="Flaggen-Modus">
          <Flag size={14} /> Flagge
        </Btn>
        {over && (
          <Btn tone="primary" onClick={() => start(game.level)}>
            <RotateCcw size={14} /> Nochmal
          </Btn>
        )}
      </div>
      <p className="nova-w-foot">
        {best !== null ? `Bestzeit ${LEVELS[game.level].label.toLowerCase()}: ${formatSpan(best)}` : "Noch keine Bestzeit"} · {count(data.wins)} {count(data.wins) === 1 ? "Sieg" : "Siege"}
      </p>
    </div>
  );
}

export const minesweeperWidget = defineWidget<MinesConfig>({
  kind: "minesweeper",
  name: "Minesweeper (kleines Feld)",
  description: "Räume ein kleines Minenfeld: Zahlen zeigen, wie viele Minen nebenan lauern.",
  category: "games",
  icon: Bomb,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { level: "mid" },
  keywords: "minesweeper minensucher minen bombe flagge rätsel logik spiel feld",
  cardWidth: 300,
  Tile: MinesTile,
  Card: MinesCard,
});

// ---------------------------------------------------------------------------
// Galgenraten
// ---------------------------------------------------------------------------

type HangCat = "tiere" | "essen" | "orte" | "technik" | "natur" | "alltag";
const HANG_CATS: Record<HangCat, { label: string; words: readonly string[] }> = {
  tiere: { label: "Tiere", words: ["ELEFANT", "KROKODIL", "EICHHÖRNCHEN", "SCHMETTERLING", "NASHORN", "PINGUIN", "FLEDERMAUS", "KÄNGURU", "GIRAFFE", "SEEPFERDCHEN", "MARIENKÄFER", "HAMSTER", "PAPAGEI", "SCHILDKRÖTE", "EISBÄR", "KATZE"] },
  essen: { label: "Essen", words: ["SPAGHETTI", "SCHOKOLADE", "ERDBEERE", "KARTOFFEL", "PFANNKUCHEN", "BRATWURST", "SAUERKRAUT", "BREZEL", "MARMELADE", "HIMBEERE", "GURKENSALAT", "ZWIEBEL", "SEMMEL", "KÄSEKUCHEN", "APFELSTRUDEL", "KNÖDEL"] },
  orte: { label: "Orte", words: ["BAHNHOF", "FLUGHAFEN", "BIBLIOTHEK", "SCHWIMMBAD", "KRANKENHAUS", "MARKTPLATZ", "SPIELPLATZ", "RATHAUS", "LEUCHTTURM", "BAUERNHOF", "SUPERMARKT", "TIERPARK", "BERLIN", "HAMBURG", "MÜNCHEN", "DÜSSELDORF"] },
  technik: { label: "Technik", words: ["TASTATUR", "BILDSCHIRM", "KOPFHÖRER", "LAUTSPRECHER", "PROZESSOR", "FESTPLATTE", "GRAFIKKARTE", "MIKROFON", "DRUCKER", "STECKDOSE", "ROBOTER", "SATELLIT", "TASCHENLAMPE", "BROWSER", "PASSWORT", "SMARTPHONE"] },
  natur: { label: "Natur", words: ["GEWITTER", "REGENBOGEN", "WASSERFALL", "SONNENBLUME", "GEBIRGE", "VULKAN", "NEBEL", "SCHNEEFLOCKE", "LAGERFEUER", "WIESE", "DONNER", "MORGENTAU", "STERNSCHNUPPE", "GLETSCHER", "KASTANIE", "EICHE"] },
  alltag: { label: "Alltag", words: ["REGENSCHIRM", "ZAHNBÜRSTE", "SCHLÜSSEL", "KÜHLSCHRANK", "STAUBSAUGER", "WECKER", "GELDBÖRSE", "KAFFEEMASCHINE", "FAHRRAD", "TASCHENTUCH", "BRIEFKASTEN", "KLEIDERSCHRANK", "HANDTUCH", "SONNENBRILLE", "GEBURTSTAG", "WASCHMASCHINE"] },
};
const HANG_KEYS = Object.keys(HANG_CATS) as HangCat[];
const HANG_OPTIONS: readonly { value: string; label: string }[] = [{ value: "all", label: "Alles" }, ...HANG_KEYS.map((value) => ({ value, label: HANG_CATS[value].label }))];
const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÜ".split("");
const MAX_MISSES = 8;

interface Hang {
  word: string;
  cat: HangCat;
  guessed: string[];
  /** Letters given away (each counts as a miss). */
  hints: number;
}

const missesOf = (g: Hang) => g.guessed.filter((l) => !g.word.includes(l)).length + g.hints;
const solved = (g: Hang) => [...g.word].every((c) => g.guessed.includes(c));
const hangStatus = (g: Hang): "play" | "won" | "lost" => (solved(g) ? "won" : missesOf(g) >= MAX_MISSES ? "lost" : "play");

function newHang(pick: string, recent: readonly string[], rand: Rand = Math.random): Hang {
  const cats = pick in HANG_CATS ? [pick as HangCat] : HANG_KEYS;
  const pool = cats.flatMap((cat) => HANG_CATS[cat].words.map((word) => ({ word, cat })));
  const fresh = pool.filter((entry) => !recent.includes(entry.word));
  const from = fresh.length ? fresh : pool;
  const chosen = from[Math.floor(rand() * from.length)] ?? { word: "GALGEN", cat: "alltag" as HangCat };
  return { word: chosen.word, cat: chosen.cat, guessed: [], hints: 0 };
}

function guessLetter(g: Hang, letter: string): Hang {
  if (hangStatus(g) !== "play" || g.guessed.includes(letter) || !LETTERS.includes(letter)) return g;
  return { ...g, guessed: [...g.guessed, letter] };
}

/** Gives one letter away for a miss; never the last life. */
function giveHint(g: Hang, rand: Rand = Math.random): Hang {
  if (hangStatus(g) !== "play" || missesOf(g) + 1 >= MAX_MISSES) return g;
  const hidden = [...new Set([...g.word].filter((c) => !g.guessed.includes(c)))];
  const letter = hidden[Math.floor(rand() * hidden.length)];
  return letter === undefined ? g : { ...g, guessed: [...g.guessed, letter], hints: g.hints + 1 };
}

const SAVED_HANG = new Map<string, Hang>();

interface HangConfig {
  cat: string;
}
interface HangData {
  wins: number;
  losses: number;
  streak: number;
  bestStreak: number;
  /** The last words (so none comes twice in a row). */
  recent: string[];
}
const HANG_DATA: HangData = { wins: 0, losses: 0, streak: 0, bestStreak: 0, recent: [] };
const recentOf = (data: HangData): string[] => (Array.isArray(data.recent) ? data.recent.filter((w): w is string => typeof w === "string") : []);

/** The gallows with as many parts as there are misses. */
function Gallows({ misses, lost }: { misses: number; lost?: boolean }) {
  const has = (n: number) => misses >= n;
  return (
    <svg className="pk-minesweeper-hangman-gallows" viewBox="0 0 100 110" data-lost={lost || undefined} aria-hidden>
      <g className="pk-minesweeper-hangman-wood">
        {has(1) && <path d="M10 102H62" />}
        {has(2) && <path d="M30 102V10" />}
        {has(3) && <path d="M30 10H72M30 28L48 10" />}
        {has(4) && <path d="M72 10V26" />}
      </g>
      <g className="pk-minesweeper-hangman-man">
        {has(5) && <circle cx="72" cy="34" r="8" />}
        {has(6) && <path d="M72 42V70" />}
        {has(7) && <path d="M72 50L60 62M72 50L84 62" />}
        {has(8) && <path d="M72 70L61 90M72 70L83 90" />}
      </g>
    </svg>
  );
}

function HangTile({ widget, preview, size }: DockWidgetProps<HangConfig>) {
  const [data] = useKeptData(widget.id, HANG_DATA, preview);
  const streak = count(data.streak);
  return (
    <TileBox>
      <span className="pk-minesweeper-hangman-tile">
        <Gallows misses={6} />
        {size === "s" && streak > 0 && <b className="pk-minesweeper-hangman-streak">{streak}</b>}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{streak > 0 ? `Serie ${streak}` : "Galgenraten"}</b>
          <span className="nova-w-small">{count(data.wins) > 0 ? `${count(data.wins)} gelöst` : "Wörter raten"}</span>
        </span>
      )}
    </TileBox>
  );
}

function HangCard({ widget, config, setConfig, preview, keyboard }: DockWidgetProps<HangConfig>) {
  const [data, setData] = useKeptData(widget.id, HANG_DATA, preview);
  const [game, setGame] = useState<Hang>(() => {
    if (preview) return { word: "REGENBOGEN", cat: "natur", guessed: ["E", "N", "R", "S", "T"], hints: 0 };
    return SAVED_HANG.get(widget.id) ?? newHang(config.cat, recentOf(data));
  });
  const status = hangStatus(game);
  const misses = missesOf(game);
  const over = status !== "play";

  const commit = (next: Hang) => {
    if (next === game) return;
    setGame(next);
    if (preview) return;
    SAVED_HANG.set(widget.id, next);
    const end = hangStatus(next);
    if (end === "play" || end === hangStatus(game)) return;
    setData((d) => {
      const streak = end === "won" ? count(d.streak) + 1 : 0;
      return { ...d, wins: count(d.wins) + (end === "won" ? 1 : 0), losses: count(d.losses) + (end === "lost" ? 1 : 0), streak, bestStreak: Math.max(count(d.bestStreak), streak), recent: [...recentOf(d), next.word].slice(-30) };
    });
  };
  const again = (pick: string = config.cat) => {
    const next = newHang(pick, recentOf(data));
    setGame(next);
    if (!preview) SAVED_HANG.set(widget.id, next);
  };

  // Keys, once the card is touched (the dock hands them over).
  const live = useRef({ game, commit, again, over });
  live.current = { game, commit, again, over };
  useEffect(() => {
    if (preview) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.altKey || event.metaKey) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest?.("input, textarea, [contenteditable]")) return;
      if (event.key === "Enter" && !target?.closest?.("button")) {
        if (live.current.over) live.current.again();
        return;
      }
      const letter = event.key.toUpperCase();
      if (event.key.length === 1 && LETTERS.includes(letter)) {
        event.preventDefault();
        live.current.commit(guessLetter(live.current.game, letter));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [preview]);
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );

  const lives = MAX_MISSES - misses;
  const shown = [...game.word];
  const hintOk = !over && misses + 1 < MAX_MISSES;

  return (
    <div className="nova-w-card pk-minesweeper-hangman-card" onPointerDown={() => !preview && keyboard(true)}>
      <CardHead icon={SpellCheck} title="Galgenraten">
        <span className="pk-minesweeper-hangman-stat" title="Übrige Fehlversuche">
          <Heart size={12} /> {lives}
        </span>
        <button type="button" className="nova-w-icon-btn" aria-label="Tipp: ein Buchstabe, kostet ein Leben" title="Tipp (kostet ein Leben)" disabled={!hintOk} onClick={() => commit(giveHint(game))}>
          <Lightbulb size={13} />
        </button>
        <button type="button" className="nova-w-icon-btn" aria-label="Neues Wort" title="Neues Wort" onClick={() => again()}>
          <RotateCcw size={13} />
        </button>
      </CardHead>
      <Chips
        label="Themenbereich"
        value={config.cat}
        options={HANG_OPTIONS}
        onChange={(cat) => {
          setConfig({ cat });
          again(cat);
        }}
      />
      <div className="pk-minesweeper-hangman-stage">
        <Gallows misses={misses} lost={status === "lost"} />
        <div className="pk-minesweeper-hangman-side">
          <span className="nova-w-small">Thema: {HANG_CATS[game.cat].label}</span>
          <b className="pk-minesweeper-hangman-state" data-state={status}>
            {status === "won" ? "Gelöst!" : status === "lost" ? "Verloren" : `${shown.length} Buchstaben`}
          </b>
          <span className="nova-w-small">{count(data.streak) > 0 ? `Serie ${count(data.streak)} · Rekord ${count(data.bestStreak)}` : `${count(data.wins)} gelöst · ${count(data.losses)} verloren`}</span>
        </div>
      </div>
      <div className="pk-minesweeper-hangman-word" aria-label={status === "play" ? "Gesuchtes Wort" : game.word}>
        {shown.map((letter, i) => {
          const known = game.guessed.includes(letter);
          return (
            <span key={i} className="pk-minesweeper-hangman-slot" data-known={known || undefined} data-missed={(!known && status === "lost") || undefined}>
              {known || status === "lost" ? letter : ""}
            </span>
          );
        })}
      </div>
      <div className="pk-minesweeper-hangman-keys" role="group" aria-label="Buchstaben">
        {LETTERS.map((letter) => {
          const tried = game.guessed.includes(letter);
          return (
            <button key={letter} type="button" className="pk-minesweeper-hangman-key" data-state={tried ? (game.word.includes(letter) ? "hit" : "miss") : undefined} disabled={tried || over} onClick={() => commit(guessLetter(game, letter))}>
              {letter}
            </button>
          );
        })}
      </div>
      {over ? (
        <div className="nova-w-row nova-w-row-center">
          <Btn tone="primary" onClick={() => again()}>
            <RotateCcw size={14} /> Nächstes Wort
          </Btn>
        </div>
      ) : (
        <p className="nova-w-foot">Tippe auf einen Buchstaben oder nutze die Tastatur. Acht Fehler sind erlaubt.</p>
      )}
    </div>
  );
}

export const hangmanWidget = defineWidget<HangConfig>({
  kind: "hangman",
  name: "Galgenraten (deutsche Wörter)",
  description: "Errate das gesuchte Wort, bevor der Galgen fertig ist.",
  category: "games",
  icon: SpellCheck,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { cat: "all" },
  keywords: "galgenraten galgenmännchen hangman wörter buchstaben raten wort spiel deutsch",
  cardWidth: 300,
  Tile: HangTile,
  Card: HangCard,
});
