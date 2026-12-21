import { ArrowRightLeft, Check, Copy, HandCoins, Percent, RotateCcw } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { Btn, CardHead, Chips, Stepper, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./percent-tip.css";

// ---------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------

/** "12,5", "1.250,50" and "12.5" are all numbers; anything else is nothing yet. */
function parseNumber(text: string): number | null {
  const trimmed = text.trim();
  if (!/\d/.test(trimmed)) return null;
  const clean = trimmed.includes(",") ? trimmed.replace(/\./g, "").replace(",", ".") : trimmed;
  const value = Number(clean);
  return Number.isFinite(value) ? value : null;
}

/** Only what a number is made of, and not endless. */
function cleanTyping(text: string): string {
  return text.replace(/[^0-9.,-]/g, "").slice(0, 14);
}

const plain = new Intl.NumberFormat("de-DE", { maximumFractionDigits: 2 });
const money = new Intl.NumberFormat("de-DE", { style: "currency", currency: "EUR" });

function fmt(value: number): string {
  return plain.format(Math.abs(value) < 0.005 ? 0 : value);
}

function useCopied() {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  const copy = (text: string) => {
    void navigator.clipboard?.writeText(text).then(() => {
      setCopied(true);
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 1200);
    });
  };
  return { copied, copy };
}

/** A text field for a number: it takes the keyboard while it has the focus (not in a picture). */
function NumberField({ label, unit, value, placeholder, onChange, keyboard, preview }: { label: string; unit?: string; value: string; placeholder: string; onChange: (value: string) => void; keyboard: (on: boolean) => void; preview: boolean }) {
  return (
    <label className="pk-percent-tip-field">
      {label}
      <span className="pk-percent-tip-box">
        <input
          type="text"
          inputMode="decimal"
          autoComplete="off"
          spellCheck={false}
          value={value}
          placeholder={placeholder}
          readOnly={preview}
          aria-label={label}
          onFocus={() => !preview && keyboard(true)}
          onBlur={() => !preview && keyboard(false)}
          onChange={(event) => onChange(cleanTyping(event.target.value))}
        />
        {unit && <em>{unit}</em>}
      </span>
    </label>
  );
}

// ---------------------------------------------------------------------------
// Prozentrechner
// ---------------------------------------------------------------------------

type PercentMode = "of" | "is" | "change" | "plus" | "minus";

interface PercentConfig {
  mode: PercentMode;
  a: string;
  b: string;
}

const MODES: readonly { value: PercentMode; label: string; a: string; b: string; aUnit?: string; bUnit?: string; line: string }[] = [
  { value: "of", label: "% von", a: "Prozent", b: "Grundwert", aUnit: "%", line: "Prozent vom Grundwert" },
  { value: "is", label: "Anteil", a: "Teil", b: "Gesamt", line: "Wie viel Prozent das sind" },
  { value: "change", label: "Änderung", a: "Von", b: "Auf", line: "Veränderung in Prozent" },
  { value: "plus", label: "Aufschlag", a: "Prozent", b: "Preis", aUnit: "%", line: "Preis mit Aufschlag" },
  { value: "minus", label: "Rabatt", a: "Prozent", b: "Preis", aUnit: "%", line: "Preis nach Abzug" },
];

const PERCENT_SAMPLE: PercentConfig = { mode: "of", a: "15", b: "240" };

interface PercentResult {
  /** The big text. */
  text: string;
  /** What it means, one line. */
  note: string;
  /** What is copied. */
  copy: string;
  /** A few characters for the small tile. */
  short: string;
}

