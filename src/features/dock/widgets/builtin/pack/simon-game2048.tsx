import { Brain, Grid2x2, Play, RotateCcw, Trophy, Undo2, Volume2, VolumeX } from "lucide-react";
import { type CSSProperties, type PointerEvent as ReactPointerEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Btn, CardHead, TileBox } from "../../kit";
import { useWidgetData, useWidgetDataRead } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./simon-game2048.css";

// ---------------------------------------------------------------------------
// Shared: what a game keeps (shared by its tile and its card)
// ---------------------------------------------------------------------------

/** A kept count, whatever was kept (a broken entry counts as 0). */
const count = (value: unknown) => (typeof value === "number" && Number.isFinite(value) && value > 0 ? Math.floor(value) : 0);

/** What a game kept over its start values; something that isn't an object gives the start values. */
function tidy<T extends object>(raw: unknown, fallback: T): T {
  return raw && typeof raw === "object" && !Array.isArray(raw) ? { ...fallback, ...(raw as Partial<T>) } : fallback;
}

/** A game's kept state. A picture keeps nothing. */
function useGameData<T extends object>(id: string, fallback: T, preview: boolean) {
  const [raw, setRaw] = useWidgetData<T>(id, fallback, !preview);
  const data = useMemo(() => tidy(raw, fallback), [raw, fallback]);
  const setData = useCallback((change: (now: T) => T) => setRaw((now) => change(tidy(now, fallback))), [setRaw, fallback]);
  return [data, setData] as const;
}

let audioContext: AudioContext | null = null;

/** One soft note, only after something the user did (never in a picture: `on` false). */
function note(frequency: number, ms: number, on: boolean, type: OscillatorType = "sine", gainLevel = 0.06): void {
  if (!on || typeof window === "undefined") return;
  try {
    const Context = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Context) return;
    audioContext ??= new Context();
    const audio = audioContext;
    void audio.resume?.().catch(() => {});
    const at = audio.currentTime + 0.01;
    const length = ms / 1000;
    const tone = audio.createOscillator();
    const gain = audio.createGain();
    tone.type = type;
    tone.frequency.setValueAtTime(frequency, at);
    gain.gain.setValueAtTime(0.0001, at);
    gain.gain.exponentialRampToValueAtTime(gainLevel, at + 0.015);
    gain.gain.exponentialRampToValueAtTime(0.0001, at + length);
    tone.connect(gain).connect(audio.destination);
    tone.start(at);
    tone.stop(at + length + 0.03);
  } catch {
    // No sound where there is none: the game plays on.
  }
}

function SoundToggle({ muted, onToggle }: { muted: boolean | undefined; onToggle: () => void }) {
  return (
    <button type="button" className="nova-w-icon-btn" aria-label={muted ? "Ton einschalten" : "Ton ausschalten"} title={muted ? "Ton an" : "Ton aus"} onClick={onToggle}>
      {muted ? <VolumeX size={13} /> : <Volume2 size={13} />}
    </button>
  );
}

// ---------------------------------------------------------------------------
// Farbfolge merken (Simon)
// ---------------------------------------------------------------------------

interface SimonData {
  best: number;
  games: number;
  muted?: boolean;
}
const SIMON_DATA: SimonData = { best: 0, games: 0 };
const SIMON_SAMPLE: SimonData = { best: 9, games: 14 };
const SIMON_NAMES = ["Grün", "Rot", "Gelb", "Blau"] as const;
const SIMON_TONES = [330, 262, 392, 523] as const;
type SimonPhase = "idle" | "show" | "input" | "over";

/** How long a pad stays lit, and the pause after it: faster with every round. */
const simonOn = (length: number) => Math.max(200, 460 - length * 16);
const simonGap = (length: number) => Math.max(110, 260 - length * 9);

function SimonMini() {
  return (
    <span className="pk-simon-game2048-mini" aria-hidden>
      <i />
      <i />
      <i />
      <i />
    </span>
  );
}

