import { ArrowLeftRight, Blend, Check, Contrast, Copy, Shuffle, Sparkles, X } from "lucide-react";
import { type CSSProperties, useEffect, useState } from "react";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { copyText } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./gradient-contrast.css";

// ---------------------------------------------------------------------------
// Colour helpers
// ---------------------------------------------------------------------------

/** "#abc", "abc", "#aabbcc" -> "#aabbcc"; anything else: null. */
function normalHex(input: unknown): string | null {
  if (typeof input !== "string") return null;
  const raw = input.trim().replace(/^#/, "").toLowerCase();
  if (/^[0-9a-f]{3}$/.test(raw)) return `#${raw.charAt(0)}${raw.charAt(0)}${raw.charAt(1)}${raw.charAt(1)}${raw.charAt(2)}${raw.charAt(2)}`;
  if (/^[0-9a-f]{6}$/.test(raw)) return `#${raw}`;
  return null;
}

function rgbOf(hex: string): [number, number, number] {
  const n = Number.parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function hexOf(r: number, g: number, b: number): string {
  const part = (v: number) => Math.min(255, Math.max(0, Math.round(v))).toString(16).padStart(2, "0");
  return `#${part(r)}${part(g)}${part(b)}`;
}

function luminance(hex: string): number {
  const [r, g, b] = rgbOf(hex).map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** WCAG contrast ratio, 1 to 21. */
function contrastRatio(a: string, b: string): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

function mix(from: string, to: string, t: number): string {
  const [r1, g1, b1] = rgbOf(from);
  const [r2, g2, b2] = rgbOf(to);
  return hexOf(r1 + (r2 - r1) * t, g1 + (g2 - g1) * t, b1 + (b2 - b1) * t);
}

/** The text colour closest to `fg` that reaches `target` on `bg` (toward white or black). */
function betterText(fg: string, bg: string, target: number): string | null {
  const extremes = ["#ffffff", "#000000"].sort((x, y) => contrastRatio(y, bg) - contrastRatio(x, bg));
  for (const extreme of extremes) {
    if (contrastRatio(extreme, bg) < target) continue;
    for (let step = 1; step <= 50; step++) {
      const candidate = mix(fg, extreme, step / 50);
      if (contrastRatio(candidate, bg) >= target) return candidate;
    }
  }
  return null;
}

const ratioText = (ratio: number) => ratio.toFixed(2).replace(".", ",");

function randomHex(): string {
  return hexOf(Math.random() * 256, Math.random() * 256, Math.random() * 256);
}

/** A colour field: a swatch that opens the system picker, and a hex text. */
function ColorField({ label, value, onChange, keyboard, hold }: { label: string; value: string; onChange: (hex: string) => void; keyboard: (on: boolean) => void; hold?: (on: boolean) => void }) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const bad = normalHex(draft) === null;
  useEffect(() => () => keyboard(false), [keyboard]);
  return (
    <div className="pk-gradient-contrast-field">
      <span className="pk-gradient-contrast-caption">{label}</span>
      <div className="pk-gradient-contrast-input" data-bad={bad || undefined}>
        <span className="pk-gradient-contrast-pick" style={{ background: value }}>
          <input type="color" value={value} aria-label={`${label}: Farbe wählen`} onPointerDown={() => hold?.(true)} onBlur={() => hold?.(false)} onChange={(event) => onChange(event.target.value.toLowerCase())} />
        </span>
        <input
          value={draft}
          maxLength={7}
          spellCheck={false}
          aria-label={`${label} als Hex-Code`}
          onPointerDown={() => keyboard(true)}
          onFocus={() => keyboard(true)}
          onBlur={() => {
            keyboard(false);
            setDraft(value);
          }}
          onChange={(event) => {
            setDraft(event.target.value);
            const hex = normalHex(event.target.value);
            if (hex) onChange(hex);
          }}
        />
      </div>
    </div>
  );
}

function useCopied() {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1400);
    return () => clearTimeout(timer);
  }, [copied]);
  return [
    copied,
    async (text: string, keyboard: (on: boolean) => void) => {
      if (await copyText(text, keyboard)) setCopied(true);
    },
  ] as const;
}

// ---------------------------------------------------------------------------
// Farbverlauf
// ---------------------------------------------------------------------------

type GradientType = "linear" | "radial" | "conic";

interface GradientConfig {
  a: string;
  b: string;
  angle: number;
  type: GradientType;
}

const GRADIENT_TYPES: readonly { value: GradientType; label: string }[] = [
  { value: "linear", label: "Linear" },
  { value: "radial", label: "Radial" },
  { value: "conic", label: "Konisch" },
];

const PRESETS: readonly (readonly [string, string])[] = [
  ["#8b5cf6", "#22d3ee"],
  ["#f97316", "#ec4899"],
  ["#22c55e", "#0ea5e9"],
  ["#fbbf24", "#ef4444"],
  ["#6366f1", "#0f172a"],
  ["#f0abfc", "#67e8f9"],
];

