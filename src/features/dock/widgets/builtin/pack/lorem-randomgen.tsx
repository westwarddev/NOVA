import { Check, Copy, Dices, Pilcrow, RefreshCw, TextQuote } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { Btn, CardHead, Chips, Stepper, TileBox } from "../../kit";
import { copyText, useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./lorem-randomgen.css";

// ---------------------------------------------------------------------------
// Platzhaltertext
// ---------------------------------------------------------------------------

type LoremUnit = "words" | "sentences" | "paragraphs";

interface LoremConfig {
  unit: LoremUnit;
  count: number;
  classic: boolean;
}

const LOREM_DEFAULTS: LoremConfig = { unit: "paragraphs", count: 3, classic: true };

const UNITS: Record<LoremUnit, { label: string; one: string; many: string; min: number; max: number; step: number; start: number }> = {
  words: { label: "Wörter", one: "Wort", many: "Wörter", min: 5, max: 500, step: 5, start: 50 },
  sentences: { label: "Sätze", one: "Satz", many: "Sätze", min: 1, max: 30, step: 1, start: 5 },
  paragraphs: { label: "Absätze", one: "Absatz", many: "Absätze", min: 1, max: 12, step: 1, start: 3 },
};

const LOREM_WORDS = (
  "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore magna aliqua enim ad minim veniam quis nostrud exercitation ullamco laboris nisi aliquip ex ea commodo consequat duis aute irure in reprehenderit voluptate velit esse cillum eu fugiat nulla pariatur excepteur sint occaecat cupidatat non proident sunt culpa qui officia deserunt mollit anim id est laborum"
).split(" ");

const CLASSIC = LOREM_WORDS.slice(0, 8);

/** A small seeded generator, so a text stays the same until it is asked for a new one. */
function seeded(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const capital = (word: string) => word.charAt(0).toUpperCase() + word.slice(1);

/** The text for a setting. The first sentence is the classic one when asked for. */
function loremText(config: LoremConfig, seed: number): string {
  const rand = seeded(seed);
  const pick = () => LOREM_WORDS[Math.floor(rand() * LOREM_WORDS.length)] ?? "lorem";
  const between = (a: number, b: number) => a + Math.floor(rand() * (b - a + 1));
  let first = true;
  const sentence = (): string => {
    const length = between(6, 14);
    const words: string[] = first && config.classic ? [...CLASSIC] : [];
    first = false;
    while (words.length < length) words.push(pick());
    const comma = length > 9 ? between(3, length - 3) : -1;
    const text = words.map((w, i) => (i === comma - 1 ? `${w},` : w)).join(" ");
    return `${capital(text)}.`;
  };
  const { unit, count } = config;
  if (unit === "words") {
    const words: string[] = config.classic ? CLASSIC.slice(0, count) : [];
    while (words.length < count) words.push(pick());
    return `${capital(words.join(" "))}.`;
  }
  if (unit === "sentences") return Array.from({ length: count }, sentence).join(" ");
  return Array.from({ length: count }, () => Array.from({ length: between(3, 6) }, sentence).join(" ")).join("\n\n");
}

const countLabel = (config: LoremConfig) => `${config.count} ${config.count === 1 ? UNITS[config.unit].one : UNITS[config.unit].many}`;

function LoremTile({ config, size }: DockWidgetProps<LoremConfig>) {
  return (
    <TileBox className="pk-lorem-randomgen-tile">
      <span className="pk-lorem-randomgen-tile-glyph">
        <Pilcrow size="1.4em" strokeWidth={2.2} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack" style={{ minWidth: 0 }}>
          <b className="pk-lorem-randomgen-tile-text">Lorem ipsum</b>
          <span className="nova-w-small">{countLabel(config)}</span>
        </span>
      )}
    </TileBox>
  );
}

function LoremCard({ config, setConfig, preview }: DockWidgetProps<LoremConfig>) {
  const [seed, setSeed] = useState(() => (preview ? 7 : Math.floor(Math.random() * 2 ** 31)));
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  const text = useMemo(() => loremText(config, seed), [config, seed]);
  const spec = UNITS[config.unit];
  const words = text.split(/\s+/).filter(Boolean).length;

  const copy = async () => {
    if (preview) return;
    if (await copyText(text)) {
      setCopied(true);
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 1600);
    }
  };

  return (
    <div className="nova-w-card">
      <CardHead icon={Pilcrow} title="Platzhaltertext" />
      <Chips<LoremUnit>
        label="Einheit"
        value={config.unit}
        options={(Object.keys(UNITS) as LoremUnit[]).map((unit) => ({ value: unit, label: UNITS[unit].label }))}
        onChange={(unit) => setConfig({ unit, count: UNITS[unit].start })}
      />
      <Stepper label="Anzahl" value={config.count} min={spec.min} max={spec.max} step={spec.step} onChange={(count) => setConfig({ count })} />
      <label className="pk-lorem-randomgen-check">
        <input type="checkbox" checked={config.classic} onChange={(e) => setConfig({ classic: e.target.checked })} />
        Mit „Lorem ipsum dolor sit amet“ beginnen
      </label>
      <div className="pk-lorem-randomgen-text" tabIndex={0}>
        {text}
      </div>
      <div className="pk-lorem-randomgen-meta">
        <span>
          <b>{words}</b> Wörter · <b>{text.length}</b> Zeichen
        </span>
      </div>
      <div className="pk-lorem-randomgen-actions">
        <Btn tone="primary" wide onClick={() => void copy()}>
          {copied ? <Check size={15} /> : <Copy size={15} />}
          {copied ? "Kopiert" : "Kopieren"}
        </Btn>
        <Btn round label="Neuer Text" onClick={() => setSeed(Math.floor(Math.random() * 2 ** 31))}>
          <RefreshCw size={15} />
        </Btn>
      </div>
    </div>
  );
}

