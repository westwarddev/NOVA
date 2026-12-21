import { Check, Copy, Drum, Guitar, Hand, RotateCcw, Star } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import { CardHead, Btn, Chips, Ring, TileBox } from "../../kit";
import { copyText } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./bpm-chords.css";

// BPM-Tapper (measures a tempo by tapping) and Gitarrengriffe (pick a chord, see the grip).
// Both live in the dock only: no native calls, nothing running while the card is shut.

/** A picture (gallery, studio) keeps nothing: what it changes stays in the picture. */
function useSettings<C extends object>(config: C, setConfig: (patch: Partial<C>) => void, preview: boolean): [C, (patch: Partial<C>) => void] {
  const [over, setOver] = useState<Partial<C>>({});
  const patch = useCallback(
    (next: Partial<C>) => {
      if (preview) setOver((old) => ({ ...old, ...next }));
      else setConfig(next);
    },
    [preview, setConfig],
  );
  return [preview ? ({ ...config, ...over } as C) : config, patch];
}

// ===========================================================================
// BPM-Tapper
// ===========================================================================

interface BpmConfig {
  /** The last measured tempo (0: none yet). */
  bpm: number;
  /** The results of the last measurements, newest first. */
  recent: number[];
}

const SAMPLE_BPM = 124;
const MIN_BPM = 20;
const MAX_BPM = 300;
/** A longer pause than this starts a new measurement. */
const PAUSE = 2500;
const SAVE_AFTER = 1200;

const round1 = (value: number) => Math.round(value * 10) / 10;

function readBpm(config: Partial<BpmConfig>): { bpm: number; recent: number[] } {
  const bpm = typeof config.bpm === "number" && Number.isFinite(config.bpm) && config.bpm >= MIN_BPM && config.bpm <= MAX_BPM ? round1(config.bpm) : 0;
  const recent = Array.isArray(config.recent) ? config.recent.filter((v): v is number => typeof v === "number" && Number.isFinite(v) && v >= MIN_BPM && v <= MAX_BPM).slice(0, 5) : [];
  return { bpm, recent };
}

/** The old Italian word for a tempo. */
function tempoName(bpm: number): string {
  if (bpm <= 0) return "";
  if (bpm < 60) return "Largo";
  if (bpm < 66) return "Larghetto";
  if (bpm < 76) return "Adagio";
  if (bpm < 108) return "Andante";
  if (bpm < 120) return "Moderato";
  if (bpm < 156) return "Allegro";
  if (bpm < 176) return "Vivace";
  if (bpm < 200) return "Presto";
  return "Prestissimo";
}

/** The tempo of a row of taps (ms): from the first to the last, and how unevenly they came (0–…). */
function measure(taps: readonly number[]): { bpm: number; spread: number | null } | null {
  const first = taps[0];
  const last = taps[taps.length - 1];
  if (first === undefined || last === undefined || taps.length < 2 || last <= first) return null;
  const average = (last - first) / (taps.length - 1);
  const bpm = Math.min(MAX_BPM, Math.max(MIN_BPM, 60_000 / average));
  let spread: number | null = null;
  if (taps.length >= 4) {
    const gaps = taps.slice(1).map((t, i) => t - (taps[i] ?? t));
    spread = (Math.max(...gaps) - Math.min(...gaps)) / average;
  }
  return { bpm: round1(bpm), spread };
}

function BpmTile({ config, size, preview }: DockWidgetProps<BpmConfig>) {
  const { bpm: saved } = readBpm(config);
  const bpm = preview && saved === 0 ? SAMPLE_BPM : saved;
  const whole = Math.round(bpm);
  if (bpm === 0) {
    return (
      <TileBox tone="idle">
        <span className="nova-w-fill">
          <Drum size={size === "s" ? "1.6em" : "1.4em"} />
          {size !== "s" && (
            <span className="nova-w-stack">
              <b className="nova-w-mid">Tempo tippen</b>
              <span className="nova-w-small">Klick, dann im Takt</span>
            </span>
          )}
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox>
      <span className="nova-w-fill pk-bpm-chords-tile-fill">
        <Ring value={whole / 240} size={size === "s" ? 3.05 : 2.9} width={3.2} color="#fb923c">
          {size === "s" ? <b className="pk-bpm-chords-tile-bpm">{whole}</b> : <Drum size="1.2em" />}
        </Ring>
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-big">
              {whole} <small className="nova-w-small">BPM</small>
            </b>
            <span className="nova-w-small">{size === "l" ? `${tempoName(whole)} · ${Math.round(60_000 / bpm)} ms` : tempoName(whole)}</span>
          </span>
        )}
      </span>
    </TileBox>
  );
}