function readGradient(config: Partial<GradientConfig>): GradientConfig {
  const angle = typeof config.angle === "number" && Number.isFinite(config.angle) ? Math.round(((config.angle % 360) + 360) % 360) : 135;
  const type: GradientType = config.type === "radial" || config.type === "conic" ? config.type : "linear";
  return { a: normalHex(config.a) ?? "#8b5cf6", b: normalHex(config.b) ?? "#22d3ee", angle, type };
}

function gradientValue({ a, b, angle, type }: GradientConfig): string {
  if (type === "radial") return `radial-gradient(circle, ${a}, ${b})`;
  if (type === "conic") return `conic-gradient(from ${angle}deg, ${a}, ${b}, ${a})`;
  return `linear-gradient(${angle}deg, ${a}, ${b})`;
}

function GradientTile({ config, size }: DockWidgetProps<GradientConfig>) {
  const g = readGradient(config);
  return (
    <TileBox>
      <span className="pk-gradient-contrast-swatch" style={{ background: gradientValue(g) }}>
        <Blend size="1.2em" strokeWidth={2.2} />
      </span>
      {size !== "s" && (
        <span className="pk-gradient-contrast-tile-text">
          <b>{g.a}</b>
          <b>{g.b}</b>
          {size === "l" && <span>{g.type === "linear" ? `Linear · ${g.angle}°` : g.type === "radial" ? "Radial" : `Konisch · ${g.angle}°`}</span>}
        </span>
      )}
    </TileBox>
  );
}

function GradientCard({ config, setConfig, keyboard, hold }: DockWidgetProps<GradientConfig>) {
  const g = readGradient(config);
  const value = gradientValue(g);
  const css = `background: ${value};`;
  const [copied, copy] = useCopied();
  return (
    <div className="nova-w-card pk-gradient-contrast-card">
      <CardHead icon={Blend} title="Farbverlauf" />
      <div className="pk-gradient-contrast-stage" style={{ background: value }} aria-label="Vorschau des Farbverlaufs" role="img" />
      <div className="pk-gradient-contrast-fields">
        <ColorField label="Farbe 1" value={g.a} onChange={(a) => setConfig({ a })} keyboard={keyboard} hold={hold} />
        <button type="button" className="pk-gradient-contrast-swap" aria-label="Farben tauschen" title="Farben tauschen" onClick={() => setConfig({ a: g.b, b: g.a })}>
          <ArrowLeftRight size={15} />
        </button>
        <ColorField label="Farbe 2" value={g.b} onChange={(b) => setConfig({ b })} keyboard={keyboard} hold={hold} />
      </div>
      <Chips label="Art" value={g.type} options={GRADIENT_TYPES} onChange={(type) => setConfig({ type })} />
      {g.type !== "radial" && (
        <label className="pk-gradient-contrast-range">
          Winkel
          <input type="range" min={0} max={360} step={5} value={g.angle} style={{ "--fill": `${(g.angle / 360) * 100}%` } as CSSProperties} aria-label="Winkel" onChange={(event) => setConfig({ angle: Number(event.target.value) })} />
          <b>{g.angle}°</b>
        </label>
      )}
      <div className="pk-gradient-contrast-presets" role="group" aria-label="Vorlagen">
        {PRESETS.map(([a, b]) => (
          <button key={a + b} type="button" aria-label={`Vorlage ${a} nach ${b}`} style={{ background: `linear-gradient(135deg, ${a}, ${b})` }} onClick={() => setConfig({ a, b })} />
        ))}
      </div>
      <div className="pk-gradient-contrast-code">
        <code>{css}</code>
      </div>
      <div className="pk-gradient-contrast-actions">
        <Btn tone="primary" onClick={() => void copy(css, keyboard)}>
          {copied ? <Check size={14} /> : <Copy size={14} />}
          {copied ? "Kopiert" : "CSS kopieren"}
        </Btn>
        <Btn label="Zwei zufällige Farben" onClick={() => setConfig({ a: randomHex(), b: randomHex() })}>
          <Shuffle size={14} />
          Zufall
        </Btn>
      </div>
    </div>
  );
}

export const gradientWidget = defineWidget<GradientConfig>({
  kind: "gradient",
  name: "Farbverlauf",
  description: "Zwei Farben mischen und den fertigen CSS-Code mit einem Klick kopieren.",
  category: "creative",
  icon: Blend,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { a: "#8b5cf6", b: "#22d3ee", angle: 135, type: "linear" },
  keywords: "gradient farbverlauf verlauf css farben mischen linear radial konisch design hintergrund",
  cardWidth: 330,
  Tile: GradientTile,
  Card: GradientCard,
});

// ---------------------------------------------------------------------------
// Kontrast-Prüfer
// ---------------------------------------------------------------------------

