import { Delete, Flame, Keyboard, Lightbulb, Play, RotateCcw, Shuffle, SkipForward, Trophy } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Btn, CardHead, Chips, Ring, Spark, TileBox } from "../../kit";
import { formatSpan, useNow, useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./typing-anagram.css";

// ---------------------------------------------------------------------------
// Shared
// ---------------------------------------------------------------------------

type Rand = () => number;

/** A copy in random order (Fisher–Yates). */
function shuffled<T>(list: readonly T[], rand: Rand = Math.random): T[] {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1));
    const a = out[i] as T;
    out[i] = out[j] as T;
    out[j] = a;
  }
  return out;
}

const num = (value: unknown, fallback = 0): number => (typeof value === "number" && Number.isFinite(value) && value >= 0 ? value : fallback);

/** A key the game wants: not with Ctrl/Alt/Meta, not while a text field has the keyboard. */
function gameTarget(event: KeyboardEvent): boolean {
  if (event.ctrlKey || event.altKey || event.metaKey) return false;
  const target = event.target as HTMLElement | null;
  return !target?.closest?.("input, textarea, [contenteditable]");
}

/** A focused button handles its own Enter. */
const onButton = (event: KeyboardEvent) => Boolean((event.target as HTMLElement | null)?.closest?.("button"));

// ---------------------------------------------------------------------------
// Tipptrainer
// ---------------------------------------------------------------------------

const WORDS = (
  "haus baum wasser feuer licht schatten fenster tisch stuhl buch papier stift kaffee brot butter milch apfel birne sonne mond stern wolke regen schnee wind sommer winter herbst frühling " +
  "garten wiese wald berg tal fluss meer strand insel straße brücke stadt dorf schule arbeit freund familie mutter vater bruder schwester kind hund katze pferd vogel fisch blume " +
  "computer maus tastatur bildschirm spiel musik lied tanz film bild farbe zeit stunde minute woche monat jahr morgen abend nacht tag heute gestern immer niemals vielleicht schnell " +
  "langsam groß klein neu alt jung stark leicht schwer warm kalt hell dunkel laut leise gut schön lustig ruhig müde wach hungrig glücklich laufen springen schwimmen lesen schreiben " +
  "lachen denken fragen antworten suchen finden bauen malen singen kochen backen reisen träumen helfen lernen verstehen zeigen öffnen schließen beginnen gewinnen"
).split(" ");

const TYPING_SECONDS = [15, 30, 60] as const;

interface TypingData {
  best: number;
  bestAcc: number;
  rounds: number;
  history: number[];
  seconds: number;
}
const TYPING_DATA: TypingData = { best: 0, bestAcc: 0, rounds: 0, history: [], seconds: 30 };
const TYPING_SAMPLE: TypingData = { best: 54, bestAcc: 97, rounds: 12, history: [31, 38, 36, 44, 41, 49, 47, 52, 54, 50, 53, 54], seconds: 30 };

function tidyTyping(raw: unknown): TypingData {
  const r = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  const seconds = num(r.seconds, 30);
  return {
    best: num(r.best),
    bestAcc: num(r.bestAcc),
    rounds: num(r.rounds),
    history: Array.isArray(r.history) ? r.history.filter((v): v is number => typeof v === "number" && Number.isFinite(v)).slice(-12) : [],
    seconds: TYPING_SECONDS.some((s) => s === seconds) ? seconds : 30,
  };
}

function useTypingData(id: string, preview: boolean) {
  const [raw, setRaw] = useWidgetData<TypingData>(id, TYPING_DATA, !preview);
  const stored = useMemo(() => tidyTyping(raw), [raw]);
  const data = preview && stored.rounds === 0 ? TYPING_SAMPLE : stored;
  const setData = useCallback((change: (now: TypingData) => TypingData) => setRaw((now) => change(tidyTyping(now))), [setRaw]);
  return [data, setData] as const;
}

interface TypePlay {
  words: string[];
  index: number;
  typed: string;
  /** Null until the first key: the clock waits for you. */
  startedAt: number | null;
  correctChars: number;
  right: number;
  wrong: number;
  keys: number;
  misses: number;
}

