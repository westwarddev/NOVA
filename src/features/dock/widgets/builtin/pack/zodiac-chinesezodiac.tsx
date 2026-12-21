import { Cake, PawPrint, Sparkles } from "lucide-react";
import { type CSSProperties, useEffect, useState } from "react";
import { CardHead, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./zodiac-chinesezodiac.css";

// ===========================================================================
// Sternzeichen and Chinesisches Tierkreiszeichen: from a birth date (kept in the settings),
// or, without one, the sign that is on right now.
// ===========================================================================

const MS_DAY = 86_400_000;
const MONTHS_SHORT = ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sep.", "Okt.", "Nov.", "Dez."];
const SAMPLE_BIRTH = "1994-08-14";

interface BirthConfig {
  /** "YYYY-MM-DD", or empty. */
  birth: string;
}
const BIRTH_DEFAULTS: BirthConfig = { birth: "" };

interface Birth {
  year: number;
  month: number;
  day: number;
}

const pad2 = (n: number) => String(n).padStart(2, "0");
const isoOf = (at: Date) => `${at.getFullYear()}-${pad2(at.getMonth() + 1)}-${pad2(at.getDate())}`;
const isLeap = (year: number) => (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0;
const utcDay = (year: number, month: number, day: number) => Date.UTC(year, month - 1, day);

/** "1994-08-14" → its parts; null for anything that is no real day between 1900 and today. */
function parseBirth(text: unknown, today: Date): Birth | null {
  if (typeof text !== "string") return null;
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (!match) return null;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const check = new Date(Date.UTC(year, month - 1, day));
  if (check.getUTCFullYear() !== year || check.getUTCMonth() !== month - 1 || check.getUTCDate() !== day) return null;
  if (year < 1900 || utcDay(year, month, day) > utcDay(today.getFullYear(), today.getMonth() + 1, today.getDate())) return null;
  return { year, month, day };
}

/** The birth to show: the kept one; in a picture without one, a sample; else null (= "now"). */
function birthToShow(config: BirthConfig, today: Date, preview: boolean): Birth | null {
  return parseBirth(config.birth, today) ?? (preview ? parseBirth(SAMPLE_BIRTH, today) : null);
}

/** Days to the next birthday and the age it makes (29 February is on the 28th in other years). */
function nextBirthday(birth: Birth, today: Date): { days: number; age: number } {
  const base = utcDay(today.getFullYear(), today.getMonth() + 1, today.getDate());
  const on = (year: number) => utcDay(year, birth.month, birth.month === 2 && birth.day === 29 && !isLeap(year) ? 28 : birth.day);
  let year = today.getFullYear();
  if (on(year) < base) year += 1;
  return { days: Math.round((on(year) - base) / MS_DAY), age: year - birth.year };
}

function birthdayLine(birth: Birth, today: Date): string {
  const { days, age } = nextBirthday(birth, today);
  if (days === 0) return `Heute ist dein Geburtstag, du wirst ${age}!`;
  return `Dein Geburtstag ist in ${days} ${days === 1 ? "Tag" : "Tagen"}, du wirst ${age}.`;
}

// ---------------------------------------------------------------------------
// Sternzeichen
// ---------------------------------------------------------------------------

type Element4 = "Feuer" | "Erde" | "Luft" | "Wasser";
const ELEMENT_COLOR: Record<Element4, string> = { Feuer: "#fb923c", Erde: "#84cc16", Luft: "#38bdf8", Wasser: "#818cf8" };

interface Sign {
  name: string;
  dates: string;
  element: Element4;
  mode: string;
  planet: string;
  traits: readonly string[];
  text: string;
}

/** In the order of the zodiac, starting with Widder. */
const SIGNS: readonly Sign[] = [
  { name: "Widder", dates: "21.3.–19.4.", element: "Feuer", mode: "Kardinal", planet: "Mars", traits: ["mutig", "direkt", "ungeduldig"], text: "Legt los, bevor andere zu Ende überlegt haben. Voller Energie und geradeheraus, nur mit dem Warten hat er's nicht so." },
  { name: "Stier", dates: "20.4.–20.5.", element: "Erde", mode: "Fix", planet: "Venus", traits: ["treu", "genussvoll", "stur"], text: "Ruhig, verlässlich und mit einem Sinn für schöne Dinge. Wer einmal seine Meinung hat, bringt ihn so schnell nicht davon ab." },
  { name: "Zwillinge", dates: "21.5.–20.6.", element: "Luft", mode: "Veränderlich", planet: "Merkur", traits: ["neugierig", "wortgewandt", "sprunghaft"], text: "Hat zu allem eine Frage und eine Antwort. Mag Abwechslung und Gespräche, bleibt bei einer Sache aber ungern lange." },
  { name: "Krebs", dates: "21.6.–22.7.", element: "Wasser", mode: "Kardinal", planet: "Mond", traits: ["fürsorglich", "einfühlsam", "launisch"], text: "Spürt, wie es anderen geht, und sorgt für sein Zuhause und seine Leute. Zieht sich bei Stress gern in sein Schneckenhaus zurück." },
  { name: "Löwe", dates: "23.7.–22.8.", element: "Feuer", mode: "Fix", planet: "Sonne", traits: ["großzügig", "selbstbewusst", "stolz"], text: "Steht gern im Licht und teilt es auch gern. Warmherzig und loyal, nur Kritik nimmt er schwer." },
  { name: "Jungfrau", dates: "23.8.–22.9.", element: "Erde", mode: "Veränderlich", planet: "Merkur", traits: ["genau", "hilfsbereit", "kritisch"], text: "Sieht die Details, die allen anderen entgehen. Packt praktisch an, ist aber oft am strengsten mit sich selbst." },
  { name: "Waage", dates: "23.9.–22.10.", element: "Luft", mode: "Kardinal", planet: "Venus", traits: ["harmonisch", "fair", "unentschlossen"], text: "Wägt ab, vermittelt und mag es schön und friedlich. Entscheidungen dauern manchmal etwas, weil alle Seiten zählen." },
  { name: "Skorpion", dates: "23.10.–21.11.", element: "Wasser", mode: "Fix", planet: "Pluto", traits: ["leidenschaftlich", "intensiv", "nachtragend"], text: "Ganz oder gar nicht. Tiefgründig, loyal und schwer zu durchschauen. Vertrauen muss man sich bei ihm verdienen." },
  { name: "Schütze", dates: "22.11.–21.12.", element: "Feuer", mode: "Veränderlich", planet: "Jupiter", traits: ["optimistisch", "freiheitsliebend", "unverblümt"], text: "Sucht Abenteuer, Weite und das große Ganze. Sagt, was er denkt, auch wenn es manchmal etwas zu direkt klingt." },
  { name: "Steinbock", dates: "22.12.–19.1.", element: "Erde", mode: "Kardinal", planet: "Saturn", traits: ["ehrgeizig", "diszipliniert", "streng"], text: "Setzt sich Ziele und erreicht sie Schritt für Schritt. Sehr zuverlässig, gönnt sich aber zu selten eine Pause." },
  { name: "Wassermann", dates: "20.1.–18.2.", element: "Luft", mode: "Fix", planet: "Uranus", traits: ["originell", "unabhängig", "distanziert"], text: "Denkt quer und der Zeit gern voraus. Mag Freiheit und gute Ideen, Nähe braucht bei ihm manchmal etwas Anlauf." },
  { name: "Fische", dates: "19.2.–20.3.", element: "Wasser", mode: "Veränderlich", planet: "Neptun", traits: ["träumerisch", "mitfühlend", "weltfremd"], text: "Fantasievoll und voller Mitgefühl. Nimmt Stimmungen auf wie ein Schwamm und flüchtet bei Druck gern in Tagträume." },
];

/** Where each sign starts (month, day), in the order of SIGNS. */
const SIGN_STARTS: readonly (readonly [number, number])[] = [[3, 21], [4, 20], [5, 21], [6, 21], [7, 23], [8, 23], [9, 23], [10, 23], [11, 22], [12, 22], [1, 20], [2, 19]];

const signAt = (index: number): Sign => SIGNS[((index % 12) + 12) % 12]!;
const signGlyph = (index: number) => `${String.fromCodePoint(0x2648 + (((index % 12) + 12) % 12))}\uFE0E`;

/** The sign of a day: the one that started last. Before 20 January it is still Steinbock. */
export function signIndexOf(month: number, day: number): number {
  const key = month * 100 + day;
  let best = 9;
  let bestKey = -1;
  SIGN_STARTS.forEach(([m, d], index) => {
    const start = m * 100 + d;
    if (key >= start && start > bestKey) {
      best = index;
      bestKey = start;
    }
  });
  return best;
}

/** Days until the next sign begins. */
function daysToNextSign(index: number, today: Date): number {
  const [month, day] = SIGN_STARTS[(index + 1) % 12]!;
  const base = utcDay(today.getFullYear(), today.getMonth() + 1, today.getDate());
  let at = utcDay(today.getFullYear(), month, day);
  if (at <= base) at = utcDay(today.getFullYear() + 1, month, day);
  return Math.round((at - base) / MS_DAY);
}

interface ZodiacView {
  index: number;
  birth: Birth | null;
}
function zodiacView(config: BirthConfig, today: Date, preview: boolean): ZodiacView {
  const birth = birthToShow(config, today, preview);
  return birth ? { index: signIndexOf(birth.month, birth.day), birth } : { index: signIndexOf(today.getMonth() + 1, today.getDate()), birth: null };
}

const colorStyle = (color: string): CSSProperties => ({ "--pk-zodiac-chinesezodiac-c": color }) as CSSProperties;

function ZodiacTile({ config, size, preview }: DockWidgetProps<BirthConfig>) {
  const now = useNow(60_000, !preview);
  const today = new Date(now);
  const { index, birth } = zodiacView(config, today, preview);
  const sign = signAt(index);
  const glyph = signGlyph(index);
  const wide = size === "l";
  const small = birth ? (wide ? `${sign.element} · ${sign.dates}` : sign.dates) : wide ? `gerade aktiv · noch ${daysToNextSign(index, today)} T.` : "gerade aktiv";
  return (
    <TileBox className="pk-zodiac-chinesezodiac-tile" style={colorStyle(ELEMENT_COLOR[sign.element])}>
      {size === "s" ? (
        <span className="pk-zodiac-chinesezodiac-s">
          <b className="pk-zodiac-chinesezodiac-glyph">{glyph}</b>
          <span className="pk-zodiac-chinesezodiac-cap">{sign.name}</span>
        </span>
      ) : (
        <>
          <span className="pk-zodiac-chinesezodiac-badge">{glyph}</span>
          <span className="nova-w-stack">
            <b className="nova-w-mid">{sign.name}</b>
            <span className="nova-w-small">{small}</span>
          </span>
        </>
      )}
    </TileBox>
  );
}

/** The birthday field of both cards. */
function BirthField({ value, today, keyboard, preview, onChange }: { value: string; today: Date; keyboard: (on: boolean) => void; preview: boolean; onChange: (value: string) => void }) {
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  return (
    <label className="pk-zodiac-chinesezodiac-birth">
      <Cake size={14} aria-hidden />
      <span>Geburtstag</span>
      <input type="date" min="1900-01-01" max={isoOf(today)} value={value} aria-label="Geburtsdatum" onPointerDown={takeKeys} onFocus={takeKeys} onBlur={() => keyboard(false)} onChange={(event) => onChange(event.target.value)} />
      {value !== "" && (
        <button type="button" className="nova-w-link" aria-label="Geburtsdatum löschen" onClick={() => onChange("")}>
          Löschen
        </button>
      )}
    </label>
  );
}

function ZodiacCard({ config, setConfig, keyboard, preview }: DockWidgetProps<BirthConfig>) {
  const now = useNow(60_000, !preview);
  const today = new Date(now);
  const view = zodiacView(config, today, preview);
  const [pick, setPick] = useState<number | null>(null);
  useEffect(() => () => keyboard(false), [keyboard]);
  const index = pick ?? view.index;
  const sign = signAt(index);
  const own = index === view.index;
  const opposite = signAt(index + 6);
  const kin = [signAt(index + 4), signAt(index + 8)];
  const valid = parseBirth(config.birth, today) !== null;
  const kicker = !own ? "Zeichen" : view.birth ? "Dein Sternzeichen" : "Gerade aktiv";
  return (
    <div className="nova-w-card pk-zodiac-chinesezodiac-card" style={colorStyle(ELEMENT_COLOR[sign.element])}>
      <CardHead icon={Sparkles} title="Sternzeichen" />
      <BirthField value={valid ? config.birth : preview ? SAMPLE_BIRTH : ""} today={today} keyboard={keyboard} preview={preview} onChange={(birth) => setConfig({ birth })} />
      <div className="pk-zodiac-chinesezodiac-hero">
        <span key={index} className="pk-zodiac-chinesezodiac-hero-glyph">
          {signGlyph(index)}
        </span>
        <span className="pk-zodiac-chinesezodiac-hero-text">
          <span className="pk-zodiac-chinesezodiac-kicker">{kicker}</span>
          <b className="pk-zodiac-chinesezodiac-name">{sign.name}</b>
          <span className="pk-zodiac-chinesezodiac-sub">{sign.dates}</span>
        </span>
      </div>
      <div className="pk-zodiac-chinesezodiac-facts">
        <div>
          <span>Element</span>
          <b>{sign.element}</b>
        </div>
        <div>
          <span>Qualität</span>
          <b>{sign.mode}</b>
        </div>
        <div>
          <span>Planet</span>
          <b>{sign.planet}</b>
        </div>
        <div>
          <span>Gegenüber</span>
          <b>{opposite.name}</b>
        </div>
      </div>
      <p className="pk-zodiac-chinesezodiac-text">{sign.text}</p>
      <div className="pk-zodiac-chinesezodiac-traits">
        {sign.traits.map((trait) => (
          <span key={trait}>{trait}</span>
        ))}
      </div>
      <p className="pk-zodiac-chinesezodiac-note">
        Gleiches Element: <b>{kin.map((k) => k.name).join(" & ")}</b>
      </p>
      <div className="pk-zodiac-chinesezodiac-grid" role="group" aria-label="Alle Sternzeichen">
        {SIGNS.map((s, i) => (
          <button key={s.name} type="button" title={s.name} aria-label={s.name} aria-pressed={i === index} data-own={i === view.index || undefined} onClick={() => setPick(i === view.index ? null : i)}>
            {signGlyph(i)}
          </button>
        ))}
      </div>
      <p className="pk-zodiac-chinesezodiac-note">
        {view.birth ? birthdayLine(view.birth, today) : `Das nächste Zeichen (${signAt(view.index + 1).name}) beginnt in ${daysToNextSign(view.index, today)} Tagen. Trag oben dein Geburtsdatum ein.`}
      </p>
    </div>
  );
}

export const zodiacWidget = defineWidget<BirthConfig>({
  kind: "zodiac",
  name: "Sternzeichen",
  description: "Dein Sternzeichen zum Geburtsdatum, mit Element, Planet und Eigenschaften. Alle zwölf zum Durchblättern.",
  category: "fun",
  icon: Sparkles,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: BIRTH_DEFAULTS,
  keywords: "sternzeichen horoskop astrologie geburtstag widder stier zwillinge krebs löwe jungfrau waage skorpion schütze steinbock wassermann fische zodiac",
  cardWidth: 320,
  Tile: ZodiacTile,
  Card: ZodiacCard,
});

// ---------------------------------------------------------------------------
// Chinesisches Tierkreiszeichen
// ---------------------------------------------------------------------------

/** The Chinese year starts with the second new moon after the winter solstice, which is the one
 * between 21 January and 20 February. The new moon is computed (Meeus, the main terms: good to
 * minutes) and read as a date in China (UTC+8). */
const NEW_MOON_EPOCH = 2451550.09766;
const UNIX_JD = 2440587.5;
const RAD = Math.PI / 180;
/** Two years where the earlier of two candidate new moons is not the new year. */
const NEW_YEAR_EXCEPTIONS: Readonly<Record<number, readonly [number, number]>> = { 1920: [2, 20], 1985: [2, 20] };
const newYearCache = new Map<number, readonly [number, number]>();

function newMoonMs(k: number): number {
  const t = k / 1236.85;
  const e = 1 - 0.002516 * t;
  const m = (2.5534 + 29.1053567 * k) * RAD;
  const mp = (201.5643 + 385.81693528 * k) * RAD;
  const f = (160.7108 + 390.67050284 * k) * RAD;
  const jde =
    NEW_MOON_EPOCH +
    29.530588861 * k +
    0.00015437 * t * t -
    0.4072 * Math.sin(mp) +
    0.17241 * e * Math.sin(m) +
    0.01608 * Math.sin(2 * mp) +
    0.01039 * Math.sin(2 * f) +
    0.00739 * e * Math.sin(mp - m) -
    0.00514 * e * Math.sin(mp + m) +
    0.00208 * e * e * Math.sin(2 * m);
  return (jde - UNIX_JD) * MS_DAY;
}

/** Month and day of the Chinese New Year of a Gregorian year. */
export function chineseNewYear(year: number): readonly [number, number] {
  const known = newYearCache.get(year);
  if (known) return known;
  let result: readonly [number, number] = NEW_YEAR_EXCEPTIONS[year] ?? [2, 1];
  if (!NEW_YEAR_EXCEPTIONS[year]) {
    const first = Math.round((year - 2000) * 12.3685) - 3;
    for (let k = first; k < first + 8; k += 1) {
      const at = new Date(newMoonMs(k) + 8 * 3_600_000);
      const month = at.getUTCMonth() + 1;
      const day = at.getUTCDate();
      if (at.getUTCFullYear() === year && ((month === 1 && day >= 21) || (month === 2 && day <= 20))) {
        result = [month, day];
        break;
      }
    }
  }
  newYearCache.set(year, result);
  return result;
}

/** The Chinese year a day belongs to: before the new year it is still the year before. */
export function chineseYearOf(year: number, month: number, day: number): number {
  const [m, d] = chineseNewYear(year);
  return month < m || (month === m && day < d) ? year - 1 : year;
}

interface Animal {
  name: string;
  emoji: string;
  traits: readonly string[];
  text: string;
  numbers: string;
  colors: string;
}

/** Rat first: the year (minus 4) mod 12. */
const ANIMALS: readonly Animal[] = [
  { name: "Ratte", emoji: "🐀", traits: ["clever", "anpassungsfähig", "wachsam"], text: "Schnell im Kopf und immer mit einem Plan B. Ratten finden Chancen, wo andere nur Probleme sehen.", numbers: "2, 3", colors: "Blau, Gold, Grün" },
  { name: "Büffel", emoji: "🐂", traits: ["zuverlässig", "geduldig", "stur"], text: "Arbeitet ruhig und beharrlich. Auf einen Büffel ist Verlass, auch wenn er seinen Weg selten ändert.", numbers: "1, 4", colors: "Blau, Weiß, Grün" },
  { name: "Tiger", emoji: "🐅", traits: ["mutig", "charismatisch", "impulsiv"], text: "Geborener Anführer mit viel Mut und Ausstrahlung. Handelt gern zuerst und denkt danach.", numbers: "1, 3, 4", colors: "Blau, Grau, Orange" },
  { name: "Hase", emoji: "🐇", traits: ["sanft", "taktvoll", "vorsichtig"], text: "Friedlich, höflich und mit Gespür für Stimmungen. Meidet Streit und sorgt für ein schönes Zuhause.", numbers: "3, 4, 6", colors: "Rot, Rosa, Lila" },
  { name: "Drache", emoji: "🐉", traits: ["stark", "ehrgeizig", "stolz"], text: "Das Glückstier der Chinesen: voller Energie, Selbstvertrauen und großer Pläne. Mag den großen Auftritt.", numbers: "1, 6, 7", colors: "Gold, Silber, Grau" },
  { name: "Schlange", emoji: "🐍", traits: ["weise", "gelassen", "geheimnisvoll"], text: "Beobachtet erst und handelt dann genau im richtigen Moment. Tiefgründig, elegant und schwer zu durchschauen.", numbers: "2, 8, 9", colors: "Rot, Schwarz, Hellgelb" },
  { name: "Pferd", emoji: "🐎", traits: ["freiheitsliebend", "energisch", "ungeduldig"], text: "Braucht Bewegung und Freiheit. Gesellig und begeisterungsfähig, aber auf Dauer ungern angebunden.", numbers: "2, 3, 7", colors: "Gelb, Grün" },
  { name: "Ziege", emoji: "🐐", traits: ["kreativ", "friedlich", "schüchtern"], text: "Sanft, künstlerisch und mitfühlend. Mag Harmonie und Schönheit und braucht manchmal einen kleinen Schubs.", numbers: "2, 7", colors: "Braun, Rot, Lila" },
  { name: "Affe", emoji: "🐒", traits: ["witzig", "erfinderisch", "listig"], text: "Clever, neugierig und immer für einen Streich zu haben. Löst Probleme mit Köpfchen und Humor.", numbers: "1, 7, 8", colors: "Weiß, Gold, Blau" },
  { name: "Hahn", emoji: "🐓", traits: ["fleißig", "ehrlich", "pedantisch"], text: "Steht früh auf, plant genau und sagt, was er denkt. Tritt gern selbstbewusst und gepflegt auf.", numbers: "5, 7, 8", colors: "Gold, Braun, Gelb" },
  { name: "Hund", emoji: "🐕", traits: ["treu", "gerecht", "besorgt"], text: "Ehrlich, loyal und mit einem starken Gerechtigkeitssinn. Ein Freund, auf den man sich verlassen kann.", numbers: "3, 4, 9", colors: "Rot, Grün, Violett" },
  { name: "Schwein", emoji: "🐖", traits: ["großherzig", "gesellig", "gutgläubig"], text: "Genießt das Leben, teilt gern und sieht das Gute in den Menschen. Manchmal ein bisschen zu vertrauensvoll.", numbers: "2, 5, 8", colors: "Gelb, Grau, Gold" },
];

const CN_ELEMENTS = ["Holz", "Feuer", "Erde", "Metall", "Wasser"] as const;
const CN_ELEMENT_COLOR: readonly string[] = ["#4ade80", "#f87171", "#fbbf24", "#cbd5e1", "#60a5fa"];

const animalAt = (index: number): Animal => ANIMALS[((index % 12) + 12) % 12]!;

interface ChineseView {
  /** The Chinese year. */
  year: number;
  animal: number;
  element: number;
  yang: boolean;
  birth: Birth | null;
}
function chineseView(config: BirthConfig, today: Date, preview: boolean): ChineseView {
  const birth = birthToShow(config, today, preview);
  const at = birth ?? { year: today.getFullYear(), month: today.getMonth() + 1, day: today.getDate() };
  const year = chineseYearOf(at.year, at.month, at.day);
  return { year, animal: (((year - 4) % 12) + 12) % 12, element: Math.floor((((year - 4) % 10) + 10) % 10 / 2), yang: year % 2 === 0, birth };
}

function ChineseTile({ config, size, preview }: DockWidgetProps<BirthConfig>) {
  const now = useNow(60_000, !preview);
  const view = chineseView(config, new Date(now), preview);
  const animal = animalAt(view.animal);
  const element = CN_ELEMENTS[view.element]!;
  const wide = size === "l";
  return (
    <TileBox className="pk-zodiac-chinesezodiac-tile" style={colorStyle(CN_ELEMENT_COLOR[view.element]!)}>
      {size === "s" ? (
        <span className="pk-zodiac-chinesezodiac-s">
          <b className="pk-zodiac-chinesezodiac-glyph">{animal.emoji}</b>
          <span className="pk-zodiac-chinesezodiac-cap">{animal.name}</span>
        </span>
      ) : (
        <>
          <span className="pk-zodiac-chinesezodiac-badge">{animal.emoji}</span>
          <span className="nova-w-stack">
            <b className="nova-w-mid">{wide ? `${element}-${animal.name}` : animal.name}</b>
            <span className="nova-w-small">{wide ? `${view.yang ? "Yang" : "Yin"} · ${view.birth ? "Jahr" : "aktuell"} ${view.year}` : `${element} · ${view.year}`}</span>
          </span>
        </>
      )}
    </TileBox>
  );
}

function ChineseCard({ config, setConfig, keyboard, preview }: DockWidgetProps<BirthConfig>) {
  const now = useNow(60_000, !preview);
  const today = new Date(now);
  const view = chineseView(config, today, preview);
  const [pick, setPick] = useState<number | null>(null);
  useEffect(() => () => keyboard(false), [keyboard]);
  const index = pick ?? view.animal;
  const animal = animalAt(index);
  const own = index === view.animal;
  const element = CN_ELEMENTS[view.element]!;
  const valid = parseBirth(config.birth, today) !== null;
  const friends = [animalAt(index + 4), animalAt(index + 8)];
  const clash = animalAt(index + 6);
  const [nyMonth, nyDay] = chineseNewYear(view.birth?.year ?? today.getFullYear());
  const early = view.birth !== null && view.birth.year !== view.year;
  const kicker = !own ? "Tierzeichen" : view.birth ? "Dein Tierzeichen" : "Aktuelles Jahr";
  return (
    <div className="nova-w-card pk-zodiac-chinesezodiac-card" style={colorStyle(own ? CN_ELEMENT_COLOR[view.element]! : "#fbbf24")}>
      <CardHead icon={PawPrint} title="Chinesisches Tierkreiszeichen" />
      <BirthField value={valid ? config.birth : preview ? SAMPLE_BIRTH : ""} today={today} keyboard={keyboard} preview={preview} onChange={(birth) => setConfig({ birth })} />
      <div className="pk-zodiac-chinesezodiac-hero">
        <span key={index} className="pk-zodiac-chinesezodiac-hero-glyph">
          {animal.emoji}
        </span>
        <span className="pk-zodiac-chinesezodiac-hero-text">
          <span className="pk-zodiac-chinesezodiac-kicker">{kicker}</span>
          <b className="pk-zodiac-chinesezodiac-name">{own ? `${element}-${animal.name}` : animal.name}</b>
          <span className="pk-zodiac-chinesezodiac-sub">{own ? `${view.yang ? "Yang" : "Yin"} · Jahr ${view.year}` : "Jahr des " + animal.name}</span>
        </span>
      </div>
      <div className="pk-zodiac-chinesezodiac-facts">
        <div>
          <span>Glückszahlen</span>
          <b>{animal.numbers}</b>
        </div>
        <div>
          <span>Glücksfarben</span>
          <b>{animal.colors}</b>
        </div>
        <div>
          <span>Passt gut zu</span>
          <b>{friends.map((f) => f.emoji + " " + f.name).join(", ")}</b>
        </div>
        <div>
          <span>Schwierig mit</span>
          <b>{clash.emoji + " " + clash.name}</b>
        </div>
      </div>
      <p className="pk-zodiac-chinesezodiac-text">{animal.text}</p>
      <div className="pk-zodiac-chinesezodiac-traits">
        {animal.traits.map((trait) => (
          <span key={trait}>{trait}</span>
        ))}
      </div>
      <div className="pk-zodiac-chinesezodiac-grid" role="group" aria-label="Alle zwölf Tiere">
        {ANIMALS.map((a, i) => (
          <button key={a.name} type="button" title={a.name} aria-label={a.name} aria-pressed={i === index} data-own={i === view.animal || undefined} onClick={() => setPick(i === view.animal ? null : i)}>
            {a.emoji}
          </button>
        ))}
      </div>
      <p className="pk-zodiac-chinesezodiac-note">
        {early ? (
          <>
            Du bist vor dem Mondneujahr ({nyDay}. {MONTHS_SHORT[nyMonth - 1]}) geboren, darum zählt dein Geburtsjahr noch zum Jahr <b>{view.year}</b>.
          </>
        ) : (
          <>
            Das Mondneujahr {view.birth?.year ?? today.getFullYear()} war am <b>{nyDay}. {MONTHS_SHORT[nyMonth - 1]}</b>.{view.birth ? "" : " Trag oben dein Geburtsdatum ein."}
          </>
        )}
      </p>
    </div>
  );
}

export const chinesezodiacWidget = defineWidget<BirthConfig>({
  kind: "chinesezodiac",
  name: "Chinesisches Tierkreiszeichen",
  description: "Dein Tier und Element im chinesischen Kalender, mit Glückszahlen, Farben und passenden Zeichen.",
  category: "fun",
  icon: PawPrint,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: BIRTH_DEFAULTS,
  keywords: "chinesisch tierkreis horoskop ratte büffel tiger hase drache schlange pferd ziege affe hahn hund schwein mondneujahr element tier jahr",
  cardWidth: 330,
  Tile: ChineseTile,
  Card: ChineseCard,
});