interface ContrastConfig {
  fg: string;
  bg: string;
}

function readContrast(config: Partial<ContrastConfig>): ContrastConfig {
  return { fg: normalHex(config.fg) ?? "#ffffff", bg: normalHex(config.bg) ?? "#6d28d9" };
}

type Tone = "good" | "mid" | "bad";

function verdict(ratio: number): { label: string; tone: Tone } {
  if (ratio >= 7) return { label: "AAA", tone: "good" };
  if (ratio >= 4.5) return { label: "AA", tone: "good" };
  if (ratio >= 3) return { label: "Nur große Schrift", tone: "mid" };
  return { label: "Zu schwach", tone: "bad" };
}

const CHECKS: readonly { label: string; need: number }[] = [
  { label: "AA Text", need: 4.5 },
  { label: "AA große Schrift", need: 3 },
  { label: "AAA Text", need: 7 },
  { label: "AAA große Schrift", need: 4.5 },
  { label: "Bedienelemente", need: 3 },
];

function ContrastTile({ config, size }: DockWidgetProps<ContrastConfig>) {
  const { fg, bg } = readContrast(config);
  const ratio = contrastRatio(fg, bg);
  const v = verdict(ratio);
  return (
    <TileBox>
      <span className="pk-gradient-contrast-swatch" style={{ background: bg, color: fg }}>
        <span className="pk-gradient-contrast-aa">Aa</span>
        {size === "s" && <i className="pk-gradient-contrast-dot" data-tone={v.tone} />}
      </span>
      {size !== "s" && (
        <span className="pk-gradient-contrast-tile-text">
          <b>{ratioText(ratio)} : 1</b>
          <span data-tone={v.tone}>{v.label}</span>
        </span>
      )}
    </TileBox>
  );
}

function ContrastCard({ config, setConfig, keyboard, hold }: DockWidgetProps<ContrastConfig>) {
  const { fg, bg } = readContrast(config);
  const ratio = contrastRatio(fg, bg);
  const v = verdict(ratio);
  const fix = ratio < 4.5 ? betterText(fg, bg, 4.5) : null;
  return (
    <div className="nova-w-card pk-gradient-contrast-card">
      <CardHead icon={Contrast} title="Kontrast-Prüfer" />
      <div className="pk-gradient-contrast-stage" style={{ background: bg, color: fg }}>
        <span className="pk-gradient-contrast-stage-text">
          <b>Aa Beispiel</b>
          <span>So liest sich dein Text auf diesem Hintergrund.</span>
          <small>Kleine Schrift, 11 px</small>
        </span>
      </div>
      <div className="pk-gradient-contrast-ratio">
        <b>{ratioText(ratio)} : 1</b>
        <span data-tone={v.tone}>{v.label}</span>
      </div>
      <div className="pk-gradient-contrast-fields">
        <ColorField label="Text" value={fg} onChange={(next) => setConfig({ fg: next })} keyboard={keyboard} hold={hold} />
        <button type="button" className="pk-gradient-contrast-swap" aria-label="Farben tauschen" title="Farben tauschen" onClick={() => setConfig({ fg: bg, bg: fg })}>
          <ArrowLeftRight size={15} />
        </button>
        <ColorField label="Hintergrund" value={bg} onChange={(next) => setConfig({ bg: next })} keyboard={keyboard} hold={hold} />
      </div>
      <ul className="pk-gradient-contrast-checks">
        {CHECKS.map((check) => {
          const pass = ratio >= check.need;
          return (
            <li key={check.label} data-pass={pass || undefined}>
              <span>{check.label}</span>
              {pass ? <Check size={14} strokeWidth={3} aria-label="bestanden" /> : <X size={14} strokeWidth={3} aria-label="nicht bestanden" />}
            </li>
          );
        })}
      </ul>
      {fix ? (
        <Btn wide label="Textfarbe anpassen" onClick={() => setConfig({ fg: fix })}>
          <Sparkles size={14} />
          Besser lesbar: {fix}
        </Btn>
      ) : ratio < 4.5 ? (
        <p className="pk-gradient-contrast-hint">Mit dieser Hintergrundfarbe wird es als Text kaum lesbar. Probier einen helleren oder dunkleren Hintergrund.</p>
      ) : null}
    </div>
  );
}

export const contrastWidget = defineWidget<ContrastConfig>({
  kind: "contrast",
  name: "Kontrast-Prüfer",
  description: "Prüft, ob Text auf einem Hintergrund gut lesbar ist (WCAG), und schlägt eine bessere Farbe vor.",
  category: "creative",
  icon: Contrast,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { fg: "#ffffff", bg: "#6d28d9" },
  keywords: "kontrast wcag barrierefrei lesbar farben text hintergrund accessibility aa aaa design prüfen",
  cardWidth: 330,
  Tile: ContrastTile,
  Card: ContrastCard,
});
