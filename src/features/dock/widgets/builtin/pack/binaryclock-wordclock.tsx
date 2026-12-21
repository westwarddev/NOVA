import { Binary, Check, Copy, Eye, EyeOff, MessageSquareText } from "lucide-react";
import { useEffect, useState } from "react";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./binaryclock-wordclock.css";

// Two clocks for the Zeit & Fokus area: Binäruhr (the time in lit dots, as digits or as whole
// numbers) and Wortuhr (the time in German words on the classic letter board). Both only read
// the clock: no native calls, nothing kept but their own settings. A picture (`preview`) shows a
// fixed sample time and starts no timer.

const c = (name: string) => `pk-binaryclock-wordclock-${name}`;
const pad = (n: number) => String(n).padStart(2, "0");

interface Parts {
  h: number;
  m: number;
  s: number;
}
const partsOf = (at: number): Parts => {
  const date = new Date(at);
  return { h: date.getHours(), m: date.getMinutes(), s: date.getSeconds() };
};

// ===========================================================================
// Binäruhr
// ===========================================================================

type Mode = "bcd" | "true";
type Group = "h" | "m" | "s";
type Density = "s" | "m" | "card";

interface BinaryConfig {
  mode: Mode;
  seconds: boolean;
}

const SAMPLE_BINARY: Parts = { h: 14, m: 37, s: 52 };

interface Col {
  group: Group;
  value: number;
  bits: number;
  start: boolean;
}

/** One column per digit (hours 2 bits for the tens, minutes and seconds 3, every ones digit 4). */
function digitCols(t: Parts, seconds: boolean): Col[] {
  const groups: [Group, number, number][] = [
    ["h", t.h, 2],
    ["m", t.m, 3],
  ];
  if (seconds) groups.push(["s", t.s, 3]);
  return groups.flatMap(([group, n, tensBits]) => [
    { group, value: Math.floor(n / 10), bits: tensBits, start: group !== "h" },
    { group, value: n % 10, bits: 4, start: false },
  ]);
}

const DIGIT_WEIGHTS = [8, 4, 2, 1] as const;
const NUMBER_WEIGHTS = [32, 16, 8, 4, 2, 1] as const;

function BinaryFace({ t, mode, seconds, density, labels }: { t: Parts; mode: Mode; seconds: boolean; density: Density; labels?: boolean }) {
  const label = `${t.h}:${pad(t.m)}${seconds ? `:${pad(t.s)}` : ""}`;
  if (mode === "bcd") {
    return (
      <span className={c("face")} data-mode="bcd" data-density={density} role="img" aria-label={label}>
        {labels && (
          <span className={c("axis")} aria-hidden>
            {DIGIT_WEIGHTS.map((w) => (
              <b key={w}>{w}</b>
            ))}
          </span>
        )}
        {digitCols(t, seconds).map((col, i) => (
          <span key={i} className={c("col")} data-group={col.group} data-start={col.start || undefined} aria-hidden>
            <span className={c("bits")}>
              {DIGIT_WEIGHTS.map((w) => (w < 1 << col.bits ? <i key={w} data-on={(col.value & w) !== 0 || undefined} /> : <i key={w} data-void />))}
            </span>
            {labels && <em>{col.value}</em>}
          </span>
        ))}
      </span>
    );
  }
  const rows: [Group, number, number, string][] = [
    ["h", t.h, 5, "Std."],
    ["m", t.m, 6, "Min."],
  ];
  if (seconds) rows.push(["s", t.s, 6, "Sek."]);
  return (
    <span className={c("face")} data-mode="true" data-density={density} role="img" aria-label={label}>
      {labels && (
        <span className={c("row")} aria-hidden>
          <em />
          <span className={c("bitsrow")}>
            {NUMBER_WEIGHTS.map((w) => (
              <b key={w}>{w}</b>
            ))}
          </span>
          <strong />
        </span>
      )}
      {rows.map(([group, value, bits, name]) => (
        <span key={group} className={c("row")} data-group={group} aria-hidden>
          {labels && <em>{name}</em>}
          <span className={c("bitsrow")}>
            {Array.from({ length: bits }, (_, i) => {
              const w = 1 << (bits - 1 - i);
              return <i key={w} data-on={(value & w) !== 0 || undefined} />;
            })}
          </span>
          {labels && <strong>{value}</strong>}
        </span>
      ))}
    </span>
  );
}