export const loremWidget = defineWidget<LoremConfig>({
  kind: "lorem",
  name: "Platzhaltertext",
  description: "Lorem ipsum in wählbarer Länge – Wörter, Sätze oder Absätze, ein Klick zum Kopieren.",
  category: "work",
  icon: TextQuote,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: LOREM_DEFAULTS,
  keywords: "lorem ipsum blindtext platzhalter dummy text absatz design layout kopieren",
  cardWidth: 320,
  Tile: LoremTile,
  Card: LoremCard,
});

// ---------------------------------------------------------------------------
// Zufallsgenerator
// ---------------------------------------------------------------------------

type GenMode = "number" | "uuid" | "yesno";

interface GenConfig {
  mode: GenMode;
  min: number;
  max: number;
}

interface GenResult {
  mode: GenMode;
  text: string;
}

interface GenData {
  last: GenResult | null;
}

const GEN_DEFAULTS: GenConfig = { mode: "number", min: 1, max: 100 };
const SAMPLE_RESULT: GenResult = { mode: "number", text: "42" };

/** A random number from 0 up to (not including) `span`, without a bias (a good source when there is one). */
function below(span: number): number {
  const c = globalThis.crypto;
  if (!c || typeof c.getRandomValues !== "function") return Math.floor(Math.random() * span);
  const buf = new Uint32Array(2);
  if (span <= 4294967296) {
    const limit = 4294967296 - (4294967296 % span);
    for (let i = 0; i < 16; i++) {
      c.getRandomValues(buf);
      const v = buf[0] ?? 0;
      if (v < limit) return v % span;
    }
    return Math.floor(Math.random() * span);
  }
  c.getRandomValues(buf);
  const fraction = ((buf[0] ?? 0) * 2 ** 21 + ((buf[1] ?? 0) >>> 11)) / 2 ** 53;
  return Math.floor(fraction * span);
}

