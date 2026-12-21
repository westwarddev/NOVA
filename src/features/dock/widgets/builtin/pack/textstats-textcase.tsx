import { CaseSensitive, Check, ClipboardPaste, Copy, Eraser, Type } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { Btn, CardHead, Chips, Stepper, TileBox } from "../../kit";
import { copyText, useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { clipState } from "../daily";
import "./textstats-textcase.css";

// ---------------------------------------------------------------------------
// Shared: the text a widget keeps, pasting, short feedback
// ---------------------------------------------------------------------------

interface TextData {
  text: string;
}
const EMPTY_TEXT: TextData = { text: "" };
/** Typing stops this long before the text is kept. */
const KEEP_MS = 400;

/** The text of one widget: kept in NOVA's database; a picture starts with a sample and keeps nothing. */
function useText(id: string, preview: boolean, sample: string): [string, (text: string) => void] {
  const [data, setData] = useWidgetData<TextData>(id, EMPTY_TEXT, !preview, KEEP_MS);
  const [local, setLocal] = useState(sample);
  const stored = typeof data.text === "string" ? data.text : "";
  const setStored = useCallback((text: string) => setData({ text }), [setData]);
  return preview ? [local, setLocal] : [stored, setStored];
}

/** The newest text of the clipboard: from the dock's history, else the page's own clipboard. */
async function readClipboardText(keyboard: (on: boolean) => void): Promise<string | null> {
  if (isDesktop()) {
    try {
      const clips = clipState(await callNative<unknown>("dock_clipboard")).clips;
      const hit = clips.find((clip) => !clip.image && !clip.pinned && clip.text.trim() !== "") ?? clips.find((clip) => !clip.image && clip.text.trim() !== "");
      if (hit) return hit.text;
    } catch {
      // The history is not there: the clipboard itself.
    }
  }
  try {
    const text = await navigator.clipboard.readText();
    if (text.trim() !== "") return text;
  } catch {
    // The page may not read it now: once more with the keyboard.
  }
  keyboard(true);
  await new Promise((resolve) => setTimeout(resolve, 160));
  try {
    const text = await navigator.clipboard.readText();
    return text.trim() !== "" ? text : null;
  } catch {
    return null;
  } finally {
    keyboard(false);
  }
}

/** True for a moment after `flash()` (a button that says "Kopiert"). */
function useFlash(ms = 1400): [boolean, () => void] {
  const [on, setOn] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  const flash = useCallback(() => {
    setOn(true);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setOn(false), ms);
  }, [ms]);
  return [on, flash];
}

function TextField({ value, onChange, keyboard, preview, placeholder }: { value: string; onChange: (text: string) => void; keyboard: (on: boolean) => void; preview: boolean; placeholder: string }) {
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );
  return (
    <textarea
      className="pk-textstats-textcase-field"
      value={value}
      maxLength={100_000}
      spellCheck={false}
      placeholder={placeholder}
      onPointerDown={() => !preview && keyboard(true)}
      onFocus={() => !preview && keyboard(true)}
      onChange={(event) => onChange(event.target.value)}
    />
  );
}

const number = (n: number) => n.toLocaleString("de-DE");

// ---------------------------------------------------------------------------
// Text-Zähler
// ---------------------------------------------------------------------------

interface TextStatsConfig {
  /** Words per minute for the reading time. */
  speed: number;
}

const STATS_SAMPLE = "Der Morgen begann ruhig. Die Sonne stand tief über dem Hafen, und irgendwo schlug eine Glocke zweimal.\n\nBis zum Mittag würde sich das ändern.";

interface Stats {
  words: number;
  chars: number;
  charsNoSpace: number;
  lines: number;
  sentences: number;
  paragraphs: number;
}

function countText(text: string): Stats {
  const trimmed = text.trim();
  if (!trimmed) return { words: 0, chars: 0, charsNoSpace: 0, lines: 0, sentences: 0, paragraphs: 0 };
  return {
    words: trimmed.split(/\s+/).length,
    chars: Array.from(text).length,
    charsNoSpace: Array.from(text.replace(/\s/g, "")).length,
    lines: text.split(/\r\n|\r|\n/).length,
    sentences: trimmed.split(/[.!?…]+(?:\s|$)/).filter((part) => part.trim() !== "").length,
    paragraphs: trimmed.split(/\n\s*\n/).filter((part) => part.trim() !== "").length,
  };
}