function calculate(mode: PercentMode, aText: string, bText: string): PercentResult | null {
  const a = parseNumber(aText);
  const b = parseNumber(bText);
  if (a === null || b === null) return null;
  switch (mode) {
    case "of": {
      const value = (a * b) / 100;
      return { text: fmt(value), note: `${fmt(a)} % von ${fmt(b)}`, copy: fmt(value), short: fmt(value) };
    }
    case "is": {
      if (b === 0) return null;
      const value = (a / b) * 100;
      return { text: `${fmt(value)} %`, note: `${fmt(a)} von ${fmt(b)}`, copy: `${fmt(value)} %`, short: `${fmt(value)} %` };
    }
    case "change": {
      if (a === 0) return null;
      const value = ((b - a) / Math.abs(a)) * 100;
      const text = `${value > 0.005 ? "+" : ""}${fmt(value)} %`;
      return { text, note: `von ${fmt(a)} auf ${fmt(b)}`, copy: text, short: text };
    }
    case "plus":
    case "minus": {
      const sign = mode === "plus" ? 1 : -1;
      const delta = (b * a) / 100;
      const value = b + sign * delta;
      return { text: fmt(value), note: `${fmt(b)} ${sign > 0 ? "+" : "−"} ${fmt(a)} % (${sign > 0 ? "+" : "−"}${fmt(delta)})`, copy: fmt(value), short: fmt(value) };
    }
  }
}

/** The settings as shown: a picture falls back to a sample when nothing is entered. */
function shownPercent(config: PercentConfig, preview: boolean): PercentConfig {
  const mode = MODES.some((m) => m.value === config.mode) ? config.mode : "of";
  const a = typeof config.a === "string" ? config.a : "";
  const b = typeof config.b === "string" ? config.b : "";
  return preview && !a && !b ? { ...PERCENT_SAMPLE, mode } : { mode, a, b };
}

function PercentTile({ config, size, preview }: DockWidgetProps<PercentConfig>) {
  const shown = shownPercent(config, preview);
  const result = calculate(shown.mode, shown.a, shown.b);
  const mode = MODES.find((m) => m.value === shown.mode) ?? MODES[0]!;
  return (
    <TileBox className="pk-percent-tip-tile" style={{ "--pk-hue": "#a78bfa" } as CSSProperties}>
      <span className="pk-percent-tip-glyph" aria-hidden>
        <Percent size="1.2em" strokeWidth={2.6} />
      </span>
      {size !== "s" ? (
        <span className="nova-w-stack">
          <b className="nova-w-big">{result ? result.text : "Prozent"}</b>
          <span className="nova-w-small">{result ? result.note : mode.line}</span>
        </span>
      ) : (
        <span className="pk-percent-tip-short">{result ? result.short : "Rechnen"}</span>
      )}
    </TileBox>
  );
}

function PercentCard({ config, setConfig, preview, keyboard }: DockWidgetProps<PercentConfig>) {
  const shown = shownPercent(config, preview);
  const mode = MODES.find((m) => m.value === shown.mode) ?? MODES[0]!;
  const result = calculate(shown.mode, shown.a, shown.b);
  const { copied, copy } = useCopied();
  useEffect(() => () => keyboard(false), [keyboard]);
  const typed = shown.a !== "" || shown.b !== "";
  return (
    <div className="nova-w-card pk-percent-tip-card">
      <CardHead icon={Percent} title="Prozentrechner" />
      <Chips label="Was willst du wissen?" value={shown.mode} options={MODES.map((m) => ({ value: m.value, label: m.label }))} onChange={(value) => setConfig({ mode: value })} />
      <div className="pk-percent-tip-hero" data-idle={result ? undefined : true} aria-live="polite">
        <small>{mode.line}</small>
        <b>{result ? result.text : "–"}</b>
        <span>{result ? result.note : "Gib beide Zahlen ein."}</span>
        {result && (
          <span className="pk-percent-tip-copy">
            <Btn tone="ghost" round label="Ergebnis kopieren" onClick={() => copy(result.copy)}>
              {copied ? <Check size={13} /> : <Copy size={13} />}
            </Btn>
          </span>
        )}
      </div>
      <div className="pk-percent-tip-fields">
        <NumberField label={mode.a} unit={mode.aUnit} value={shown.a} placeholder="0" onChange={(a) => setConfig({ a })} keyboard={keyboard} preview={preview} />
        <button type="button" className="pk-percent-tip-swap" aria-label="Zahlen tauschen" title="Zahlen tauschen" onClick={() => setConfig({ a: shown.b, b: shown.a })}>
          <ArrowRightLeft size={14} />
        </button>
        <NumberField label={mode.b} unit={mode.bUnit} value={shown.b} placeholder="0" onChange={(b) => setConfig({ b })} keyboard={keyboard} preview={preview} />
      </div>
      <div className="pk-percent-tip-actions">
        <Btn wide label="Zurücksetzen" disabled={!typed} onClick={() => setConfig({ a: "", b: "" })}>
          <RotateCcw size={13} /> Leeren
        </Btn>
      </div>
      <p className="pk-percent-tip-note">Komma oder Punkt, beides geht.</p>
    </div>
  );
}