function SimonTile({ widget, preview, size }: DockWidgetProps) {
  const [stored] = useGameData(widget.id, SIMON_DATA, preview);
  const best = count((preview ? SIMON_SAMPLE : stored).best);
  if (size === "s") {
    return (
      <TileBox>
        <span className="pk-simon-game2048-tile-s">
          <SimonMini />
          {best > 0 && <b>{best}</b>}
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox>
      <SimonMini />
      <span className="nova-w-stack">
        <b className="nova-w-big">{best || "–"}</b>
        <span className="nova-w-small">Rekord</span>
      </span>
    </TileBox>
  );
}

function SimonCard({ widget, preview }: DockWidgetProps) {
  const [stored, setData] = useGameData(widget.id, SIMON_DATA, preview);
  const data = preview ? SIMON_SAMPLE : stored;
  const best = count(data.best);
  const [phase, setPhase] = useState<SimonPhase>("idle");
  const [lit, setLit] = useState<number | null>(null);
  const [length, setLength] = useState(0);
  const [pos, setPos] = useState(0);
  const [record, setRecord] = useState(false);
  const timers = useRef<number[]>([]);
  const sequence = useRef<number[]>([]);
  const at = useRef(0);
  const startBest = useRef(0);
  const sounds = useRef(false);
  sounds.current = !preview && !data.muted;

  useEffect(
    () => () => {
      for (const timer of timers.current) window.clearTimeout(timer);
      timers.current = [];
    },
    [],
  );

  const later = (run: () => void, ms: number) => {
    timers.current.push(window.setTimeout(run, ms));
  };

  /** Shows the whole sequence, then hands over. */
  const play = (next: number[]) => {
    sequence.current = next;
    at.current = 0;
    setLength(next.length);
    setPos(0);
    setPhase("show");
    const on = simonOn(next.length);
    const gap = simonGap(next.length);
    next.forEach((pad, i) => {
      const start = 650 + i * (on + gap);
      later(() => {
        setLit(pad);
        note(SIMON_TONES[pad] ?? 330, on, sounds.current);
      }, start);
      later(() => setLit(null), start + on);
    });
    later(() => setPhase("input"), 650 + next.length * (on + gap));
  };

  const start = () => {
    if (preview) return;
    for (const timer of timers.current) window.clearTimeout(timer);
    timers.current = [];
    startBest.current = best;
    setRecord(false);
    setLit(null);
    play([Math.floor(Math.random() * 4)]);
  };

  const press = (pad: number) => {
    if (preview || phase !== "input") return;
    setLit(pad);
    later(() => setLit(null), 170);
    if (pad !== sequence.current[at.current]) {
      note(150, 420, sounds.current, "triangle", 0.08);
      setPhase("over");
      setData((now) => ({ ...now, games: count(now.games) + 1 }));
      return;
    }
    note(SIMON_TONES[pad] ?? 330, 200, sounds.current);
    at.current += 1;
    setPos(at.current);
    if (at.current >= sequence.current.length) {
      const score = sequence.current.length;
      setData((now) => ({ ...now, best: Math.max(count(now.best), score) }));
      if (score > startBest.current) setRecord(true);
      setPhase("show");
      later(() => play([...sequence.current, Math.floor(Math.random() * 4)]), 800);
    }
  };

  const score = phase === "over" ? Math.max(0, length - 1) : phase === "idle" ? 0 : length - 1;
  const hub =
    phase === "idle" ? (
      <>
        <Play size={18} fill="currentColor" />
        <span>Start</span>
      </>
    ) : phase === "over" ? (
      <>
        <RotateCcw size={17} />
        <span>Nochmal</span>
      </>
    ) : (
      <>
        <b>{length}</b>
        <span>Runde</span>
      </>
    );

  return (
    <div className="nova-w-card pk-simon-game2048-simon">
      <CardHead icon={Brain} title="Farbfolge">
        <span className="pk-simon-game2048-best" title="Rekord">
          <Trophy size={12} /> {best}
        </span>
        <SoundToggle muted={data.muted} onToggle={() => setData((now) => ({ ...now, muted: !now.muted }))} />
      </CardHead>
      <div className="pk-simon-game2048-pads" data-phase={phase} role="group" aria-label="Farbfelder">
        {SIMON_NAMES.map((name, pad) => (
          <button key={name} type="button" className="pk-simon-game2048-pad" data-pad={pad} data-lit={lit === pad || undefined} aria-label={name} disabled={preview || phase !== "input"} onPointerDown={(event) => event.button === 0 && press(pad)} onClick={(event) => event.detail === 0 && press(pad)} />
        ))}
        {phase === "idle" || phase === "over" ? (
          <button type="button" className="pk-simon-game2048-hub" data-action aria-label={phase === "idle" ? "Starten" : "Nochmal spielen"} disabled={preview} onClick={start}>
            {hub}
          </button>
        ) : (
          <span className="pk-simon-game2048-hub" aria-live="polite">
            {hub}
          </span>
        )}
      </div>
      <div className="pk-simon-game2048-status" data-phase={phase}>
        {phase === "idle" && <span>Merk dir die Reihenfolge der Farben und tipp sie nach.</span>}
        {phase === "show" && <span>Schau genau hin …</span>}
        {phase === "input" && (
          <>
            <span>Du bist dran</span>
            <span className="pk-simon-game2048-dots" aria-hidden>
              {Array.from({ length }, (_, i) => (
                <i key={i} data-done={i < pos || undefined} />
              ))}
            </span>
          </>
        )}
        {phase === "over" && (
          <span>
            <b>{record ? "Neuer Rekord: " : "Geschafft: "}</b>
            {score} {score === 1 ? "Runde" : "Runden"}
          </span>
        )}
      </div>
    </div>
  );
}

export const simonWidget = defineWidget<Record<string, unknown>>({
  kind: "simon",
  name: "Farbfolge merken",
  description: "Simon-Spiel: Merk dir die leuchtenden Farben und tipp sie in der gleichen Reihenfolge nach.",
  category: "games",
  icon: Brain,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "simon says farbfolge farben merken gedächtnis memory spiel reihenfolge rekord training",
  cardWidth: 280,
  Tile: SimonTile,
  Card: SimonCard,
});

// ---------------------------------------------------------------------------
// 2048
// ---------------------------------------------------------------------------

type Dir = "up" | "down" | "left" | "right";
const SIZE = 4;
const CELLS = SIZE * SIZE;
const KEYS: Record<string, Dir> = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right", w: "up", s: "down", a: "left", d: "right" };

/** The cells of each line, from the edge the tiles slide to. */
const LINES: Record<Dir, number[][]> = (() => {
  const rows = Array.from({ length: SIZE }, (_, r) => Array.from({ length: SIZE }, (_, c) => r * SIZE + c));
  const cols = Array.from({ length: SIZE }, (_, c) => Array.from({ length: SIZE }, (_, r) => r * SIZE + c));
  return { left: rows, right: rows.map((line) => [...line].reverse()), up: cols, down: cols.map((line) => [...line].reverse()) };
})();

/** One line slid to its front: tiles together, equal neighbours merged once. */
function mergeLine(values: readonly number[]): { line: number[]; gained: number; merged: number[] } {
  const tiles = values.filter((v) => v > 0);
  const line: number[] = [];
  const merged: number[] = [];
  let gained = 0;
  for (let i = 0; i < tiles.length; i++) {
    const v = tiles[i] ?? 0;
    if (v === tiles[i + 1]) {
      line.push(v * 2);
      merged.push(line.length - 1);
      gained += v * 2;
      i++;
    } else {
      line.push(v);
    }
  }
  while (line.length < SIZE) line.push(0);
  return { line, gained, merged };
}

function slide(board: readonly number[], dir: Dir): { board: number[]; gained: number; merged: number[]; moved: boolean } {
  const out = [...board];
  const merged: number[] = [];
  let gained = 0;
  let moved = false;
  for (const cells of LINES[dir]) {
    const result = mergeLine(cells.map((cell) => board[cell] ?? 0));
    cells.forEach((cell, k) => {
      const v = result.line[k] ?? 0;
      if (v !== (board[cell] ?? 0)) moved = true;
      out[cell] = v;
      if (result.merged.includes(k)) merged.push(cell);
    });
    gained += result.gained;
  }
  return { board: out, gained, merged, moved };
}

/** A new 2 (mostly) or 4 on a free cell; `at` -1 when the board is full. */
function spawn(board: readonly number[]): { board: number[]; at: number } {
  const free: number[] = [];
  board.forEach((v, i) => {
    if (!v) free.push(i);
  });
  const out = [...board];
  if (!free.length) return { board: out, at: -1 };
  const at = free[Math.floor(Math.random() * free.length)] ?? 0;
  out[at] = Math.random() < 0.9 ? 2 : 4;
  return { board: out, at };
}

function canMove(board: readonly number[]): boolean {
  for (let i = 0; i < CELLS; i++) {
    const v = board[i] ?? 0;
    if (!v) return true;
    if (i % SIZE < SIZE - 1 && v === board[i + 1]) return true;
    if (i < CELLS - SIZE && v === board[i + SIZE]) return true;
  }
  return false;
}

/** A kept board, or null when there is none (or a broken one). */
function readBoard(raw: unknown): number[] | null {
  if (!Array.isArray(raw) || raw.length !== CELLS) return null;
  const board: number[] = [];
  for (const v of raw) {
    if (typeof v !== "number" || !Number.isInteger(v) || v < 0 || v > 131072 || (v > 0 && (v < 2 || (v & (v - 1)) !== 0))) return null;
    board.push(v);
  }
  return board.some((v) => v > 0) ? board : null;
}

interface Game2048 {
  best: number;
  board: number[];
  score: number;
  /** One move back. */
  prev: { board: number[]; score: number } | null;
  /** 2048 was reached; `go`: and the player plays on. */
  won?: boolean;
  go?: boolean;
}
const GAME_DATA: Game2048 = { best: 0, board: [], score: 0, prev: null };
const GAME_SAMPLE: Game2048 = { best: 12480, board: [2, 4, 8, 16, 4, 32, 64, 128, 2, 8, 256, 512, 0, 2, 4, 1024], score: 5320, prev: null };

function newGame(now: Game2048): Game2048 {
  return { best: count(now.best), board: spawn(spawn(new Array<number>(CELLS).fill(0)).board).board, score: 0, prev: null };
}

/** Colours of a value: warm for the middle, gold at 2048, violet beyond. */
function tileColors(value: number): CSSProperties {
  const palette: Record<number, [string, string]> = {
    2: ["#303748", "#e8ecf6"],
    4: ["#3b4560", "#f2f4fb"],
    8: ["#e58a3c", "#fff8ee"],
    16: ["#ea7a31", "#fff8ee"],
    32: ["#ef6a3b", "#fff"],
    64: ["#ee4f48", "#fff"],
    128: ["#e6c14a", "#1d1604"],
    256: ["#e2bd36", "#1d1604"],
    512: ["#dcb82a", "#1d1604"],
    1024: ["#d4b01c", "#1d1604"],
    2048: ["#ffd23f", "#1d1604"],
  };
  const [bg, fg] = palette[value] ?? ["#9b6bff", "#fff"];
  return { "--bg": bg, "--fg": fg } as CSSProperties;
}

function MiniBoard({ board }: { board: readonly number[] }) {
  return (
    <span className="pk-simon-game2048-miniboard" aria-hidden>
      {board.map((v, i) => (
        <i key={i} style={v ? tileColors(v) : undefined} data-on={v > 0 || undefined} />
      ))}
    </span>
  );
}

function Game2048Tile({ widget, preview, size }: DockWidgetProps) {
  const [stored] = useGameData(widget.id, GAME_DATA, preview);
  const data = preview ? GAME_SAMPLE : stored;
  const board = readBoard(data.board);
  const best = count(data.best);
  if (size === "s") {
    return <TileBox>{board ? <MiniBoard board={board} /> : <b className="pk-simon-game2048-label">2048</b>}</TileBox>;
  }
  return (
    <TileBox>
      {board ? <MiniBoard board={board} /> : <b className="pk-simon-game2048-label">2048</b>}
      <span className="nova-w-stack">
        <b className="nova-w-big">{board ? count(data.score) : best || "–"}</b>
        <span className="nova-w-small">{board ? "Punkte" : "Rekord"}</span>
      </span>
    </TileBox>
  );
}

function Game2048Card({ widget, preview, keyboard }: DockWidgetProps) {
  const [stored, setData] = useGameData(widget.id, GAME_DATA, preview);
  const read = useWidgetDataRead(widget.id);
  const data = preview ? GAME_SAMPLE : stored;
  const board = readBoard(data.board);
  const score = count(data.score);
  const best = Math.max(count(data.best), score);
  const over = board !== null && !canMove(board);
  const asked = board !== null && Boolean(data.won) && !data.go;
  const blocked = board === null || over || asked;
  const [fx, setFx] = useState<{ n: number; merged: number[]; fresh: number }>({ n: 0, merged: [], fresh: -1 });
  const [confirm, setConfirm] = useState(false);
  const none = board === null;
  const down = useRef<{ x: number; y: number } | null>(null);

  // The first time there is no game yet: deal one (once what was kept is read).
  useEffect(() => {
    if (preview || !read || !none) return;
    setData((now) => newGame(now));
  }, [preview, read, none, setData]);

  // The arrow keys belong to the game while its card is open.
  useEffect(() => {
    if (preview) return;
    keyboard(true);
    return () => keyboard(false);
  }, [keyboard, preview]);

  useEffect(() => {
    if (!confirm) return;
    const timer = window.setTimeout(() => setConfirm(false), 3000);
    return () => window.clearTimeout(timer);
  }, [confirm]);

  const act = (dir: Dir) => {
    if (preview || blocked || !board) return;
    const moved = slide(board, dir);
    if (!moved.moved) return;
    const next = spawn(moved.board);
    const total = score + moved.gained;
    const reached = next.board.some((v) => v >= 2048);
    setFx((now) => ({ n: now.n + 1, merged: moved.merged, fresh: next.at }));
    setData((now) => ({ ...now, board: next.board, score: total, best: Math.max(count(now.best), total), prev: { board, score }, won: Boolean(now.won) || reached }));
  };
  const undo = () => {
    const back = data.prev;
    if (preview || !back || !readBoard(back.board)) return;
    setFx((now) => ({ n: now.n + 1, merged: [], fresh: -1 }));
    setData((now) => ({ ...now, board: back.board, score: count(back.score), prev: null, won: now.go ? Boolean(now.won) : back.board.some((v) => v >= 2048) }));
  };
  const restart = () => {
    if (preview) return;
    setConfirm(false);
    setFx((now) => ({ n: now.n + 1, merged: [], fresh: -1 }));
    setData((now) => newGame(now));
  };
  const onNew = () => {
    if (score > 0 && !over && !confirm) return setConfirm(true);
    restart();
  };

  const live = useRef({ act, undo });
  live.current = { act, undo };
  useEffect(() => {
    if (preview) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.altKey || event.metaKey) return;
      if ((event.target as HTMLElement | null)?.closest?.("input, textarea, [contenteditable]")) return;
      const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
      const dir = KEYS[key];
      if (dir) {
        event.preventDefault();
        live.current.act(dir);
      } else if (key === "z") {
        event.preventDefault();
        live.current.undo();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [preview]);

  const onDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    if (!preview) keyboard(true);
    down.current = { x: event.clientX, y: event.clientY };
  };
  const onUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    const from = down.current;
    down.current = null;
    if (!from) return;
    const dx = event.clientX - from.x;
    const dy = event.clientY - from.y;
    if (Math.max(Math.abs(dx), Math.abs(dy)) < 24) return;
    act(Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? "right" : "left") : dy > 0 ? "down" : "up");
  };

  const cells = board ?? new Array<number>(CELLS).fill(0);
  return (
    <div className="nova-w-card pk-simon-game2048-card">
      <CardHead icon={Grid2x2} title="2048">
        <span className="pk-simon-game2048-best" title="Rekord">
          <Trophy size={12} /> {best}
        </span>
      </CardHead>
      <div className="pk-simon-game2048-scorebar">
        <span className="pk-simon-game2048-score">
          <b key={score}>{score}</b>
          <span>Punkte</span>
        </span>
        <span className="pk-simon-game2048-actions">
          <Btn round label="Einen Zug zurück (Z)" disabled={preview || !data.prev} onClick={undo}>
            <Undo2 size={15} />
          </Btn>
          <Btn tone={confirm ? "danger" : "plain"} label="Neues Spiel" disabled={preview} onClick={onNew}>
            {confirm ? "Sicher?" : "Neu"}
          </Btn>
        </span>
      </div>
      <div className="pk-simon-game2048-board" onPointerDown={onDown} onPointerUp={onUp} onPointerCancel={() => (down.current = null)} aria-label="Spielfeld">
        {cells.map((v, i) => {
          const pop = fx.fresh === i;
          const merge = fx.merged.includes(i);
          return (
            <span
              key={pop || merge ? `${i}-${fx.n}` : i}
              className="pk-simon-game2048-cell"
              data-v={v || undefined}
              data-digits={v ? String(v).length : undefined}
              data-pop={pop || undefined}
              data-merge={merge || undefined}
              style={v ? tileColors(v) : undefined}
            >
              {v || ""}
            </span>
          );
        })}
        {over && (
          <div className="pk-simon-game2048-overlay">
            <b>Keine Züge mehr</b>
            <span>{score} Punkte</span>
            <Btn tone="primary" onClick={restart}>
              <RotateCcw size={14} /> Nochmal
            </Btn>
          </div>
        )}
        {asked && (
          <div className="pk-simon-game2048-overlay" data-win>
            <b>2048 geschafft!</b>
            <span>{score} Punkte</span>
            <span className="pk-simon-game2048-overlay-row">
              <Btn tone="primary" onClick={() => setData((now) => ({ ...now, go: true }))}>
                Weiterspielen
              </Btn>
              <Btn onClick={restart}>Neu</Btn>
            </span>
          </div>
        )}
      </div>
      <p className="nova-w-foot">Pfeiltasten, WASD oder wischen. Z nimmt den letzten Zug zurück.</p>
    </div>
  );
}

export const game2048Widget = defineWidget<Record<string, unknown>>({
  kind: "game2048",
  name: "2048",
  description: "Schieb die Zahlen zusammen, bis die 2048 erscheint. Dein Spielstand bleibt erhalten.",
  category: "games",
  icon: Grid2x2,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "2048 zahlen puzzle schieben spiel pfeiltasten kacheln highscore merge",
  cardWidth: 300,
  Tile: Game2048Tile,
  Card: Game2048Card,
});