function BpmCard({ config, setConfig, preview, keyboard }: DockWidgetProps<BpmConfig>) {
  const [cfg, patch] = useSettings(config, setConfig, preview);
  const stored = readBpm(cfg);
  const taps = useRef<number[]>([]);
  const [live, setLive] = useState<{ bpm: number; spread: number | null } | null>(null);
  const [count, setCount] = useState(0);
  const [pulse, setPulse] = useState(0);
  const [copied, setCopied] = useState(false);
  const typing = useRef(false);
  const copyTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const pending = useRef<number | null>(null);
  const latest = useRef({ patch, recent: stored.recent });
  latest.current = { patch, recent: stored.recent };

  // The result is kept a moment after the last tap (not on every tap), and when the card closes.
  const flush = useCallback(() => {
    clearTimeout(saveTimer.current);
    saveTimer.current = undefined;
    const value = pending.current;
    pending.current = null;
    if (value === null) return;
    const { patch: save, recent } = latest.current;
    const whole = Math.round(value);
    save({ bpm: value, recent: taps.current.length >= 4 ? [value, ...recent.filter((r) => Math.round(r) !== whole)].slice(0, 5) : recent });
  }, []);
  useEffect(
    () => () => {
      flush();
      clearTimeout(copyTimer.current);
      if (typing.current) keyboard(false);
    },
    [flush, keyboard],
  );

  const bpm = live?.bpm ?? (stored.bpm || (preview ? SAMPLE_BPM : 0));
  const tap = () => {
    if (preview) return;
    const now = performance.now();
    const last = taps.current[taps.current.length - 1];
    const list = last === undefined || now - last > PAUSE ? [now] : [...taps.current, now].slice(-12);
    taps.current = list;
    setCount(list.length);
    setPulse((p) => p + 1);
    const result = measure(list);
    if (result) {
      setLive(result);
      pending.current = result.bpm;
      clearTimeout(saveTimer.current);
      saveTimer.current = setTimeout(flush, SAVE_AFTER);
    } else setLive(null);
  };
  const onPointerDown = () => {
    if (!typing.current && !preview) {
      typing.current = true;
      keyboard(true);
    }
    tap();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key !== " " && event.key !== "Enter") return;
    event.preventDefault();
    if (!event.repeat) tap();
  };
  const reset = () => {
    clearTimeout(saveTimer.current);
    saveTimer.current = undefined;
    taps.current = [];
    pending.current = null;
    setLive(null);
    setCount(0);
    patch({ bpm: 0 });
  };
  const copy = async () => {
    if (preview || bpm <= 0) return;
    if (await copyText(String(Math.round(bpm)), keyboard)) {
      setCopied(true);
      clearTimeout(copyTimer.current);
      copyTimer.current = setTimeout(() => setCopied(false), 1400);
    }
  };
  const pick = (value: number) => {
    taps.current = [];
    pending.current = null;
    setLive(null);
    setCount(0);
    patch({ bpm: value });
  };

  const shown = bpm > 0 ? round1(bpm) : 0;
  const whole = Math.floor(shown);
  const tenth = Math.round((shown - whole) * 10);
  const spread = live?.spread ?? null;
  const steady = spread === null ? null : spread < 0.1 ? { text: "Sehr gleichmäßig", tone: "good" } : spread < 0.25 ? { text: "Gleichmäßig", tone: "good" } : { text: "Etwas wackelig – ruhig weiter", tone: "wobbly" };
  const hint = count === 0 ? "Im Takt tippen" : count === 1 ? "Noch einmal …" : `${count} Tipps`;

  return (
    <div className="nova-w-card pk-bpm-chords-card">
      <CardHead icon={Drum} title="BPM-Tapper">
        {tempoName(Math.round(bpm))}
        <i className="pk-bpm-chords-beat" data-live={!preview && bpm > 0 ? true : undefined} style={{ "--beat": `${bpm > 0 ? (60 / bpm).toFixed(3) : 1}s` } as CSSProperties} aria-hidden />
      </CardHead>
      <div className="pk-bpm-chords-read" aria-live="off">
        <b>{shown > 0 ? whole : "–"}</b>
        {shown > 0 && <sup>,{tenth}</sup>}
        <span>BPM</span>
      </div>
      <button type="button" className="pk-bpm-chords-pad" aria-label="Im Takt tippen" onPointerDown={onPointerDown} onKeyDown={onKeyDown}>
        {pulse > 0 && <span key={pulse} className="pk-bpm-chords-ripple" aria-hidden />}
        <Hand size={26} strokeWidth={1.8} />
        <b>Tippen</b>
        <small>{hint}</small>
      </button>
      <div className="pk-bpm-chords-dots" aria-hidden>
        {Array.from({ length: 8 }, (_, i) => (
          <i key={i} data-on={i < Math.min(count, 8) || undefined} />
        ))}
      </div>
      <p className="pk-bpm-chords-steady" data-tone={steady?.tone}>
        {steady?.text ?? ""}
      </p>
      <div className="pk-bpm-chords-facts">
        <div>
          <b>{bpm > 0 ? Math.round(bpm / 2) : "–"}</b>
          <small>Halbes Tempo</small>
        </div>
        <div>
          <b>{bpm > 0 ? Math.round(60_000 / bpm) : "–"}</b>
          <small>ms pro Schlag</small>
        </div>
        <div>
          <b>{bpm > 0 ? Math.round(bpm * 2) : "–"}</b>
          <small>Doppeltes Tempo</small>
        </div>
      </div>
      {stored.recent.length > 0 && <Chips<number> label="Zuletzt gemessen" value={stored.bpm > 0 ? Math.round(stored.bpm) : null} options={stored.recent.map((value) => ({ value: Math.round(value), label: `${Math.round(value)}` }))} onChange={pick} />}
      <div className="nova-w-row pk-bpm-chords-actions">
        <Btn label="Messung zurücksetzen" onClick={reset} disabled={bpm <= 0 && count === 0}>
          <RotateCcw size={14} /> Neu
        </Btn>
        <Btn label="Tempo kopieren" onClick={copy} disabled={bpm <= 0}>
          {copied ? <Check size={14} /> : <Copy size={14} />} {copied ? "Kopiert" : "Kopieren"}
        </Btn>
      </div>
      <p className="nova-w-foot">Tippe im Takt, Leertaste geht auch. Nach 2,5 s Pause beginnt eine neue Messung.</p>
    </div>
  );
}