export const percentWidget = defineWidget<PercentConfig>({
  kind: "percent",
  name: "Prozentrechner",
  description: "Prozent von, Anteil, Änderung, Aufschlag und Rabatt – zwei Zahlen rein, Ergebnis sofort.",
  category: "work",
  icon: Percent,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { mode: "of", a: "", b: "" },
  keywords: "prozent prozentrechnen rechner rabatt aufschlag mehrwertsteuer mwst steuer anteil änderung zuwachs sale angebot preis",
  cardWidth: 300,
  Tile: PercentTile,
  Card: PercentCard,
});

// ---------------------------------------------------------------------------
// Trinkgeld & Teilen
// ---------------------------------------------------------------------------

interface TipConfig {
  bill: string;
  /** Percent of the bill. */
  tip: number;
  people: number;
  /** Every person pays a whole euro. */
  roundUp: boolean;
}

const TIP_PRESETS = [0, 5, 10, 15, 20] as const;
const TIP_SAMPLE_BILL = "48,50";

interface TipResult {
  bill: number;
  tip: number;
  total: number;
  each: number;
  people: number;
}

function splitBill(billText: string, tipPercent: number, people: number, roundUp: boolean): TipResult | null {
  const bill = parseNumber(billText);
  if (bill === null || bill < 0) return null;
  const count = Math.max(1, Math.round(people));
  // Work in cents so nothing drifts.
  const cents = Math.round(bill * 100);
  const wanted = cents + Math.round((cents * tipPercent) / 100);
  let each = Math.ceil(wanted / count - 1e-9);
  if (roundUp) each = Math.ceil(each / 100 - 1e-9) * 100;
  // Everyone pays the same: the table's total is what they pay together.
  const total = each * count;
  return { bill: cents / 100, tip: (total - cents) / 100, total: total / 100, each: each / 100, people: count };
}

function shownTip(config: TipConfig, preview: boolean) {
  const tip = typeof config.tip === "number" && Number.isFinite(config.tip) ? Math.min(100, Math.max(0, config.tip)) : 10;
  const people = typeof config.people === "number" && Number.isFinite(config.people) ? Math.min(30, Math.max(1, Math.round(config.people))) : 2;
  const stored = typeof config.bill === "string" ? config.bill : "";
  const bill = preview && !stored ? TIP_SAMPLE_BILL : stored;
  return { bill, tip, people: preview && !stored ? Math.max(people, 3) : people, roundUp: config.roundUp === true };
}