function newTypePlay(rand: Rand = Math.random): TypePlay {
  const words = [...shuffled(WORDS, rand), ...shuffled(WORDS, rand)].filter((w, i, all) => w !== all[i - 1]);
  return { words, index: 0, typed: "", startedAt: null, correctChars: 0, right: 0, wrong: 0, keys: 0, misses: 0 };
}

/** One key into the round: a letter, Backspace, or a space (the word is done). */
function typeKey(p: TypePlay, key: string, now: number): TypePlay {
  const word = p.words[p.index] ?? "";
  if (key === "Backspace") return { ...p, typed: p.typed.slice(0, -1) };
  if (key === " ") {
    if (!p.typed) return p;
    const ok = p.typed.toLowerCase() === word.toLowerCase();
    return { ...p, index: p.index + 1, typed: "", right: p.right + (ok ? 1 : 0), wrong: p.wrong + (ok ? 0 : 1), correctChars: p.correctChars + (ok ? word.length + 1 : 0) };
  }
  if (key.length !== 1 || p.typed.length >= word.length + 6) return p;
  const miss = key.toLowerCase() !== (word[p.typed.length] ?? "").toLowerCase();
  return { ...p, typed: p.typed + key, startedAt: p.startedAt ?? now, keys: p.keys + 1, misses: p.misses + (miss ? 1 : 0) };
}

const typingWpm = (correctChars: number, seconds: number): number => Math.round(correctChars / 5 / (Math.max(1, seconds) / 60));
const accuracy = (p: TypePlay): number => (p.keys ? Math.round(((p.keys - p.misses) / p.keys) * 100) : 100);
const wpmLabel = (wpm: number): string => (wpm < 20 ? "Gemütlich" : wpm < 40 ? "Solide" : wpm < 60 ? "Flink" : wpm < 80 ? "Schnell" : "Rasant");

function TypingTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useTypingData(widget.id, preview);
  const best = data.best;
  if (size === "s") {
    return (
      <TileBox className="pk-typing-anagram-typing">
        <span className="pk-typing-anagram-tile">
          <Keyboard className="pk-typing-anagram-tile-icon" aria-hidden />
          <span className="pk-typing-anagram-tile-num">
            {best || "–"}
            <small>WPM</small>
          </span>
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox className="pk-typing-anagram-typing">
      <span className="pk-typing-anagram-chip" aria-hidden>
        <Keyboard />
      </span>
      <span className="nova-w-stack">
        <b className="nova-w-big">{best || "–"}</b>
        <span className="nova-w-small">{best ? "WPM · Rekord" : "Wörter/Min."}</span>
      </span>
      {size === "l" && data.history.length > 1 && <Spark className="pk-typing-anagram-tile-spark" values={data.history} height={34} />}
    </TileBox>
  );
}

function TypingCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useTypingData(widget.id, preview);
  const [status, setStatus] = useState<"ready" | "playing" | "done">("ready");
  const [play, setPlay] = useState<TypePlay | null>(null);
  const [result, setResult] = useState<{ wpm: number; acc: number; right: number; wrong: number; record: boolean } | null>(null);
  const duration = data.seconds * 1000;
  const running = status === "playing" && play !== null && play.startedAt !== null;
  const now = useNow(200, running);
  const left = running && play && play.startedAt !== null ? Math.max(0, play.startedAt + duration - now) : duration;

  const grab = () => {
    if (!preview) keyboard(true);
  };
  const start = () => {
    grab();
    (document.activeElement as HTMLElement | null)?.blur?.();
    setPlay(newTypePlay());
    setResult(null);
    setStatus("playing");
  };
  const finish = (p: TypePlay) => {
    const wpm = typingWpm(p.correctChars, data.seconds);
    const acc = accuracy(p);
    const record = wpm > data.best && wpm > 0;
    setResult({ wpm, acc, right: p.right, wrong: p.wrong, record });
    setStatus("done");
    setData((d) => ({ ...d, best: Math.max(d.best, wpm), bestAcc: record ? acc : d.bestAcc, rounds: d.rounds + 1, history: [...d.history, wpm].slice(-12) }));
  };

  const live = useRef({ finish });
  live.current = { finish };
  useEffect(() => {
    if (!preview && status === "playing" && play && play.startedAt !== null && left <= 0) live.current.finish(play);
  }, [preview, status, play, left]);
  useEffect(() => {
    if (preview || status !== "playing") return;
    const onKey = (event: KeyboardEvent) => {
      if (!gameTarget(event)) return;
      const key = event.key;
      if (key === "Enter" && onButton(event)) return;
      if (key !== "Backspace" && key !== "Enter" && key.length !== 1) return;
      event.preventDefault();
      const mapped = key === "Enter" ? " " : key;
      setPlay((p) => (p ? typeKey(p, mapped, Date.now()) : p));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [preview, status]);
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );

  const elapsed = duration - left;
  const livePlay = status === "playing" ? play : null;
  const liveWpm = livePlay && elapsed >= 3000 ? Math.round(livePlay.correctChars / 5 / (elapsed / 60_000)) : null;
  const word = livePlay?.words[livePlay.index] ?? "";

  return (
    <div className="nova-w-card pk-typing-anagram-card">
      <CardHead icon={Keyboard} title="Tipptrainer">
        <span className="pk-typing-anagram-best">
          <Trophy size={12} /> {data.best || "–"}
        </span>
      </CardHead>
      {livePlay ? (
        <>
          <div className="pk-typing-anagram-top">
            <Ring value={left / duration} size={3} width={3.4} color={left < 6000 && livePlay.startedAt !== null ? "#fb7185" : "var(--dock-accent)"}>
              <b className="pk-typing-anagram-secs">{Math.ceil(left / 1000)}</b>
            </Ring>
            <span className="pk-typing-anagram-live">
              <b>{liveWpm ?? "–"}</b>
              <span>Wörter/Min.</span>
            </span>
            <span className="pk-typing-anagram-live pk-typing-anagram-acc">
              <b>{accuracy(livePlay)}%</b>
              <span>Treffer</span>
            </span>
          </div>
          <div className="pk-typing-anagram-stage" aria-live="off">
            <span className="pk-typing-anagram-word">
              {word.split("").map((ch, i) => {
                const typed = livePlay.typed[i];
                const state = typed === undefined ? (i === livePlay.typed.length ? "cursor" : "todo") : typed.toLowerCase() === ch.toLowerCase() ? "ok" : "bad";
                return (
                  <span key={i} data-s={state}>
                    {ch}
                  </span>
                );
              })}
              {livePlay.typed
                .slice(word.length)
                .split("")
                .map((ch, i) => (
                  <span key={`x${i}`} data-s="bad">
                    {ch}
                  </span>
                ))}
            </span>
            <span className="pk-typing-anagram-next">
              {livePlay.words.slice(livePlay.index + 1, livePlay.index + 4).map((w, i) => (
                <span key={`${livePlay.index}-${i}`}>{w}</span>
              ))}
            </span>
          </div>
          <span className="nova-w-foot pk-typing-anagram-hint">{livePlay.startedAt === null ? "Tipp los – die Uhr startet mit dem ersten Buchstaben." : "Leertaste für das nächste Wort."}</span>
        </>
      ) : status === "done" && result ? (
        <div className="pk-typing-anagram-done">
          <span className="pk-typing-anagram-label">{wpmLabel(result.wpm)}</span>
          <b className="pk-typing-anagram-final">{result.wpm}</b>
          <span className="pk-typing-anagram-unit">Wörter pro Minute</span>
          {result.record && (
            <em className="pk-typing-anagram-record">
              <Trophy size={13} /> Neuer Rekord!
            </em>
          )}
          <div className="pk-typing-anagram-stats">
            <span>
              <b>{result.right}</b> richtig
            </span>
            <span>
              <b>{result.wrong}</b> daneben
            </span>
            <span>
              <b>{result.acc}%</b> Treffer
            </span>
          </div>
          <Btn tone="primary" wide onClick={start}>
            <RotateCcw size={14} /> Nochmal
          </Btn>
        </div>
      ) : (
        <div className="pk-typing-anagram-intro">
          <span className="pk-typing-anagram-keys" aria-hidden>
            {["T", "I", "P", "P", "E", "N"].map((k, i) => (
              <i key={i}>{k}</i>
            ))}
          </span>
          <b>Wie schnell tippst du?</b>
          <span>Tippe die Wörter ab. Die Uhr startet erst mit dem ersten Buchstaben.</span>
          <Chips label="Dauer" value={data.seconds} options={TYPING_SECONDS.map((s) => ({ value: s, label: `${s} s` }))} onChange={(seconds) => setData((d) => ({ ...d, seconds }))} />
          <Btn tone="primary" wide onClick={start}>
            <Play size={14} fill="currentColor" /> Los geht’s
          </Btn>
          <span className="nova-w-foot">{data.rounds ? `${data.rounds} Runden · beste Trefferquote ${data.bestAcc}%` : "Leertaste = nächstes Wort, Rücktaste korrigiert."}</span>
        </div>
      )}
    </div>
  );
}