export const bpmWidget = defineWidget<BpmConfig>({
  kind: "bpm",
  name: "BPM-Tapper",
  description: "Takt durch Tippen messen: Tippe im Rhythmus eines Songs und sieh sofort die BPM.",
  category: "creative",
  icon: Drum,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { bpm: 0, recent: [] },
  keywords: "bpm tempo takt tippen tap tapper rhythmus beat musik dj schläge pro minute metronom song messen",
  cardWidth: 290,
  Tile: BpmTile,
  Card: BpmCard,
});

// ===========================================================================
// Gitarrengriffe
// ===========================================================================

/** The twelve roots, German: B is B-flat, H is B. */
const NOTES = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B", "H"] as const;
/** The open strings, low E to high e, as semitones above C. */
const OPEN_STRINGS = [4, 9, 2, 7, 11, 4] as const;

interface Quality {
  id: string;
  /** On the chip. */
  chip: string;
  /** After the root: "Am". */
  suffix: string;
  name: string;
  intervals: readonly number[];
  /** The moveable E-shape (root on the low E string): frets above the barre, -1 muted. */
  eShape: readonly number[];
  /** The moveable A-shape (root on the A string). */
  aShape: readonly number[];
}

const QUALITIES: readonly Quality[] = [
  { id: "maj", chip: "Dur", suffix: "", name: "Dur", intervals: [0, 4, 7], eShape: [0, 2, 2, 1, 0, 0], aShape: [-1, 0, 2, 2, 2, 0] },
  { id: "min", chip: "Moll", suffix: "m", name: "Moll", intervals: [0, 3, 7], eShape: [0, 2, 2, 0, 0, 0], aShape: [-1, 0, 2, 2, 1, 0] },
  { id: "7", chip: "7", suffix: "7", name: "Septakkord", intervals: [0, 4, 7, 10], eShape: [0, 2, 0, 1, 0, 0], aShape: [-1, 0, 2, 0, 2, 0] },
  { id: "maj7", chip: "Maj7", suffix: "maj7", name: "Major 7", intervals: [0, 4, 7, 11], eShape: [0, 2, 1, 1, 0, 0], aShape: [-1, 0, 2, 1, 2, 0] },
  { id: "m7", chip: "m7", suffix: "m7", name: "Moll 7", intervals: [0, 3, 7, 10], eShape: [0, 2, 0, 0, 0, 0], aShape: [-1, 0, 2, 0, 1, 0] },
  { id: "sus2", chip: "sus2", suffix: "sus2", name: "Sus2", intervals: [0, 2, 7], eShape: [0, 2, 4, 4, 0, 0], aShape: [-1, 0, 2, 2, 0, 0] },
  { id: "sus4", chip: "sus4", suffix: "sus4", name: "Sus4", intervals: [0, 5, 7], eShape: [0, 2, 2, 2, 0, 0], aShape: [-1, 0, 2, 2, 3, 0] },
  { id: "dim", chip: "dim", suffix: "dim", name: "Vermindert", intervals: [0, 3, 6], eShape: [0, 1, 2, 0, -1, -1], aShape: [-1, 0, 1, 2, 1, -1] },
];