function TipTile({ config, size, preview }: DockWidgetProps<TipConfig>) {
  const shown = shownTip(config, preview);
  const result = splitBill(shown.bill, shown.tip, shown.people, shown.roundUp);
  return (
    <TileBox className="pk-percent-tip-tile" style={{ "--pk-hue": "#fbbf24" } as CSSProperties}>
      <span className="pk-percent-tip-glyph" aria-hidden>
        <HandCoins size="1.2em" strokeWidth={2.4} />
      </span>
      {size !== "s" ? (
        <span className="nova-w-stack">
          <b className="nova-w-big">{result ? money.format(result.each) : "Trinkgeld"}</b>
          <span className="nova-w-small">{result ? `pro Person · ${shown.people} ${shown.people === 1 ? "Person" : "Leute"}` : "Rechnung teilen"}</span>
        </span>
      ) : (
        <span className="pk-percent-tip-short">{result ? money.format(result.each) : "Teilen"}</span>
      )}
    </TileBox>
  );
}

function TipCard({ config, setConfig, preview, keyboard }: DockWidgetProps<TipConfig>) {
  const shown = shownTip(config, preview);
  const result = splitBill(shown.bill, shown.tip, shown.people, shown.roundUp);
  const { copied, copy } = useCopied();
  useEffect(() => () => keyboard(false), [keyboard]);
  return (
    <div className="nova-w-card pk-percent-tip-card">
      <CardHead icon={HandCoins} title="Trinkgeld & Teilen" />
      <div className="pk-percent-tip-hero" data-idle={result ? undefined : true} aria-live="polite">
        <small>{shown.people === 1 ? "Du zahlst" : "Pro Person"}</small>
        <b>{result ? money.format(result.each) : "–"}</b>
        <span>{result ? `${money.format(result.total)} insgesamt, davon ${money.format(result.tip)} Trinkgeld` : "Gib die Rechnung ein."}</span>
        {result && (
          <span className="pk-percent-tip-copy">
            <Btn tone="ghost" round label="Betrag pro Person kopieren" onClick={() => copy(money.format(result.each))}>
              {copied ? <Check size={13} /> : <Copy size={13} />}
            </Btn>
          </span>
        )}
      </div>
      <div className="pk-percent-tip-fields" data-single>
        <NumberField label="Rechnung" unit="€" value={shown.bill} placeholder="0,00" onChange={(bill) => setConfig({ bill })} keyboard={keyboard} preview={preview} />
      </div>
      <Chips label="Trinkgeld in Prozent" value={TIP_PRESETS.find((p) => p === shown.tip) ?? null} options={TIP_PRESETS.map((p) => ({ value: p, label: `${p} %` }))} onChange={(tip) => setConfig({ tip })} />
      <Stepper label="Trinkgeld" value={shown.tip} min={0} max={50} onChange={(tip) => setConfig({ tip })} format={(v) => `${v} %`} />
      <Stepper label="Personen" value={shown.people} min={1} max={30} onChange={(people) => setConfig({ people })} />
      <Chips label="Aufrunden" value={shown.roundUp ? 1 : 0} options={[{ value: 0, label: "Cent genau" }, { value: 1, label: "Auf volle Euro" }]} onChange={(value) => setConfig({ roundUp: value === 1 })} />
      {result && (
        <ul className="pk-percent-tip-rows">
          <li>
            Rechnung <b>{money.format(result.bill)}</b>
          </li>
          <li>
            Trinkgeld <b>{money.format(result.tip)}</b>
          </li>
          <li>
            Gesamt <b>{money.format(result.total)}</b>
          </li>
        </ul>
      )}
      <p className="pk-percent-tip-note">Es wird so gerundet, dass alle gleich viel zahlen.</p>
    </div>
  );
}

export const tipWidget = defineWidget<TipConfig>({
  kind: "tip",
  name: "Trinkgeld & Teilen",
  description: "Rechnung eingeben, Trinkgeld wählen, durch alle teilen – du siehst sofort, was jeder zahlt.",
  category: "work",
  icon: HandCoins,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { bill: "", tip: 10, people: 2, roundUp: false },
  keywords: "trinkgeld tip rechnung teilen aufteilen restaurant essen kellner bedienung personen split zahlen",
  cardWidth: 300,
  Tile: TipTile,
  Card: TipCard,
});