export const typingWidget = defineWidget<Record<string, unknown>>({
  kind: "typing",
  name: "Tipptrainer",
  description: "Wie schnell tippst du? Wörter pro Minute messen und den Rekord knacken.",
  category: "learn",
  icon: Keyboard,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "tippen tastatur schreiben geschwindigkeit wpm wörter pro minute zehnfinger training keyboard speed typing",
  cardWidth: 300,
  Tile: TypingTile,
  Card: TypingCard,
});

// ---------------------------------------------------------------------------
// Wortsalat
// ---------------------------------------------------------------------------

const SALAD = (
  "TISCH STUHL LAMPE BLUME WOLKE SONNE NACHT BRIEF APFEL BIRNE KATZE PFERD WIESE STERN SCHAF TASCHE BANANE MÜHLE BRÜCKE GARTEN WINTER SOMMER HERBST KUCHEN SCHULE FREUND BÄCKER STRAND LAPTOP " +
  "FENSTER FLASCHE KLAVIER GITARRE ELEFANT PINGUIN LIBELLE FAHRRAD MONITOR KAFFEE DELFIN MASCHINE COMPUTER TASTATUR KROKODIL ERDBEERE FRÜHLING FLUGZEUG " +
  "SCHLÜSSEL SCHOKOLADE KARTOFFEL ABENTEUER BILDSCHIRM REGENBOGEN GEBURTSTAG"
).split(" ");
const SALAD_ROUND = 8;

interface SaladData {
  best: number;
  bestStreak: number;
  rounds: number;
  solved: number;
}
const SALAD_DATA: SaladData = { best: 0, bestStreak: 0, rounds: 0, solved: 0 };
const SALAD_SAMPLE: SaladData = { best: 420, bestStreak: 6, rounds: 9, solved: 58 };

function tidySalad(raw: unknown): SaladData {
  const r = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  return { best: num(r.best), bestStreak: num(r.bestStreak), rounds: num(r.rounds), solved: num(r.solved) };
}

function useSaladData(id: string, preview: boolean) {
  const [raw, setRaw] = useWidgetData<SaladData>(id, SALAD_DATA, !preview);
  const stored = useMemo(() => tidySalad(raw), [raw]);
  const data = preview && stored.rounds === 0 ? SALAD_SAMPLE : stored;
  const setData = useCallback((change: (now: SaladData) => SaladData) => setRaw((now) => change(tidySalad(now))), [setRaw]);
  return [data, setData] as const;
}

interface Letter {
  id: number;
  ch: string;
}
interface SaladFlash {
  kind: "right" | "wrong" | "skip";
  key: number;
  points: number;
}
interface SaladPlay {
  words: string[];
  index: number;
  tiles: Letter[];
  picked: number[];
  hints: number;
  score: number;
  solved: number;
  streak: number;
  topStreak: number;
  /** One mark per word of the round: solved, skipped. */
  marks: ("done" | "skip")[];
  startedAt: number;
  flash: SaladFlash | null;
  seq: number;
}

/** The word's letters in a muddle that is never the word itself. */
function muddle(word: string, rand: Rand = Math.random): Letter[] {
  const letters = word.split("");
  let mixed = shuffled(letters, rand);
  for (let tries = 0; tries < 20 && mixed.join("") === word; tries++) mixed = shuffled(letters, rand);
  if (mixed.join("") === word && mixed.length > 1) mixed = [...mixed.slice(1), mixed[0] as string];
  return mixed.map((ch, id) => ({ id, ch }));
}