/** "8 s", "3 Min 20 s", "1 Std 5 Min". */
function duration(seconds: number): string {
  const total = Math.round(seconds);
  if (total < 1) return "–";
  if (total < 10) return "< 10 s";
  if (total < 60) return `${total} s`;
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = total % 60;
  if (hours > 0) return minutes ? `${hours} Std ${minutes} Min` : `${hours} Std`;
  return rest ? `${minutes} Min ${rest} s` : `${minutes} Min`;
}

/** 1234 → "1,2k": a number that has to fit in a small tile. */
function compact(n: number): string {
  if (n < 1000) return String(n);
  if (n < 10_000) return `${(n / 1000).toFixed(1).replace(".", ",")}k`;
  return `${Math.round(n / 1000)}k`;
}

const speedOf = (config: TextStatsConfig) => (Number.isFinite(config.speed) && config.speed >= 50 ? config.speed : 200);

function TextStatsTile({ widget, config, size, preview }: DockWidgetProps<TextStatsConfig>) {
  const [text] = useText(widget.id, preview, STATS_SAMPLE);
  const stats = useMemo(() => countText(text), [text]);
  const reading = duration((stats.words / speedOf(config)) * 60);
  return (
    <TileBox>
      {size === "s" ? (
        stats.words > 0 ? (
          <span className="pk-textstats-textcase-num" title={`${number(stats.words)} Wörter`}>
            {compact(stats.words)}
          </span>
        ) : (
          <Type size="1.25em" strokeWidth={2.2} />
        )
      ) : (
        <>
          <span className="pk-textstats-textcase-glyph">
            <Type size="1.1em" strokeWidth={2.2} />
          </span>
          <span className="nova-w-stack">
            <b className="nova-w-mid">{stats.words > 0 ? `${number(stats.words)} ${stats.words === 1 ? "Wort" : "Wörter"}` : "Text einfügen"}</b>
            <span className="nova-w-small">{stats.words > 0 ? `${number(stats.chars)} Zeichen${size === "l" ? ` · ${reading}` : ""}` : "Wörter zählen"}</span>
          </span>
        </>
      )}
    </TileBox>
  );
}

function TextStatsCard({ widget, config, setConfig, preview, keyboard }: DockWidgetProps<TextStatsConfig>) {
  const [text, setText] = useText(widget.id, preview, STATS_SAMPLE);
  const stats = useMemo(() => countText(text), [text]);
  const speed = speedOf(config);
  const [sure, setSure] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const sureTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (sureTimer.current) clearTimeout(sureTimer.current);
    },
    [],
  );
  const paste = () => {
    if (preview) return;
    setProblem(null);
    void readClipboardText(keyboard).then((clip) => {
      if (clip === null) setProblem("In der Zwischenablage liegt kein Text.");
      else setText(clip);
    });
  };
  const clear = () => {
    if (!text) return;
    if (!sure) {
      setSure(true);
      if (sureTimer.current) clearTimeout(sureTimer.current);
      sureTimer.current = setTimeout(() => setSure(false), 2500);
      return;
    }
    if (sureTimer.current) clearTimeout(sureTimer.current);
    setSure(false);
    if (!preview) setText("");
  };
  return (
    <div className="nova-w-card">
      <CardHead icon={Type} title="Text-Zähler" />
      <TextField value={text} onChange={setText} keyboard={keyboard} preview={preview} placeholder="Text einfügen oder tippen …" />
      <div className="pk-textstats-textcase-hero">
        <b>{number(stats.words)}</b>
        <span>{stats.words === 1 ? "Wort" : "Wörter"}</span>
        <span style={{ marginLeft: "auto" }}>Lesezeit {duration((stats.words / speed) * 60)}</span>
      </div>
      <div className="pk-textstats-textcase-grid">
        <div>
          <b>{number(stats.chars)}</b>
          <small>ZEICHEN</small>
        </div>
        <div>
          <b>{number(stats.charsNoSpace)}</b>
          <small>OHNE LEERZ.</small>
        </div>
        <div>
          <b>{duration((stats.words / 130) * 60)}</b>
          <small>SPRECHZEIT</small>
        </div>
        <div>
          <b>{number(stats.sentences)}</b>
          <small>SÄTZE</small>
        </div>
        <div>
          <b>{number(stats.paragraphs)}</b>
          <small>ABSÄTZE</small>
        </div>
        <div>
          <b>{number(stats.lines)}</b>
          <small>ZEILEN</small>
        </div>
      </div>
      <Stepper label="Lesetempo" value={speed} min={100} max={400} step={25} format={(value) => `${value} W/Min`} onChange={(value) => setConfig({ speed: value })} />
      {problem && <p className="nova-w-empty">{problem}</p>}
      <div className="pk-textstats-textcase-actions">
        <Btn onClick={paste} disabled={preview}>
          <ClipboardPaste size={14} /> Einfügen
        </Btn>
        <Btn tone={sure ? "danger" : "plain"} onClick={clear} disabled={!text}>
          <Eraser size={14} /> {sure ? "Wirklich leeren?" : "Leeren"}
        </Btn>
      </div>
    </div>
  );
}

