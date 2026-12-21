import { ArrowUpDown, Check, Copy, Eraser, Landmark, Play, Radio, Square } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { copyText } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./morse-roman.css";

// ===========================================================================
// Morse-Übersetzer
// ===========================================================================

const MORSE: Readonly<Record<string, string>> = {
  A: ".-", B: "-...", C: "-.-.", D: "-..", E: ".", F: "..-.", G: "--.", H: "....", I: "..", J: ".---",
  K: "-.-", L: ".-..", M: "--", N: "-.", O: "---", P: ".--.", Q: "--.-", R: ".-.", S: "...", T: "-",
  U: "..-", V: "...-", W: ".--", X: "-..-", Y: "-.--", Z: "--..",
  Ä: ".-.-", Ö: "---.", Ü: "..--", ß: "...--..",
  "0": "-----", "1": ".----", "2": "..---", "3": "...--", "4": "....-", "5": ".....", "6": "-....", "7": "--...", "8": "---..", "9": "----.",
  ".": ".-.-.-", ",": "--..--", "?": "..--..", "'": ".----.", "!": "-.-.--", "/": "-..-.", "(": "-.--.", ")": "-.--.-",
  "&": ".-...", ":": "---...", ";": "-.-.-.", "=": "-...-", "+": ".-.-.", "-": "-....-", '"': ".-..-.", "@": ".--.-.",
};

const MORSE_BACK: Readonly<Record<string, string>> = Object.fromEntries(Object.entries(MORSE).map(([letter, code]) => [code, letter]));

const MORSE_MAX = 300;

/** Text to Morse: letters apart by a space, words by " / ". What has no code is left out and counted. */
function textToMorse(text: string): { code: string; skipped: number } {
  let skipped = 0;
  const words = text
    .toUpperCase()
    .replace(/ẞ/g, "ß")
    .split(/\s+/)
    .map((word) =>
      [...word]
        .map((letter) => {
          const code = MORSE[letter];
          if (code === undefined) skipped += 1;
          return code;
        })
        .filter((code): code is string => code !== undefined)
        .join(" "),
    )
    .filter((word) => word !== "");
  return { code: words.join(" / "), skipped };
}

/** Morse to text: dots and dashes (also · – − _), letters by a space, words by "/" or "|" or wide gaps. */
function morseToText(code: string): { text: string; unknown: number } {
  let unknown = 0;
  const clean = code.replace(/[·•]/g, ".").replace(/[–—−_]/g, "-");
  const words = clean
    .split(/\s*[/|]\s*|\s{3,}/)
    .map((word) =>
      word
        .trim()
        .split(/\s+/)
        .filter((part) => part !== "")
        .map((part) => {
          const letter = MORSE_BACK[part];
          if (letter === undefined) unknown += 1;
          return letter ?? "?";
        })
        .join(""),
    )
    .filter((word) => word !== "");
  return { text: words.join(" "), unknown };
}

type MorseMode = "to" | "from";
type MorseSpeed = "slow" | "normal" | "fast";
interface MorseConfig {
  text: string;
  mode: MorseMode;
  speed: MorseSpeed;
}

const MORSE_UNIT: Readonly<Record<MorseSpeed, number>> = { slow: 0.12, normal: 0.08, fast: 0.05 };
const MORSE_SAMPLE = "SOS";

function useMorse({ config, preview }: Pick<DockWidgetProps<MorseConfig>, "config" | "preview">) {
  const mode: MorseMode = config.mode === "from" ? "from" : "to";
  const raw = typeof config.text === "string" ? config.text : "";
  const text = preview && raw === "" ? (mode === "to" ? MORSE_SAMPLE : "... --- ...") : raw;
  const result = mode === "to" ? textToMorse(text) : morseToText(text);
  const out = "code" in result ? result.code : result.text;
  const problems = "skipped" in result ? result.skipped : result.unknown;
  return { mode, text, out, problems };
}

function MorseTile(props: DockWidgetProps<MorseConfig>) {
  const { size } = props;
  const { mode, text, out } = useMorse(props);
  const code = mode === "to" ? out : text;
  const letters = mode === "to" ? text : out;
  return (
    <TileBox className="pk-morse-roman-tile">
      <span className="pk-morse-roman-glyph">
        <Radio size="1.35em" />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="pk-morse-roman-code">{code.trim() === "" ? "· − · ·" : code}</b>
          <span className="nova-w-small">{letters.trim() === "" ? "Morse-Übersetzer" : letters}</span>
        </span>
      )}
    </TileBox>
  );
}