/** The grips most people learn first, as "root:quality" (C = 0 …). */
const OPEN_GRIPS: Readonly<Record<string, readonly number[]>> = {
  "0:maj": [-1, 3, 2, 0, 1, 0],
  "0:7": [-1, 3, 2, 3, 1, 0],
  "0:maj7": [-1, 3, 2, 0, 0, 0],
  "0:sus4": [-1, 3, 3, 0, 1, 1],
  "2:maj": [-1, -1, 0, 2, 3, 2],
  "2:min": [-1, -1, 0, 2, 3, 1],
  "2:7": [-1, -1, 0, 2, 1, 2],
  "2:maj7": [-1, -1, 0, 2, 2, 2],
  "2:m7": [-1, -1, 0, 2, 1, 1],
  "2:sus2": [-1, -1, 0, 2, 3, 0],
  "2:sus4": [-1, -1, 0, 2, 3, 3],
  "7:maj": [3, 2, 0, 0, 0, 3],
  "7:7": [3, 2, 0, 0, 0, 1],
  "7:maj7": [3, 2, 0, 0, 0, 2],
  "7:sus2": [3, 0, 0, 0, 3, 3],
};

interface Grip {
  /** Per string, low E to high e: -1 muted, 0 open, else the fret. */
  frets: readonly number[];
  label: string;
  base: number;
  /** A barre across the strings from this one to the high e. */
  barreFrom: number | null;
}

interface ChordsConfig {
  root: number;
  quality: string;
  /** Which of the grips of this chord is shown. */
  grip: number;
  /** "root:quality" of the starred chords. */
  favs: string[];
}

const qualityOf = (id: unknown): Quality => QUALITIES.find((q) => q.id === id) ?? QUALITIES[1]!;
const chordName = (root: number, quality: Quality) => `${NOTES[root] ?? "C"}${quality.suffix}`;
const chordKey = (root: number, quality: Quality) => `${root}:${quality.id}`;

function parseKey(key: unknown): { root: number; quality: Quality } | null {
  if (typeof key !== "string") return null;
  const [rootText, id] = key.split(":");
  const root = Number(rootText);
  const quality = QUALITIES.find((q) => q.id === id);
  return Number.isInteger(root) && root >= 0 && root < 12 && quality ? { root, quality } : null;
}

/** The grips of a chord: the learned open one, then the moveable shapes, lowest first. */
function gripsOf(root: number, quality: Quality): Grip[] {
  const list: Grip[] = [];
  const seen = new Set<string>();
  const add = (frets: readonly number[], base: number) => {
    const key = frets.join(",");
    if (seen.has(key)) return;
    seen.add(key);
    const barreFrom = base > 0 && frets[5] === base ? frets.findIndex((f) => f === base) : -1;
    list.push({ frets, base, barreFrom: barreFrom >= 0 ? barreFrom : null, label: base === 0 ? "Offen" : `${base}. Bund` });
  };
  const open = OPEN_GRIPS[chordKey(root, quality)];
  if (open) add(open, 0);
  const eBase = (root - 4 + 12) % 12;
  const aBase = (root - 9 + 12) % 12;
  add(quality.eShape.map((o) => (o < 0 ? -1 : o + eBase)), eBase);
  add(quality.aShape.map((o) => (o < 0 ? -1 : o + aBase)), aBase);
  const sorted = list.sort((a, b) => a.base - b.base);
  const playable = sorted.filter((g) => Math.max(...g.frets) <= 12);
  return (playable.length > 0 ? playable : sorted).slice(0, 3);
}