export const textStatsWidget = defineWidget<TextStatsConfig>({
  kind: "textstats",
  name: "Text-Zähler",
  description: "Zählt Wörter, Zeichen und Lesezeit eines eingefügten Texts.",
  category: "work",
  icon: Type,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { speed: 200 },
  keywords: "wörter zählen zeichen buchstaben lesezeit sprechzeit sätze absätze zeilen wortzahl länge text zähler count words characters",
  cardWidth: 330,
  Tile: TextStatsTile,
  Card: TextStatsCard,
});

// ---------------------------------------------------------------------------
// Groß/Klein-Umwandler
// ---------------------------------------------------------------------------

type CaseMode = "upper" | "lower" | "title" | "sentence" | "camel" | "pascal" | "snake" | "kebab";

interface CaseDef {
  value: CaseMode;
  label: string;
  /** What the tile shows in a small size. */
  short: string;
  run: (text: string) => string;
}

const de = (text: string) => text.toLocaleLowerCase("de");
const capital = (word: string) => word.charAt(0).toLocaleUpperCase("de") + de(word.slice(1));

/** The words of a line, camelCase and separators split. */
function wordsOf(line: string): string[] {
  return line.replace(/(\p{Ll}|\p{N})(\p{Lu})/gu, "$1 $2").match(/[\p{L}\p{N}]+/gu) ?? [];
}

/** Every line becomes one identifier. */
function identifiers(text: string, join: (words: string[]) => string): string {
  return text
    .split(/\r\n|\r|\n/)
    .map((line) => join(wordsOf(line)))
    .join("\n");
}

const UPPER_CASE: CaseDef = { value: "upper", label: "GROSS", short: "ABC", run: (text) => text.toLocaleUpperCase("de") };