/** Sounds a code through the speakers: a short sine tone per dot and dash, never longer than the text. */
function playMorse(code: string, unit: number): { stop: () => void; length: number } | null {
  const Ctx = window.AudioContext;
  if (typeof Ctx !== "function") return null;
  const context = new Ctx();
  let t = context.currentTime + 0.06;
  for (const symbol of code) {
    if (symbol === "." || symbol === "-") {
      const length = (symbol === "." ? 1 : 3) * unit;
      const osc = context.createOscillator();
      const gain = context.createGain();
      osc.type = "sine";
      osc.frequency.value = 640;
      gain.gain.setValueAtTime(0, t);
      gain.gain.linearRampToValueAtTime(0.18, t + 0.006);
      gain.gain.setValueAtTime(0.18, t + length - 0.008);
      gain.gain.linearRampToValueAtTime(0, t + length);
      osc.connect(gain).connect(context.destination);
      osc.start(t);
      osc.stop(t + length + 0.01);
      t += length + unit;
    } else if (symbol === " ") {
      t += 2 * unit;
    } else if (symbol === "/") {
      t += 3 * unit;
    }
  }
  return {
    length: Math.max(0, t - context.currentTime),
    stop: () => {
      void context.close().catch(() => undefined);
    },
  };
}

function MorseCard(props: DockWidgetProps<MorseConfig>) {
  const { config, setConfig, preview, keyboard } = props;
  const { mode, text, out, problems } = useMorse(props);
  const [copied, setCopied] = useState(false);
  const [playing, setPlaying] = useState(false);
  const player = useRef<{ stop: () => void } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const speed: MorseSpeed = config.speed === "slow" || config.speed === "fast" ? config.speed : "normal";

  const halt = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    player.current?.stop();
    player.current = null;
    setPlaying(false);
  };
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
      player.current?.stop();
      keyboard(false);
    },
    [keyboard],
  );

  const code = mode === "to" ? out : text;
  const play = () => {
    if (preview || playing || code.trim() === "") return;
    const started = playMorse(code, MORSE_UNIT[speed]);
    if (!started) return;
    player.current = started;
    setPlaying(true);
    timer.current = setTimeout(halt, started.length * 1000 + 250);
  };
  const copy = async () => {
    if (preview || out === "") return;
    if (await copyText(out, keyboard)) {
      setCopied(true);
      setTimeout(() => setCopied(false), 1200);
    }
  };
  const swap = () => {
    if (preview) return;
    halt();
    setConfig({ mode: mode === "to" ? "from" : "to", text: out.slice(0, MORSE_MAX) });
  };

  return (
    <div className="nova-w-card pk-morse-roman-card">
      <CardHead icon={Radio} title="Morse-Übersetzer" />
      <Chips
        label="Richtung"
        value={mode}
        options={[
          { value: "to" as MorseMode, label: "Text → Morse" },
          { value: "from" as MorseMode, label: "Morse → Text" },
        ]}
        onChange={(next) => {
          if (next === mode || preview) return;
          halt();
          setConfig({ mode: next, text: "" });
        }}
      />
      <label className="pk-morse-roman-field">
        <small>{mode === "to" ? "Dein Text" : "Morsezeichen"}</small>
        <textarea
          rows={3}
          maxLength={MORSE_MAX}
          value={text}
          readOnly={preview}
          spellCheck={false}
          placeholder={mode === "to" ? "Schreib etwas …" : "··· −−− ··· oder ... --- ..."}
          aria-label={mode === "to" ? "Dein Text" : "Morsezeichen"}
          onPointerDown={() => !preview && keyboard(true)}
          onFocus={() => !preview && keyboard(true)}
          onChange={(event) => {
            halt();
            setConfig({ text: event.target.value });
          }}
        />
      </label>
      <div className="pk-morse-roman-field" data-result data-bad={problems > 0 || undefined}>
        <small>{mode === "to" ? "Morse" : "Text"}</small>
        <output className="pk-morse-roman-out" data-text={mode === "from" || undefined} data-empty={out === "" || undefined}>
          {out === "" ? "Hier erscheint die Übersetzung." : out}
        </output>
      </div>
      {problems > 0 && <p className="pk-morse-roman-error">{mode === "to" ? `${problems} Zeichen ohne Morsecode ausgelassen.` : `${problems} Zeichen nicht erkannt (als ? gezeigt).`}</p>}
      <div className="pk-morse-roman-actions">
        <Btn tone="primary" onClick={playing ? halt : play} disabled={code.trim() === ""} label={playing ? "Stoppen" : "Abspielen"}>
          {playing ? <Square size={13} /> : <Play size={13} />}
          {playing ? "Stopp" : "Abspielen"}
        </Btn>
        <Btn onClick={() => void copy()} disabled={out === ""} label="Ergebnis kopieren">
          {copied ? <Check size={13} /> : <Copy size={13} />}
          {copied ? "Kopiert" : "Kopieren"}
        </Btn>
        <Btn round onClick={swap} disabled={out === ""} label="Ergebnis zurück in die Eingabe tauschen">
          <ArrowUpDown size={14} />
        </Btn>
        <Btn round onClick={() => !preview && (halt(), setConfig({ text: "" }))} disabled={text === ""} label="Leeren">
          <Eraser size={14} />
        </Btn>
      </div>
      <Chips
        label="Tempo"
        value={speed}
        options={[
          { value: "slow" as MorseSpeed, label: "Langsam" },
          { value: "normal" as MorseSpeed, label: "Normal" },
          { value: "fast" as MorseSpeed, label: "Schnell" },
        ]}
        onChange={(next) => !preview && setConfig({ speed: next })}
      />
      <p className="pk-morse-roman-hint">Buchstaben trennt ein Leerzeichen, Wörter ein „/“. Umlaute und Satzzeichen gehen auch.</p>
    </div>
  );
}