/** Eight words, the short ones first. */
function pickRound(rand: Rand = Math.random): string[] {
  return shuffled(SALAD, rand)
    .slice(0, SALAD_ROUND)
    .sort((a, b) => a.length - b.length);
}

function newSaladPlay(now: number, rand: Rand = Math.random): SaladPlay {
  const words = pickRound(rand);
  return { words, index: 0, tiles: muddle(words[0] ?? "", rand), picked: [], hints: 0, score: 0, solved: 0, streak: 0, topStreak: 0, marks: [], startedAt: now, flash: null, seq: 0 };
}

function advance(p: SaladPlay): SaladPlay {
  const index = p.index + 1;
  const next = p.words[index];
  return { ...p, index, tiles: next ? muddle(next) : [], picked: [], hints: 0, flash: null };
}

const guessOf = (p: SaladPlay, picked: readonly number[]): string => picked.map((id) => p.tiles.find((t) => t.id === id)?.ch ?? "").join("");

/** All slots full: right (points, the word stays lit) or wrong. */
function judge(p: SaladPlay, picked: number[]): SaladPlay {
  const word = p.words[p.index] ?? "";
  if (guessOf(p, picked) === word) {
    const points = Math.max(5, word.length * 10 - p.hints * 8) + Math.min(4, p.streak) * 5;
    const streak = p.streak + 1;
    return { ...p, picked, score: p.score + points, solved: p.solved + 1, streak, topStreak: Math.max(p.topStreak, streak), marks: [...p.marks, "done"], flash: { kind: "right", key: p.seq + 1, points }, seq: p.seq + 1 };
  }
  return { ...p, picked, streak: 0, flash: { kind: "wrong", key: p.seq + 1, points: 0 }, seq: p.seq + 1 };
}

function SaladTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useSaladData(widget.id, preview);
  const letters = (
    <span className="pk-typing-anagram-letters" aria-hidden>
      <i>W</i>
      <i>O</i>
      <i>R</i>
      <i>T</i>
    </span>
  );
  if (size === "s") {
    return (
      <TileBox className="pk-typing-anagram-salad">
        <span className="pk-typing-anagram-tile">
          {letters}
          {data.best > 0 && <span className="pk-typing-anagram-tile-num">{data.best}</span>}
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox className="pk-typing-anagram-salad">
      {letters}
      <span className="nova-w-stack">
        <b className="nova-w-big">{data.best || "–"}</b>
        <span className="nova-w-small">{data.best ? "Punkte · Rekord" : "Buchstaben ordnen"}</span>
      </span>
      {size === "l" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{data.solved}</b>
          <span className="nova-w-small">gelöst</span>
        </span>
      )}
    </TileBox>
  );
}

function SaladCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useSaladData(widget.id, preview);
  const [status, setStatus] = useState<"ready" | "playing" | "done">("ready");
  const [play, setPlay] = useState<SaladPlay | null>(null);
  const [record, setRecord] = useState(false);
  const [took, setTook] = useState(0);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const word = play?.words[play.index] ?? "";
  const locked = Boolean(play?.flash);

  const grab = () => {
    if (!preview) keyboard(true);
  };
  const later = (ms: number, change: (p: SaladPlay) => SaladPlay) => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setPlay((p) => (p ? change(p) : p)), ms);
  };
  const start = () => {
    grab();
    if (timer.current) clearTimeout(timer.current);
    setPlay(newSaladPlay(Date.now()));
    setRecord(false);
    setStatus("playing");
  };
  /** After a judgement: the right word shines a moment, the wrong one clears. */
  const settle = (p: SaladPlay, picked: number[]) => {
    const judged = judge(p, picked);
    setPlay(judged);
    if (judged.flash?.kind === "right") later(800, advance);
    else later(600, (q) => ({ ...q, picked: [], flash: null }));
  };
  const pick = (id: number) => {
    if (!play || locked || play.picked.includes(id) || !play.tiles.some((t) => t.id === id)) return;
    const picked = [...play.picked, id];
    if (picked.length >= word.length) settle(play, picked);
    else setPlay({ ...play, picked });
  };
  const back = () => {
    if (!play || locked) return;
    setPlay({ ...play, picked: play.picked.slice(0, -1) });
  };
  const unpick = (slot: number) => {
    if (!play || locked) return;
    setPlay({ ...play, picked: play.picked.filter((_, i) => i !== slot) });
  };
  const type = (key: string) => {
    if (!play || locked || key.length !== 1) return;
    const up = key.toUpperCase();
    if (up.length !== 1) return;
    const tile = play.tiles.find((t) => t.ch === up && !play.picked.includes(t.id));
    if (tile) pick(tile.id);
  };
  const hint = () => {
    if (!play || locked) return;
    let prefix = 0;
    while (prefix < play.picked.length && guessOf(play, [play.picked[prefix] as number]) === word[prefix]) prefix++;
    const kept = play.picked.slice(0, prefix);
    const tile = play.tiles.find((t) => t.ch === word[prefix] && !kept.includes(t.id));
    if (!tile) return;
    const picked = [...kept, tile.id];
    const next = { ...play, hints: play.hints + 1 };
    if (picked.length >= word.length) settle(next, picked);
    else setPlay({ ...next, picked });
  };
  const skip = () => {
    if (!play || locked) return;
    setPlay({ ...play, picked: [], streak: 0, marks: [...play.marks, "skip"], flash: { kind: "skip", key: play.seq + 1, points: 0 }, seq: play.seq + 1 });
    later(1100, advance);
  };
  const remix = () => {
    if (!play || locked) return;
    setPlay({ ...play, tiles: shuffled(play.tiles) });
  };
  const finish = (p: SaladPlay) => {
    const isRecord = p.score > data.best;
    setTook(Date.now() - p.startedAt);
    setRecord(isRecord);
    setStatus("done");
    setData((d) => ({ best: Math.max(d.best, p.score), bestStreak: Math.max(d.bestStreak, p.topStreak), rounds: d.rounds + 1, solved: d.solved + p.solved }));
  };

  const livePlay = useRef({ type, back, finish });
  livePlay.current = { type, back, finish };
  useEffect(() => {
    if (status === "playing" && play && play.index >= play.words.length) livePlay.current.finish(play);
  }, [status, play]);
  useEffect(() => {
    if (preview || status !== "playing") return;
    const onKey = (event: KeyboardEvent) => {
      if (!gameTarget(event)) return;
      if (event.key === "Backspace") {
        event.preventDefault();
        livePlay.current.back();
      } else if (event.key.length === 1 && event.key !== " ") {
        event.preventDefault();
        livePlay.current.type(event.key);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [preview, status]);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );

  const flash = play?.flash ?? null;
  return (
    <div className="nova-w-card pk-typing-anagram-card">
      <CardHead icon={Shuffle} title="Wortsalat">
        <span className="pk-typing-anagram-best">
          <Trophy size={12} /> {data.best || "–"}
        </span>
      </CardHead>
      {status === "playing" && play && play.index < play.words.length ? (
        <>
          <div className="pk-typing-anagram-dots" aria-label={`Wort ${play.index + 1} von ${play.words.length}`}>
            {play.words.map((w, i) => (
              <i key={`${w}-${i}`} data-s={play.marks[i] ?? (i === play.index ? "now" : undefined)} />
            ))}
          </div>
          <div className="pk-typing-anagram-meta">
            <span>
              Wort <b>{play.index + 1}</b> von {play.words.length}
            </span>
            <span className="pk-typing-anagram-streak" data-hot={play.streak >= 3 || undefined}>
              <Flame size={13} /> Serie {play.streak}
            </span>
            <span>
              <b>{play.score}</b> Punkte
            </span>
          </div>
          <div className="pk-typing-anagram-board">
            <div className="pk-typing-anagram-slots" data-flash={flash?.kind} key={flash?.kind === "wrong" ? flash.key : "slots"}>
              {word.split("").map((answer, i) => {
                const id = play.picked[i];
                const ch = flash?.kind === "skip" ? answer : id === undefined ? "" : (play.tiles.find((t) => t.id === id)?.ch ?? "");
                return (
                  <button key={i} type="button" className="pk-typing-anagram-slot" data-filled={ch ? "" : undefined} aria-label={ch ? `${ch} zurücknehmen` : "leer"} disabled={!ch || locked} onMouseDown={(event) => event.preventDefault()} onClick={() => unpick(i)}>
                    {ch}
                  </button>
                );
              })}
            </div>
            <div className="pk-typing-anagram-pool">
              {play.tiles.map((tile) => (
                <button key={tile.id} type="button" className="pk-typing-anagram-letter" disabled={play.picked.includes(tile.id) || locked} aria-label={tile.ch} onMouseDown={(event) => event.preventDefault()} onClick={() => pick(tile.id)}>
                  {tile.ch}
                </button>
              ))}
            </div>
            {flash?.kind === "right" && (
              <i key={flash.key} className="pk-typing-anagram-gain">
                +{flash.points}
              </i>
            )}
          </div>
          <div className="pk-typing-anagram-actions">
            <button type="button" aria-label="Buchstaben mischen" title="Mischen" disabled={locked} onMouseDown={(event) => event.preventDefault()} onClick={remix}>
              <Shuffle size={14} />
            </button>
            <button type="button" aria-label="Tipp: nächster Buchstabe" title="Tipp" disabled={locked} onMouseDown={(event) => event.preventDefault()} onClick={hint}>
              <Lightbulb size={14} />
            </button>
            <button type="button" aria-label="Letzten Buchstaben löschen" title="Löschen" disabled={locked || play.picked.length === 0} onMouseDown={(event) => event.preventDefault()} onClick={back}>
              <Delete size={15} />
            </button>
            <button type="button" aria-label="Wort überspringen" title="Überspringen" disabled={locked} onMouseDown={(event) => event.preventDefault()} onClick={skip}>
              <SkipForward size={14} />
            </button>
          </div>
        </>
      ) : status === "done" && play ? (
        <div className="pk-typing-anagram-done">
          <span className="pk-typing-anagram-label">Geschafft</span>
          <b className="pk-typing-anagram-final">{play.score}</b>
          <span className="pk-typing-anagram-unit">Punkte</span>
          {record && (
            <em className="pk-typing-anagram-record">
              <Trophy size={13} /> Neuer Rekord!
            </em>
          )}
          <div className="pk-typing-anagram-stats">
            <span>
              <b>
                {play.solved}/{play.words.length}
              </b>{" "}
              gelöst
            </span>
            <span>
              <b>{play.topStreak}</b> beste Serie
            </span>
            <span>
              <b>{formatSpan(took)}</b> Zeit
            </span>
          </div>
          <Btn tone="primary" wide onClick={start}>
            <RotateCcw size={14} /> Nochmal
          </Btn>
        </div>
      ) : (
        <div className="pk-typing-anagram-intro">
          <span className="pk-typing-anagram-keys" aria-hidden>
            {["L", "S", "A", "Z", "A", "T"].map((k, i) => (
              <i key={i}>{k}</i>
            ))}
          </span>
          <b>Bring die Buchstaben in Ordnung.</b>
          <span>Acht Wörter, die kurzen zuerst. Tippen oder anklicken. Tipps und Überspringen kosten Punkte.</span>
          <Btn tone="primary" wide onClick={start}>
            <Play size={14} fill="currentColor" /> Los geht’s
          </Btn>
          <span className="nova-w-foot">{data.rounds ? `${data.solved} Wörter gelöst · beste Serie ${data.bestStreak}` : "Rücktaste nimmt den letzten Buchstaben zurück."}</span>
        </div>
      )}
    </div>
  );
}

export const anagramWidget = defineWidget<Record<string, unknown>>({
  kind: "anagram",
  name: "Wortsalat",
  description: "Buchstaben im Durcheinander – finde das Wort und sammle Punkte.",
  category: "games",
  icon: Shuffle,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "anagramm buchstaben wort rätsel ordnen salat wörter puzzle denksport spiel",
  cardWidth: 300,
  Tile: SaladTile,
  Card: SaladCard,
});