function readChords(config: Partial<ChordsConfig>) {
  const root = typeof config.root === "number" && Number.isInteger(config.root) && config.root >= 0 && config.root < 12 ? config.root : 9;
  const quality = qualityOf(config.quality);
  const grips = gripsOf(root, quality);
  const index = typeof config.grip === "number" && Number.isInteger(config.grip) ? Math.min(Math.max(0, config.grip), grips.length - 1) : 0;
  const favs = Array.isArray(config.favs) ? config.favs.filter((key) => parseKey(key) !== null).slice(0, 8) : [];
  return { root, quality, grips, index, grip: grips[index] ?? grips[0]!, favs };
}

const DX = 15.2;
const DY = 20;
const X0 = 22;
const Y0 = 28;

/** The grip drawn like in a chord book: strings upright, the nut on top, dots where to press. */
function Diagram({ grip, root, height }: { grip: Grip; root: number; height: string }) {
  const pressed = grip.frets.filter((f) => f > 0);
  const lowest = pressed.length ? Math.min(...pressed) : 1;
  const highest = pressed.length ? Math.max(...pressed) : 1;
  const start = highest <= 4 ? 1 : lowest;
  const rows = Math.max(4, highest - start + 1);
  const bottom = Y0 + rows * DY;
  const x = (string: number) => X0 + string * DX;
  const y = (fret: number) => Y0 + (fret - start + 0.5) * DY;
  const barre = grip.barreFrom;
  return (
    <svg className="pk-bpm-chords-diagram" viewBox={`0 0 124 ${bottom + 8}`} style={{ height }} role="img" aria-label={`Griffbild: ${grip.frets.map((f) => (f < 0 ? "x" : String(f))).join(" ")}`}>
      {Array.from({ length: rows + 1 }, (_, k) => (
        <line key={`f${k}`} className={k === 0 && start === 1 ? "pk-bpm-chords-nut" : "pk-bpm-chords-fret"} x1={x(0)} x2={x(5)} y1={Y0 + k * DY} y2={Y0 + k * DY} />
      ))}
      {Array.from({ length: 6 }, (_, s) => (
        <line key={`s${s}`} className="pk-bpm-chords-string" x1={x(s)} x2={x(s)} y1={Y0} y2={bottom} />
      ))}
      {barre !== null && <rect className="pk-bpm-chords-barre" x={x(barre) - 6.6} y={y(grip.base) - 6.6} width={x(5) - x(barre) + 13.2} height={13.2} rx={6.6} />}
      {grip.frets.map((fret, s) => {
        if (fret < 0) return <path key={`m${s}`} className="pk-bpm-chords-mark" d={`M${x(s) - 3.6} ${Y0 - 14.6} L${x(s) + 3.6} ${Y0 - 7.4} M${x(s) + 3.6} ${Y0 - 14.6} L${x(s) - 3.6} ${Y0 - 7.4}`} />;
        if (fret === 0) return <circle key={`o${s}`} className="pk-bpm-chords-mark" cx={x(s)} cy={Y0 - 11} r={3.8} />;
        const isRoot = ((OPEN_STRINGS[s] ?? 0) + fret) % 12 === root;
        return <circle key={`d${s}`} className="pk-bpm-chords-dot" data-root={isRoot || undefined} cx={x(s)} cy={y(fret)} r={6.6} />;
      })}
      {start > 1 && (
        <text className="pk-bpm-chords-fr" x={x(5) + 11} y={y(start) + 4}>
          {start}
        </text>
      )}
    </svg>
  );
}