const CASES: readonly CaseDef[] = [
  UPPER_CASE,
  { value: "lower", label: "klein", short: "abc", run: de },
  { value: "title", label: "Titel", short: "Abc", run: (text) => de(text).replace(/(^|[^\p{L}\p{N}'’])(\p{L})/gu, (_m: string, before: string, letter: string) => before + letter.toLocaleUpperCase("de")) },
  { value: "sentence", label: "Satz", short: "Abc.", run: (text) => de(text).replace(/(^\s*|[.!?]\s+|\n\s*)(\p{L})/gu, (_m: string, before: string, letter: string) => before + letter.toLocaleUpperCase("de")) },
  { value: "camel", label: "camelCase", short: "aBc", run: (text) => identifiers(text, (words) => words.map((word, i) => (i === 0 ? de(word) : capital(word))).join("")) },
  { value: "pascal", label: "PascalCase", short: "ABc", run: (text) => identifiers(text, (words) => words.map(capital).join("")) },
  { value: "snake", label: "snake_case", short: "a_b", run: (text) => identifiers(text, (words) => words.map(de).join("_")) },
  { value: "kebab", label: "kebab-case", short: "a-b", run: (text) => identifiers(text, (words) => words.map(de).join("-")) },
];

const caseOf = (mode: string): CaseDef => CASES.find((c) => c.value === mode) ?? UPPER_CASE;

interface TextCaseConfig {
  mode: CaseMode;
}

const CASE_SAMPLE = "Hallo Welt, schön dass du da bist";

function TextCaseTile({ widget, config, size, preview }: DockWidgetProps<TextCaseConfig>) {
  const [text] = useText(widget.id, preview, CASE_SAMPLE);
  const mode = caseOf(config.mode);
  const snippet = useMemo(() => mode.run(text.slice(0, 200)).replace(/\s+/g, " ").trim().slice(0, 60), [mode, text]);
  return (
    <TileBox>
      {size === "s" ? (
        <span className="pk-textstats-textcase-aa" title={mode.label}>
          {mode.short}
        </span>
      ) : (
        <>
          <span className="pk-textstats-textcase-glyph">
            <span className="pk-textstats-textcase-aa">{mode.short}</span>
          </span>
          <span className="nova-w-stack">
            <b className="nova-w-mid">{mode.label}</b>
            <span className="nova-w-small">{snippet || "Text einfügen"}</span>
          </span>
        </>
      )}
    </TileBox>
  );
}

function TextCaseCard({ widget, config, setConfig, preview, keyboard }: DockWidgetProps<TextCaseConfig>) {
  const [text, setText] = useText(widget.id, preview, CASE_SAMPLE);
  const mode = caseOf(config.mode);
  const result = useMemo(() => mode.run(text), [mode, text]);
  const [copied, flashCopied] = useFlash();
  const [problem, setProblem] = useState<string | null>(null);
  const copy = async () => {
    if (preview || !result) return;
    setProblem(null);
    if (await copyText(result, keyboard)) flashCopied();
    else setProblem("Das konnte NOVA nicht kopieren. Markier den Text unten und kopier ihn mit Strg+C.");
  };
  const paste = () => {
    if (preview) return;
    setProblem(null);
    void readClipboardText(keyboard).then((clip) => {
      if (clip === null) setProblem("In der Zwischenablage liegt kein Text.");
      else setText(clip);
    });
  };
  return (
    <div className="nova-w-card">
      <CardHead icon={CaseSensitive} title="Groß/Klein" />
      <TextField value={text} onChange={setText} keyboard={keyboard} preview={preview} placeholder="Text einfügen oder tippen …" />
      <Chips label="Schreibweise" value={mode.value} options={CASES} onChange={(value) => setConfig({ mode: value })} />
      <p className="pk-textstats-textcase-result" data-empty={!result || undefined}>
        {result || "Hier steht das Ergebnis."}
      </p>
      {problem && <p className="nova-w-empty">{problem}</p>}
      <div className="pk-textstats-textcase-actions">
        <Btn tone="primary" onClick={() => void copy()} disabled={!result}>
          {copied ? <Check size={14} strokeWidth={3} /> : <Copy size={14} />} {copied ? "Kopiert" : "Kopieren"}
        </Btn>
        <Btn onClick={() => !preview && setText(result)} disabled={!result || result === text} label="Ergebnis als Text übernehmen">
          Übernehmen
        </Btn>
        <Btn onClick={paste} disabled={preview} label="Text aus der Zwischenablage einfügen">
          <ClipboardPaste size={14} /> Einfügen
        </Btn>
      </div>
    </div>
  );
}

export const textCaseWidget = defineWidget<TextCaseConfig>({
  kind: "textcase",
  name: "Groß/Klein",
  description: "Wandelt Text in GROSS, klein, Titel, camelCase und mehr um und kopiert ihn.",
  category: "work",
  icon: CaseSensitive,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { mode: "upper" },
  keywords: "großbuchstaben kleinbuchstaben umwandeln versalien titel satz camelcase pascalcase snake kebab schreibweise text kopieren uppercase lowercase case",
  cardWidth: 340,
  Tile: TextCaseTile,
  Card: TextCaseCard,
});