export const morseWidget = defineWidget<MorseConfig>({
  kind: "morse",
  name: "Morse-Übersetzer",
  description: "Text in Morsezeichen und zurück – mit Ton zum Anhören.",
  category: "fun",
  icon: Radio,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { text: "", mode: "to", speed: "normal" },
  keywords: "morsen morsecode morsealphabet sos funk signal punkt strich piep übersetzer code",
  cardWidth: 320,
  Tile: MorseTile,
  Card: MorseCard,
});

// ===========================================================================
// Römische Zahlen
// ===========================================================================

const ROMAN_STEPS: readonly (readonly [number, string])[] = [
  [1000, "M"], [900, "CM"], [500, "D"], [400, "CD"], [100, "C"], [90, "XC"], [50, "L"], [40, "XL"], [10, "X"], [9, "IX"], [5, "V"], [4, "IV"], [1, "I"],
];
const ROMAN_VALUE: Readonly<Record<string, number>> = { I: 1, V: 5, X: 10, L: 50, C: 100, D: 500, M: 1000 };
const ROMAN_KEYS: readonly { letter: string; value: number }[] = [
  { letter: "I", value: 1 }, { letter: "V", value: 5 }, { letter: "X", value: 10 }, { letter: "L", value: 50 },
  { letter: "C", value: 100 }, { letter: "D", value: 500 }, { letter: "M", value: 1000 },
];

/** 1–3999 as Roman numerals, otherwise null. */
function toRoman(n: number): string | null {
  if (!Number.isInteger(n) || n < 1 || n > 3999) return null;
  let rest = n;
  let out = "";
  for (const [value, letters] of ROMAN_STEPS) {
    while (rest >= value) {
      out += letters;
      rest -= value;
    }
  }
  return out;
}

/** Roman numerals to a number; also loose ones (IIII, VIIII) that are summed by the usual rule. */
function fromRoman(roman: string): number | null {
  const letters = roman.toUpperCase();
  if (!/^[IVXLCDM]+$/.test(letters)) return null;
  let total = 0;
  for (let i = 0; i < letters.length; i += 1) {
    const here = ROMAN_VALUE[letters[i]!] ?? 0;
    const next = ROMAN_VALUE[letters[i + 1] ?? ""] ?? 0;
    total += here < next ? -here : here;
  }
  return total >= 1 && total <= 3999 ? total : null;
}

type RomanRead =
  | { kind: "empty" }
  | { kind: "bad"; error: string }
  | { kind: "number"; number: number; roman: string }
  | { kind: "roman"; number: number; roman: string; note: string | null };

/** What was typed: a number (gives its Roman form) or Roman letters (gives the number). */
function readRoman(input: string): RomanRead {
  const text = input.trim();
  if (text === "") return { kind: "empty" };
  if (/^\d+$/.test(text)) {
    const n = Number(text);
    const roman = toRoman(n);
    if (roman === null) return { kind: "bad", error: n < 1 ? "Römisch gibt es erst ab 1." : "Römisch reicht hier bis 3999." };
    return { kind: "number", number: n, roman };
  }
  const n = fromRoman(text);
  if (n === null) return { kind: "bad", error: /^[IVXLCDMivxlcdm\s]+$/.test(text) ? "Das ergibt keine Zahl von 1 bis 3999." : "Ich lese nur Ziffern oder die Buchstaben I V X L C D M." };
  const canonical = toRoman(n) ?? "";
  const given = text.toUpperCase().replace(/\s+/g, "");
  return { kind: "roman", number: n, roman: canonical, note: canonical === given ? null : `Üblich geschrieben: ${canonical}` };
}

interface RomanConfig {
  value: string;
}