function makeUuid(): string {
  const c = globalThis.crypto;
  if (c && typeof c.randomUUID === "function") return c.randomUUID();
  const bytes = new Uint8Array(16);
  if (c && typeof c.getRandomValues === "function") c.getRandomValues(bytes);
  else for (let i = 0; i < 16; i++) bytes[i] = Math.floor(Math.random() * 256);
  bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x40;
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80;
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

function randomResult(config: GenConfig): GenResult {
  if (config.mode === "uuid") return { mode: "uuid", text: makeUuid() };
  if (config.mode === "yesno") return { mode: "yesno", text: below(2) === 0 ? "Ja" : "Nein" };
  const lo = Math.ceil(Math.min(config.min, config.max));
  const hi = Math.floor(Math.max(config.min, config.max));
  const value = lo + below(hi - lo + 1);
  return { mode: "number", text: String(value) };
}

const MODE_LABEL: Record<GenMode, string> = { number: "Zahl", uuid: "UUID", yesno: "Ja / Nein" };
const SAFE = 9_007_199_254_740_000;
const PRESETS = [
  { value: "1-6", label: "1–6", min: 1, max: 6 },
  { value: "1-10", label: "1–10", min: 1, max: 10 },
  { value: "1-100", label: "1–100", min: 1, max: 100 },
  { value: "0-999", label: "0–999", min: 0, max: 999 },
] as const;

function tileText(result: GenResult): string {
  return result.mode === "uuid" ? `${result.text.slice(0, 4)}…` : result.text;
}

function GenTile({ widget, config, size, preview }: DockWidgetProps<GenConfig>) {
  const [data] = useWidgetData<GenData>(widget.id, { last: null }, !preview);
  const last = data.last ?? (preview ? SAMPLE_RESULT : null);
  const tone = last?.mode === "yesno" ? (last.text === "Ja" ? "pk-lorem-randomgen-tile-yes" : "pk-lorem-randomgen-tile-no") : "";
  return (
    <TileBox className="pk-lorem-randomgen-tile">
      {last ? (
        <span className="nova-w-stack" style={{ minWidth: 0, alignItems: size === "s" ? "center" : undefined }}>
          <b className={`pk-lorem-randomgen-tile-text ${tone}`} style={{ fontSize: last.text.length > 5 ? "1.1em" : "1.5em" }}>
            {tileText(last)}
          </b>
          {size !== "s" && <span className="nova-w-small">{MODE_LABEL[last.mode]}</span>}
        </span>
      ) : (
        <>
          <span className="pk-lorem-randomgen-tile-glyph">
            <Dices size="1.45em" strokeWidth={2.1} />
          </span>
          {size !== "s" && (
            <span className="nova-w-stack" style={{ minWidth: 0 }}>
              <b className="pk-lorem-randomgen-tile-text">Zufall</b>
              <span className="nova-w-small">{MODE_LABEL[config.mode]}</span>
            </span>
          )}
        </>
      )}
    </TileBox>
  );
}

function NumberField({ label, value, onChange, keyboard }: { label: string; value: number; onChange: (value: number) => void; keyboard: (on: boolean) => void }) {
  const [draft, setDraft] = useState<string | null>(null);
  return (
    <label>
      {label}
      <input
        inputMode="numeric"
        value={draft ?? String(value)}
        onFocus={() => keyboard(true)}
        onBlur={() => {
          setDraft(null);
          keyboard(false);
        }}
        onChange={(e) => {
          const raw = e.target.value.replace(/[^\d-]/g, "");
          setDraft(raw);
          const n = Number.parseInt(raw, 10);
          if (Number.isFinite(n)) onChange(Math.max(-SAFE, Math.min(SAFE, n)));
        }}
      />
    </label>
  );
}

function GenCard({ widget, config, setConfig, keyboard, preview }: DockWidgetProps<GenConfig>) {
  const [data, setData] = useWidgetData<GenData>(widget.id, { last: null }, !preview);
  const [round, setRound] = useState(0);
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => void (timer.current && clearTimeout(timer.current)), []);
  const last = data.last?.mode === config.mode ? data.last : preview && config.mode === "number" ? SAMPLE_RESULT : null;

  const roll = () => {
    setData({ last: randomResult(config) });
    setRound((n) => n + 1);
    setCopied(false);
  };
  const copy = async () => {
    if (preview || !last) return;
    if (await copyText(last.text, keyboard)) {
      setCopied(true);
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 1600);
    }
  };
  const preset = PRESETS.find((p) => p.min === config.min && p.max === config.max)?.value ?? null;

  return (
    <div className="nova-w-card">
      <CardHead icon={Dices} title="Zufallsgenerator" />
      <Chips<GenMode>
        label="Art"
        value={config.mode}
        options={(Object.keys(MODE_LABEL) as GenMode[]).map((mode) => ({ value: mode, label: MODE_LABEL[mode] }))}
        onChange={(mode) => setConfig({ mode })}
      />
      {config.mode === "number" && (
        <>
          <div className="pk-lorem-randomgen-range">
            <NumberField label="Von" value={config.min} keyboard={keyboard} onChange={(min) => setConfig({ min })} />
            <NumberField label="Bis" value={config.max} keyboard={keyboard} onChange={(max) => setConfig({ max })} />
          </div>
          <Chips<string>
            label="Bereich"
            value={preset}
            options={PRESETS.map((p) => ({ value: p.value, label: p.label }))}
            onChange={(value) => {
              const p = PRESETS.find((x) => x.value === value);
              if (p) setConfig({ min: p.min, max: p.max });
            }}
          />
        </>
      )}
      <div
        className="pk-lorem-randomgen-result"
        data-empty={!last || undefined}
        data-long={last?.mode === "uuid" || undefined}
        data-yes={last?.mode === "yesno" && last.text === "Ja" ? true : undefined}
        data-no={last?.mode === "yesno" && last.text === "Nein" ? true : undefined}
        data-fresh={round > 0 || undefined}
        aria-live="polite"
      >
        <span key={round}>{last ? last.text : "Noch nichts gewürfelt"}</span>
      </div>
      <div className="pk-lorem-randomgen-actions">
        <Btn tone="primary" wide onClick={roll}>
          <Dices size={15} />
          {last ? "Nochmal" : "Zufall"}
        </Btn>
        <Btn round label="Kopieren" disabled={!last} onClick={() => void copy()}>
          {copied ? <Check size={15} /> : <Copy size={15} />}
        </Btn>
      </div>
    </div>
  );
}

export const randomgenWidget = defineWidget<GenConfig>({
  kind: "randomgen",
  name: "Zufallsgenerator",
  description: "Eine Zahl in deinem Bereich, eine UUID oder ein Ja/Nein – ein Klick, schon entschieden.",
  category: "work",
  icon: Dices,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: GEN_DEFAULTS,
  keywords: "zufall zufallszahl random uuid guid würfel münze ja nein entscheidung rng generator",
  cardWidth: 300,
  Tile: GenTile,
  Card: GenCard,
});