function BinaryTile({ config, size, preview }: DockWidgetProps<BinaryConfig>) {
  const showSeconds = config.seconds && size !== "s";
  const now = useNow(showSeconds ? 1000 : 5000, !preview);
  const t = preview ? SAMPLE_BINARY : partsOf(now);
  const density: Density = size === "s" ? "s" : "m";
  return (
    <TileBox className={`${c("tile")} ${c(`tile-${size}`)}`}>
      <BinaryFace t={t} mode={config.mode} seconds={showSeconds} density={density} />
      {size === "s" ? (
        <b className={c("mini")}>
          {t.h}:{pad(t.m)}
        </b>
      ) : (
        <span className="nova-w-stack">
          <b className="nova-w-big">
            {t.h}:{pad(t.m)}
            {showSeconds && <small className={c("sec")}>:{pad(t.s)}</small>}
          </b>
          <span className="nova-w-small">{config.mode === "bcd" ? "Binäruhr" : "Echt binär"}</span>
        </span>
      )}
    </TileBox>
  );
}

function BinaryCard({ config, setConfig, preview }: DockWidgetProps<BinaryConfig>) {
  const now = useNow(1000, !preview);
  const t = preview ? SAMPLE_BINARY : partsOf(now);
  const [hidden, setHidden] = useState(false);
  return (
    <div className={`nova-w-card ${c("card")}`}>
      <CardHead icon={Binary} title="Binäruhr">
        <Btn tone="ghost" label={hidden ? "Zahl zeigen" : "Zahl verstecken, selbst lesen üben"} onClick={() => setHidden((v) => !v)}>
          {hidden ? <Eye size={14} /> : <EyeOff size={14} />}
        </Btn>
      </CardHead>
      <div className={c("stage")}>
        <BinaryFace t={t} mode={config.mode} seconds={config.seconds} density="card" labels />
      </div>
      <b className={c("read")} data-hidden={hidden || undefined}>
        {hidden ? (
          "••:••"
        ) : (
          <>
            {pad(t.h)}:{pad(t.m)}
            {config.seconds && <small>:{pad(t.s)}</small>}
          </>
        )}
      </b>
      <p className={`nova-w-small ${c("hint")}`}>
        {config.mode === "bcd" ? "Jede Spalte ist eine Ziffer. Zähl die leuchtenden Punkte zusammen: 8, 4, 2, 1." : "Jede Zeile ist eine ganze Zahl. Zähl die leuchtenden Punkte zusammen: 32, 16, 8, 4, 2, 1."}
      </p>
      <div className={c("opt")}>
        <span className="nova-w-small">Darstellung</span>
        <Chips
          label="Darstellung"
          value={config.mode}
          options={[
            { value: "bcd", label: "Ziffern" },
            { value: "true", label: "Ganze Zahlen" },
          ]}
          onChange={(mode) => setConfig({ mode })}
        />
      </div>
      <div className={c("opt")}>
        <span className="nova-w-small">Sekunden</span>
        <Chips
          label="Sekunden"
          value={config.seconds ? "on" : "off"}
          options={[
            { value: "on", label: "An" },
            { value: "off", label: "Aus" },
          ]}
          onChange={(value) => setConfig({ seconds: value === "on" })}
        />
      </div>
    </div>
  );
}

export const binaryClockWidget = defineWidget<BinaryConfig>({
  kind: "binaryclock",
  name: "Binäruhr",
  description: "Die Uhrzeit in leuchtenden Punkten: Stunden, Minuten und Sekunden als Binärzahlen.",
  category: "time",
  icon: Binary,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { mode: "bcd", seconds: true },
  keywords: "binär binary uhr zeit punkte bits nerd geek zahlen lesen sekunden bcd",
  cardWidth: 300,
  Tile: BinaryTile,
  Card: BinaryCard,
});

// ===========================================================================
// Wortuhr
// ===========================================================================

type Dialect = "hoch" | "sued";

interface WordConfig {
  dialect: Dialect;
  casual: boolean;
}

type Span = readonly [row: number, col: number, len: number];
interface Word {
  text: string;
  spans: readonly Span[];
  hour?: boolean;
}

const COLS = 11;
/** The letter board, row by row. */
const GRID: readonly (readonly string[])[] = ["ESKISTAFÜNF", "ZEHNZWANZIG", "DREIVIERTEL", "VORFUNKNACH", "HALBAELFÜNF", "EINSXAMZWEI", "DREIPMJVIER", "SECHSNLACHT", "SIEBENZWÖLF", "ZEHNEUNKUHR"].map((row) => [...row]);