function ChordsTile({ config, size }: DockWidgetProps<ChordsConfig>) {
  const { root, quality, grip } = readChords(config);
  const notes = quality.intervals.map((i) => NOTES[(root + i) % 12]).join(" ");
  return (
    <TileBox>
      <span className="nova-w-fill pk-bpm-chords-tile-fill" style={{ "--w-color": "#f0abfc" } as CSSProperties}>
        {size === "s" ? (
          <span className="pk-bpm-chords-tile-root">
            <b>{NOTES[root]}</b>
            <span>{quality.chip}</span>
          </span>
        ) : (
          <>
            <Diagram grip={grip} root={root} height="3.3em" />
            <span className="nova-w-stack">
              <b className="nova-w-big">{chordName(root, quality)}</b>
              <span className="nova-w-small">{size === "l" ? `${quality.name} · ${grip.label}` : quality.name}</span>
              {size === "l" && <span className="nova-w-small">{notes}</span>}
            </span>
          </>
        )}
      </span>
    </TileBox>
  );
}

function ChordsCard({ config, setConfig, preview }: DockWidgetProps<ChordsConfig>) {
  const [cfg, patch] = useSettings(config, setConfig, preview);
  const { root, quality, grips, index, grip, favs } = readChords(cfg);
  const key = chordKey(root, quality);
  const starred = favs.includes(key);
  const notes = quality.intervals.map((i) => NOTES[(root + i) % 12]).join(" · ");
  const toggleStar = () => patch({ favs: starred ? favs.filter((f) => f !== key) : [key, ...favs].slice(0, 8) });
  const favOptions = favs.flatMap((fav) => {
    const parsed = parseKey(fav);
    return parsed ? [{ value: fav, label: chordName(parsed.root, parsed.quality) }] : [];
  });

  return (
    <div className="nova-w-card pk-bpm-chords-chords-card">
      <CardHead icon={Guitar} title="Gitarrengriffe">
        <button type="button" className="pk-bpm-chords-star" aria-pressed={starred} aria-label={starred ? "Aus den Favoriten nehmen" : "Zu den Favoriten"} title={starred ? "Aus den Favoriten nehmen" : "Zu den Favoriten"} onClick={toggleStar}>
          <Star size={15} fill={starred ? "currentColor" : "none"} />
        </button>
      </CardHead>
      <div className="pk-bpm-chords-roots" role="group" aria-label="Grundton">
        {NOTES.map((note, i) => (
          <button key={note} type="button" aria-pressed={i === root} onClick={() => patch({ root: i, grip: 0 })}>
            {note}
          </button>
        ))}
      </div>
      <Chips<string> label="Akkordart" value={quality.id} options={QUALITIES.map((q) => ({ value: q.id, label: q.chip }))} onChange={(id) => patch({ quality: id, grip: 0 })} />
      <div className="pk-bpm-chords-stage">
        <Diagram grip={grip} root={root} height="140px" />
        <div className="pk-bpm-chords-info">
          <b>{chordName(root, quality)}</b>
          <span>
            {NOTES[root]}-{quality.name}
          </span>
          <small>
            Töne: <em>{notes}</em>
          </small>
          <small>Farbige Punkte sind der Grundton.</small>
        </div>
      </div>
      {grips.length > 1 && <Chips<number> label="Variante" value={index} options={grips.map((g, i) => ({ value: i, label: g.label }))} onChange={(i) => patch({ grip: i })} />}
      {favOptions.length > 0 && (
        <Chips<string>
          label="Favoriten"
          value={starred ? key : null}
          options={favOptions}
          onChange={(fav) => {
            const parsed = parseKey(fav);
            if (parsed) patch({ root: parsed.root, quality: parsed.quality.id, grip: 0 });
          }}
        />
      )}
      <p className="nova-w-foot">Tief links, hoch rechts. × nicht spielen, ○ leer anschlagen. B ist das deutsche B (B♭), H das normale B.</p>
    </div>
  );
}

export const chordsWidget = defineWidget<ChordsConfig>({
  kind: "chords",
  name: "Gitarrengriffe",
  description: "Akkord wählen, Griffbild sehen: Dur, Moll, Septakkorde und mehr, offen oder als Barré.",
  category: "creative",
  icon: Guitar,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { root: 9, quality: "min", grip: 0, favs: [] },
  keywords: "gitarre akkord akkorde griff griffe griffbild chord chords gitarrengriffe barré dur moll septakkord tabs üben musik lernen ukulele",
  cardWidth: 330,
  Tile: ChordsTile,
  Card: ChordsCard,
});
