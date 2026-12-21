import { Cake, Scale } from "lucide-react";
import { useEffect, useState, type CSSProperties } from "react";
import { CardHead, Ring, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./bmi-agecalc.css";

// BMI-Rechner and Alter-Rechner: two small calculators that keep only their own numbers.
// Nothing native, nothing that runs on a timer except the age's once-a-minute day check.

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
const num = (value: unknown, fallback: number) => (typeof value === "number" && Number.isFinite(value) ? value : fallback);
const fixed = (value: number, digits: number) => value.toLocaleString("de-DE", { minimumFractionDigits: digits, maximumFractionDigits: digits });

// ===========================================================================
// BMI-Rechner
// ===========================================================================

export interface BmiConfig {
  height: number;
  weight: number;
}

const BMI_DEFAULTS: BmiConfig = { height: 175, weight: 70 };

interface BmiBand {
  label: string;
  /** Upper edge (exclusive). */
  below: number;
  color: string;
}

const BMI_BANDS: readonly BmiBand[] = [
  { label: "Untergewicht", below: 18.5, color: "#60a5fa" },
  { label: "Normalgewicht", below: 25, color: "#4ade80" },
  { label: "Übergewicht", below: 30, color: "#fbbf24" },
  { label: "Adipositas", below: Infinity, color: "#f87171" },
];
const SCALE_MIN = 15;
const SCALE_MAX = 40;

export function bmiOf(heightCm: number, weightKg: number): number {
  const meters = heightCm / 100;
  return meters > 0 ? weightKg / (meters * meters) : 0;
}

export function bmiBand(bmi: number): BmiBand {
  return BMI_BANDS.find((band) => bmi < band.below) ?? BMI_BANDS[BMI_BANDS.length - 1]!;
}

function bmiState(config: Partial<BmiConfig>) {
  const height = clamp(Math.round(num(config.height, BMI_DEFAULTS.height)), 120, 220);
  const weight = clamp(Math.round(num(config.weight, BMI_DEFAULTS.weight) * 2) / 2, 30, 200);
  const bmi = bmiOf(height, weight);
  const band = bmiBand(bmi);
  const meters = height / 100;
  return { height, weight, bmi, band, low: 18.5 * meters * meters, high: 24.9 * meters * meters };
}

function BmiTile({ config, size }: DockWidgetProps<BmiConfig>) {
  const { bmi, band, low, high } = bmiState(config);
  const value = clamp((bmi - SCALE_MIN) / (SCALE_MAX - SCALE_MIN), 0, 1);
  return (
    <TileBox style={{ "--tone": band.color } as CSSProperties}>
      <Ring value={value} color={band.color} size={size === "s" ? 3.05 : 2.9} width={3.4}>
        <b className="pk-bmi-agecalc-num">{fixed(bmi, 1)}</b>
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{band.label}</b>
          <span className="nova-w-small">{size === "l" ? `Ziel ${Math.ceil(low)}–${Math.floor(high)} kg` : "BMI"}</span>
        </span>
      )}
    </TileBox>
  );
}

function BmiSlider({ label, value, min, max, step, unit, onChange }: { label: string; value: number; min: number; max: number; step: number; unit: string; onChange: (value: number) => void }) {
  return (
    <label className="pk-bmi-agecalc-slider">
      <span>{label}</span>
      <b>
        {fixed(value, step < 1 ? 1 : 0)} {unit}
      </b>
      <input type="range" min={min} max={max} step={step} value={value} aria-label={label} style={{ "--fill": `${((value - min) / (max - min)) * 100}%` } as CSSProperties} onChange={(event) => onChange(Number(event.target.value))} />
    </label>
  );
}