const word = (text: string, ...spans: Span[]): Word => ({ text, spans });
const M5 = word("fünf", [0, 7, 4]);
const M10 = word("zehn", [1, 0, 4]);
const M20 = word("zwanzig", [1, 4, 7]);
const VIERTEL = word("viertel", [2, 4, 7]);
const DREIVIERTEL = word("dreiviertel", [2, 0, 11]);
const VOR = word("vor", [3, 0, 3]);
const NACH = word("nach", [3, 7, 4]);
const HALB = word("halb", [4, 0, 4]);
const UHR = word("Uhr", [9, 8, 3]);
const EIN: Word = { text: "ein", spans: [[5, 0, 3]], hour: true };
/** The hours, 0 is twelve. */
const HOUR_WORDS: readonly Word[] = [
  { text: "zwölf", spans: [[8, 6, 5]], hour: true },
  { text: "eins", spans: [[5, 0, 4]], hour: true },
  { text: "zwei", spans: [[5, 7, 4]], hour: true },
  { text: "drei", spans: [[6, 0, 4]], hour: true },
  { text: "vier", spans: [[6, 7, 4]], hour: true },
  { text: "fünf", spans: [[4, 7, 4]], hour: true },
  { text: "sechs", spans: [[7, 0, 5]], hour: true },
  { text: "sieben", spans: [[8, 0, 6]], hour: true },
  { text: "acht", spans: [[7, 7, 4]], hour: true },
  { text: "neun", spans: [[9, 3, 4]], hour: true },
  { text: "zehn", spans: [[9, 0, 4]], hour: true },
  { text: "elf", spans: [[4, 5, 3]], hour: true },
];

const hourWord = (hour: number, exact: boolean): Word => (exact && hour % 12 === 1 ? EIN : HOUR_WORDS[((hour % 12) + 12) % 12]!);

/** The words for a time at five-minute steps (`five` 0–11) after `hour24`; `bare` has no "Uhr". */
function sentence(hour24: number, five: number, dialect: Dialect, bare: boolean): Word[] {
  const h = hourWord(hour24, false);
  const n = hourWord(hour24 + 1, false);
  const south = dialect === "sued";
  switch (five) {
    case 0:
      return bare ? [h] : [hourWord(hour24, true), UHR];
    case 1:
      return [M5, NACH, h];
    case 2:
      return [M10, NACH, h];
    case 3:
      return south ? [VIERTEL, n] : [VIERTEL, NACH, h];
    case 4:
      return south ? [M10, VOR, HALB, n] : [M20, NACH, h];
    case 5:
      return [M5, VOR, HALB, n];
    case 6:
      return [HALB, n];
    case 7:
      return [M5, NACH, HALB, n];
    case 8:
      return south ? [M10, NACH, HALB, n] : [M20, VOR, n];
    case 9:
      return south ? [DREIVIERTEL, n] : [VIERTEL, VOR, n];
    case 10:
      return [M10, VOR, n];
    default:
      return [M5, VOR, n];
  }
}

interface Said {
  /** What the board lights (the last full five minutes). */
  board: Word[];
  /** 0–4 minutes past that, the four corner dots. */
  rest: number;
  /** "kurz nach", "fast" or nothing. */
  lead: string;
  /** What one says. */
  spoken: Word[];
}

function say(t: Parts, dialect: Dialect, casual: boolean): Said {
  const five = Math.floor(t.m / 5);
  const rest = t.m % 5;
  const board = sentence(t.h, five, dialect, false);
  if (!casual || rest === 0) return { board, rest, lead: "", spoken: board };
  if (rest <= 2) return { board, rest, lead: "kurz nach", spoken: sentence(t.h, five, dialect, true) };
  return { board, rest, lead: "fast", spoken: five === 11 ? sentence(t.h + 1, 0, dialect, true) : sentence(t.h, five + 1, dialect, true) };
}

const textOf = (said: Said) => [said.lead, ...said.spoken.map((w) => w.text)].filter(Boolean).join(" ");

function dayPart(t: Parts): string {
  if (t.m === 0 && t.h === 0) return "Mitternacht";
  if (t.m === 0 && t.h === 12) return "Mittag";
  if (t.h < 5 || t.h >= 22) return "nachts";
  if (t.h < 10) return "morgens";
  if (t.h < 12) return "vormittags";
  if (t.h < 14) return "mittags";
  if (t.h < 18) return "nachmittags";
  return "abends";
}

function litCells(words: readonly Word[]): Set<number> {
  const lit = new Set<number>();
  for (const w of words) for (const [row, col, len] of w.spans) for (let i = 0; i < len; i++) lit.add(row * COLS + col + i);
  return lit;
}

const SAMPLE_WORDS: Parts = { h: 15, m: 16, s: 0 };

function Spoken({ said, bright }: { said: Said; bright?: boolean }) {
  return (
    <span className={c("say")} data-bright={bright || undefined}>
      {said.lead && <span data-lead>{said.lead} </span>}
      {said.spoken.map((w, i) => (
        <span key={i} data-hour={w.hour || undefined}>
          {w.text}
          {i < said.spoken.length - 1 ? " " : ""}
        </span>
      ))}
    </span>
  );
}