function useRoman({ config, preview }: Pick<DockWidgetProps<RomanConfig>, "config" | "preview">) {
  const year = new Date().getFullYear();
  const raw = typeof config.value === "string" ? config.value : "";
  const value = preview && raw === "" ? String(year) : raw;
  const read = readRoman(value);
  return { year, value, read };
}

function RomanTile(props: DockWidgetProps<RomanConfig>) {
  const { size } = props;
  const { year, read } = useRoman(props);
  const shown = read.kind === "number" || read.kind === "roman" ? { roman: read.roman, number: read.number } : { roman: toRoman(year) ?? "", number: year };
  return (
    <TileBox className="pk-morse-roman-tile">
      {size === "l" && (
        <span className="pk-morse-roman-glyph" data-tone="roman">
          <Landmark size="1.3em" />
        </span>
      )}
      <span className="nova-w-stack pk-morse-roman-center">
        <b className="pk-morse-roman-tile-roman" data-s={size === "s" || undefined}>
          {shown.roman}
        </b>
        <span className="nova-w-small">{shown.number}</span>
      </span>
    </TileBox>
  );
}

function RomanCard(props: DockWidgetProps<RomanConfig>) {
  const { setConfig, preview, keyboard } = props;
  const { year, value, read } = useRoman(props);
  const [copied, setCopied] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  const set = (next: string) => !preview && setConfig({ value: next.slice(0, 16) });
  const ok = read.kind === "number" || read.kind === "roman";
  const answer = read.kind === "number" ? read.roman : read.kind === "roman" ? String(read.number) : "";
  const copy = async () => {
    if (preview || !ok) return;
    if (await copyText(answer, keyboard)) {
      setCopied(true);
      setTimeout(() => setCopied(false), 1200);
    }
  };
  return (
    <div className="nova-w-card pk-morse-roman-card">
      <CardHead icon={Landmark} title="Römische Zahlen" />
      <label className="pk-morse-roman-field" data-bad={read.kind === "bad" || undefined}>
        <small>Zahl oder römisch</small>
        <input
          value={value}
          maxLength={16}
          readOnly={preview}
          spellCheck={false}
          autoComplete="off"
          placeholder="z. B. 1994 oder MCMXCIV"
          aria-label="Zahl oder römische Zahl"
          aria-invalid={read.kind === "bad" || undefined}
          onPointerDown={() => !preview && keyboard(true)}
          onFocus={() => !preview && keyboard(true)}
          onChange={(event) => set(event.target.value)}
        />
      </label>
      <div className="pk-morse-roman-field" data-result>
        <small>{read.kind === "number" ? "Römisch" : read.kind === "roman" ? "Zahl" : "Ergebnis"}</small>
        <output className="pk-morse-roman-big" data-empty={!ok || undefined}>
          {ok ? answer : "Gib oben etwas ein."}
        </output>
      </div>
      {read.kind === "bad" && <p className="pk-morse-roman-error">{read.error}</p>}
      {read.kind === "roman" && read.note && <p className="pk-morse-roman-note">{read.note}</p>}
      <div className="pk-morse-roman-actions">
        <Btn tone="primary" onClick={() => void copy()} disabled={!ok} label="Ergebnis kopieren">
          {copied ? <Check size={13} /> : <Copy size={13} />}
          {copied ? "Kopiert" : "Kopieren"}
        </Btn>
        <Btn onClick={() => set(String(year))} label={`Dieses Jahr: ${toRoman(year) ?? ""}`}>
          Jahr {year}
        </Btn>
        <Btn round onClick={() => set("")} disabled={value === ""} label="Leeren">
          <Eraser size={14} />
        </Btn>
      </div>
      <div className="pk-morse-roman-keys" role="group" aria-label="Römische Ziffern">
        {ROMAN_KEYS.map((key) => (
          <button key={key.letter} type="button" className="pk-morse-roman-key" aria-label={`${key.letter} für ${key.value}`} onClick={() => set(/^[IVXLCDMivxlcdm]*$/.test(value) ? value + key.letter : key.letter)}>
            {key.letter}
            <small>{key.value}</small>
          </button>
        ))}
      </div>
      <p className="pk-morse-roman-hint">Tipp eine Zahl von 1 bis 3999 oder römische Buchstaben, ich rechne in die andere Richtung.</p>
    </div>
  );
}

export const romanWidget = defineWidget<RomanConfig>({
  kind: "roman",
  name: "Römische Zahlen",
  description: "Zahlen in römische Ziffern umrechnen und zurück, von 1 bis 3999.",
  category: "learn",
  icon: Landmark,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { value: "" },
  keywords: "römisch roemisch ziffern zahlen umrechnen römer latein jahr jahreszahl mcm xiv iv",
  cardWidth: 320,
  Tile: RomanTile,
  Card: RomanCard,
});