function BmiCard({ config, setConfig }: DockWidgetProps<BmiConfig>) {
  const { height, weight, bmi, band, low, high } = bmiState(config);
  const position = clamp((bmi - SCALE_MIN) / (SCALE_MAX - SCALE_MIN), 0, 1) * 100;
  const widths = [18.5 - SCALE_MIN, 25 - 18.5, 30 - 25, SCALE_MAX - 30];
  const diff = weight < low ? low - weight : weight > high ? weight - high : 0;
  return (
    <div className="nova-w-card" style={{ "--tone": band.color } as CSSProperties}>
      <CardHead icon={Scale} title="BMI-Rechner" />
      <div className="pk-bmi-agecalc-hero">
        <span className="pk-bmi-agecalc-kicker">Dein BMI</span>
        <b>{fixed(bmi, 1)}</b>
        <span className="pk-bmi-agecalc-pill">{band.label}</span>
      </div>
      <div className="pk-bmi-agecalc-scale" aria-hidden>
        <span className="pk-bmi-agecalc-track">
          {BMI_BANDS.map((b, i) => (
            <i key={b.label} style={{ "--c": b.color, flex: widths[i] ?? 1 } as CSSProperties} />
          ))}
          <span className="pk-bmi-agecalc-mark" style={{ left: `${position}%` }} />
        </span>
        <span className="pk-bmi-agecalc-ends">
          <span>{SCALE_MIN}</span>
          <span>18,5</span>
          <span>25</span>
          <span>30</span>
          <span>{SCALE_MAX}</span>
        </span>
      </div>
      <BmiSlider label="Größe" value={height} min={120} max={220} step={1} unit="cm" onChange={(next) => setConfig({ height: next })} />
      <BmiSlider label="Gewicht" value={weight} min={30} max={200} step={0.5} unit="kg" onChange={(next) => setConfig({ weight: next })} />
      <p className="nova-w-foot">
        Normalgewicht bei {height} cm: {fixed(low, 1)}–{fixed(high, 1)} kg.
        {diff === 0 ? " Du liegst im Normalbereich." : weight < low ? ` Bis dahin fehlen ${fixed(diff, 1)} kg.` : ` Das sind ${fixed(diff, 1)} kg darüber.`}
      </p>
      <p className="nova-w-foot">Nur ein grober Richtwert für Erwachsene – Muskeln, Alter und Körperbau zählen nicht mit.</p>
    </div>
  );
}

export const bmiWidget = defineWidget<BmiConfig>({
  kind: "bmi",
  name: "BMI-Rechner",
  description: "Größe und Gewicht einstellen, dein BMI und der Normalbereich stehen sofort da.",
  category: "well",
  icon: Scale,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: BMI_DEFAULTS,
  keywords: "bmi body mass index gewicht größe körper abnehmen übergewicht normalgewicht kilo kg cm gesundheit rechner",
  cardWidth: 300,
  Tile: BmiTile,
  Card: BmiCard,
});

// ===========================================================================
// Alter-Rechner
// ===========================================================================

export interface AgeConfig {
  /** "YYYY-MM-DD", or "" while none is set. */
  birth: string;
}

const AGE_DEFAULTS: AgeConfig = { birth: "" };
const SAMPLE_BIRTH = "1994-03-14";
const MONTHS = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const WEEKDAYS = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];
const DAY_MS = 86_400_000;

export function parseBirth(text: unknown): { y: number; m: number; d: number } | null {
  if (typeof text !== "string") return null;
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (!match) return null;
  const y = Number(match[1]);
  const m = Number(match[2]);
  const d = Number(match[3]);
  const check = new Date(Date.UTC(y, m - 1, d));
  if (y < 1850 || check.getUTCFullYear() !== y || check.getUTCMonth() !== m - 1 || check.getUTCDate() !== d) return null;
  return { y, m, d };
}

export interface AgeInfo {
  years: number;
  months: number;
  days: number;
  totalDays: number;
  /** Days until the next birthday (0 = today). */
  until: number;
  /** The age the next birthday brings (today's, on the day itself). */
  turns: number;
  nextWeekday: string;
  nextDate: string;
  born: string;
  bornWeekday: string;
}

/** Age on `at` (local calendar day); null before the birth. */
export function ageOn(birth: { y: number; m: number; d: number }, at: Date): AgeInfo | null {
  const ny = at.getFullYear();
  const nm = at.getMonth() + 1;
  const nd = at.getDate();
  const today = Date.UTC(ny, nm - 1, nd);
  const born = Date.UTC(birth.y, birth.m - 1, birth.d);
  if (today < born) return null;
  let years = ny - birth.y;
  let months = nm - birth.m;
  let days = nd - birth.d;
  if (days < 0) {
    months -= 1;
    days += new Date(ny, nm - 1, 0).getDate();
  }
  if (months < 0) {
    years -= 1;
    months += 12;
  }
  // A 29 February falls on 1 March in years without one (Date.UTC rolls over by itself).
  let next = Date.UTC(ny, birth.m - 1, birth.d);
  let turns = ny - birth.y;
  if (next < today) {
    next = Date.UTC(ny + 1, birth.m - 1, birth.d);
    turns += 1;
  }
  const nextDay = new Date(next);
  const bornDay = new Date(born);
  return {
    years,
    months,
    days,
    totalDays: Math.round((today - born) / DAY_MS),
    until: Math.round((next - today) / DAY_MS),
    turns,
    nextWeekday: WEEKDAYS[nextDay.getUTCDay()] ?? "",
    nextDate: `${nextDay.getUTCDate()}. ${MONTHS[nextDay.getUTCMonth()] ?? ""}`,
    born: `${bornDay.getUTCDate()}. ${MONTHS[bornDay.getUTCMonth()] ?? ""} ${bornDay.getUTCFullYear()}`,
    bornWeekday: WEEKDAYS[bornDay.getUTCDay()] ?? "",
  };
}