function Dots({ rest }: { rest: number }) {
  return (
    <span className={c("dots")} aria-hidden>
      {[0, 1, 2, 3].map((i) => (
        <b key={i} data-on={i < rest || undefined} />
      ))}
    </span>
  );
}

function WordTile({ config, size, preview }: DockWidgetProps<WordConfig>) {
  const now = useNow(5000, !preview);
  const t = preview ? SAMPLE_WORDS : partsOf(now);
  const said = say(t, config.dialect, config.casual);
  const lit = litCells(said.board);
  return (
    <TileBox className={`${c("tile")} ${c(`tile-${size}`)}`}>
      {size === "l" && (
        <span className={c("mini-board")} aria-hidden>
          {Array.from({ length: GRID.length * COLS }, (_, i) => (
            <i key={i} data-on={lit.has(i) || undefined} />
          ))}
        </span>
      )}
      {size === "s" ? (
        <Spoken said={said} />
      ) : (
        <span className="nova-w-stack">
          <span className={c("small")}>
            <span className="nova-w-small">Es ist</span>
            <Dots rest={said.rest} />
          </span>
          <Spoken said={said} />
        </span>
      )}
    </TileBox>
  );
}

function WordCard({ config, setConfig, preview }: DockWidgetProps<WordConfig>) {
  const now = useNow(1000, !preview);
  const t = preview ? SAMPLE_WORDS : partsOf(now);
  const said = say(t, config.dialect, config.casual);
  const lit = litCells(said.board);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1600);
    return () => clearTimeout(timer);
  }, [copied]);
  const full = `Es ist ${textOf(said)}`;
  const copy = () => {
    if (preview) return;
    try {
      void navigator.clipboard.writeText(full).then(
        () => setCopied(true),
        () => {},
      );
    } catch {
      // No clipboard: nothing to copy to.
    }
  };
  const part = dayPart(t);
  return (
    <div className={`nova-w-card ${c("card")}`}>
      <CardHead icon={MessageSquareText} title="Wortuhr">
        <Btn tone="ghost" label="Satz kopieren" onClick={copy}>
          {copied ? <Check size={14} /> : <Copy size={14} />}
        </Btn>
      </CardHead>
      <div className={c("board")} role="img" aria-label={full}>
        {GRID.map((row, r) =>
          row.map((letter, col) => (
            <i key={`${r}-${col}`} data-on={lit.has(r * COLS + col) || undefined} aria-hidden>
              {letter}
            </i>
          )),
        )}
        {[0, 1, 2, 3].map((i) => (
          <b key={i} className={c("corner")} data-corner={i} data-on={i < said.rest || undefined} aria-hidden />
        ))}
      </div>
      <p className={c("sentence")}>
        Es ist <b>{textOf(said)}</b>
      </p>
      <span className={`nova-w-small ${c("when")}`}>
        {pad(t.h)}:{pad(t.m)} Uhr · {part}
      </span>
      <div className={c("opt")}>
        <span className="nova-w-small">Mundart</span>
        <Chips
          label="Mundart"
          value={config.dialect}
          options={[
            { value: "hoch", label: "Hochdeutsch" },
            { value: "sued", label: "Süddeutsch" },
          ]}
          onChange={(dialect) => setConfig({ dialect })}
        />
      </div>
      <div className={c("opt")}>
        <span className="nova-w-small">Genauigkeit</span>
        <Chips
          label="Genauigkeit"
          value={config.casual ? "casual" : "five"}
          options={[
            { value: "five", label: "Fünf-Minuten-Takt" },
            { value: "casual", label: "Wie man spricht" },
          ]}
          onChange={(value) => setConfig({ casual: value === "casual" })}
        />
      </div>
      <p className={`nova-w-small ${c("hint")}`}>{config.dialect === "sued" ? "Süddeutsch: „viertel vier“ ist 15:15, „dreiviertel vier“ ist 15:45." : "Hochdeutsch: „viertel nach drei“ ist 15:15, „viertel vor vier“ ist 15:45."}</p>
    </div>
  );
}

export const wordClockWidget = defineWidget<WordConfig>({
  kind: "wordclock",
  name: "Wortuhr",
  description: "Die Uhrzeit in deutschen Worten: „es ist viertel nach drei“, auf dem klassischen Buchstabenfeld.",
  category: "time",
  icon: MessageSquareText,
  sizes: ["s", "m", "l"],
  defaultSize: "l",
  defaults: { dialect: "hoch", casual: false },
  keywords: "wortuhr worte wörter uhr zeit deutsch viertel halb nach vor buchstaben text satz qlocktwo sagen",
  cardWidth: 300,
  Tile: WordTile,
  Card: WordCard,
});