const plural = (n: number, one: string, many: string) => `${n.toLocaleString("de-DE")} ${n === 1 ? one : many}`;
const untilWords = (days: number) => (days === 0 ? "Heute ist es so weit!" : days === 1 ? "Morgen ist es so weit" : `Noch ${plural(days, "Tag", "Tage")}`);

function useAge(config: Partial<AgeConfig>, preview: boolean) {
  // The day only changes at midnight, so a check a minute is plenty.
  const now = useNow(60_000, !preview);
  const text = preview && !parseBirth(config.birth) ? SAMPLE_BIRTH : config.birth;
  const birth = parseBirth(text);
  return { birth, age: birth ? ageOn(birth, new Date(now)) : null };
}

function AgeTile({ config, size, preview }: DockWidgetProps<AgeConfig>) {
  const { birth, age } = useAge(config, preview);
  const today = age?.until === 0;
  return (
    <TileBox>
      <span className="pk-bmi-agecalc-glyph" aria-hidden={age === null}>
        <Cake size="1.35em" />
        {age && size === "s" && <i>{today ? "!" : age.until > 99 ? "99+" : age.until}</i>}
      </span>
      {size === "s" ? (
        age && <span className="pk-bmi-agecalc-num">{age.years}</span>
      ) : (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{age ? plural(age.years, "Jahr", "Jahre") : "Alter"}</b>
          <span className="nova-w-small">{age ? (today ? "Heute Geburtstag!" : size === "l" ? `${untilWords(age.until)} · ${plural(age.totalDays, "Tag", "Tage")} alt` : untilWords(age.until)) : birth ? "noch nicht geboren" : "Geburtstag eintragen"}</span>
        </span>
      )}
    </TileBox>
  );
}

function AgeCard({ config, setConfig, keyboard, preview }: DockWidgetProps<AgeConfig>) {
  const { birth, age } = useAge(config, preview);
  const [touched, setTouched] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const raw = typeof config.birth === "string" ? config.birth : "";
  const maxDate = new Date().toISOString().slice(0, 10);
  const wrong = touched && raw !== "" && (!birth || age === null);
  return (
    <div className="nova-w-card">
      <CardHead icon={Cake} title="Alter-Rechner" />
      <label className="pk-bmi-agecalc-date">
        <span>Geboren am</span>
        <input type="date" value={preview && !birth ? SAMPLE_BIRTH : raw} min="1850-01-01" max={maxDate} aria-invalid={wrong || undefined} onPointerDown={takeKeys} onFocus={takeKeys} onBlur={() => keyboard(false)} onChange={(event) => { setTouched(true); setConfig({ birth: event.target.value }); }} />
      </label>
      {age ? (
        <>
          <div className="pk-bmi-agecalc-hero">
            <span className="pk-bmi-agecalc-kicker">Du bist</span>
            <b>{plural(age.years, "Jahr", "Jahre")}</b>
            <span>
              {age.months} {age.months === 1 ? "Monat" : "Monate"} und {plural(age.days, "Tag", "Tage")}
            </span>
          </div>
          <ul className="pk-bmi-agecalc-facts">
            <li data-wide>
              <span>Nächster Geburtstag</span>
              <b>
                {age.until === 0 ? `Heute – du wirst ${age.turns}!` : `${age.nextWeekday}, ${age.nextDate} · wird ${age.turns}`}
              </b>
              {age.until > 0 && <span style={{ textTransform: "none", letterSpacing: 0 }}>{untilWords(age.until)}</span>}
            </li>
            <li>
              <span>Tage alt</span>
              <b>{age.totalDays.toLocaleString("de-DE")}</b>
            </li>
            <li>
              <span>Wochen alt</span>
              <b>{Math.floor(age.totalDays / 7).toLocaleString("de-DE")}</b>
            </li>
            <li data-wide>
              <span>Geboren</span>
              <b>
                {age.bornWeekday}, {age.born}
              </b>
            </li>
          </ul>
        </>
      ) : (
        <p className="nova-w-empty">{wrong ? "Das Datum liegt in der Zukunft oder ist ungültig." : "Trag dein Geburtsdatum ein – ich rechne dir Alter, Tage und den nächsten Geburtstag aus."}</p>
      )}
    </div>
  );
}

export const agecalcWidget = defineWidget<AgeConfig>({
  kind: "agecalc",
  name: "Alter-Rechner",
  description: "Dein Alter in Jahren, Monaten und Tagen – und wie lange es bis zum nächsten Geburtstag dauert.",
  category: "info",
  icon: Cake,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: AGE_DEFAULTS,
  keywords: "alter alter-rechner geburtstag geburtsdatum jahre tage wochen wie alt countdown nächster geburtstag",
  cardWidth: 300,
  Tile: AgeTile,
  Card: AgeCard,
});
