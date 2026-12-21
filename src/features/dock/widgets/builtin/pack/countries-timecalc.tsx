import { Check, Copy, Globe, Hourglass, Landmark, Phone, Plus, Search, Shuffle, Sparkles, Users, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Btn, CardHead, Chips, Stepper, TileBox } from "../../kit";
import { copyText, useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./countries-timecalc.css";

// ===========================================================================
// Länder-Steckbrief: capital, people and dialling code from a built-in list
// ===========================================================================

type Continent = "eu" | "as" | "af" | "na" | "sa" | "oc";

const CONTINENTS: readonly { value: Continent | "all"; label: string }[] = [
  { value: "all", label: "Alle" },
  { value: "eu", label: "Europa" },
  { value: "as", label: "Asien" },
  { value: "af", label: "Afrika" },
  { value: "na", label: "Nordamerika" },
  { value: "sa", label: "Südamerika" },
  { value: "oc", label: "Ozeanien" },
];

const CONTINENT_NAME: Record<Continent, string> = { eu: "Europa", as: "Asien", af: "Afrika", na: "Nordamerika", sa: "Südamerika", oc: "Ozeanien" };

interface Country {
  code: string;
  name: string;
  capital: string;
  /** Millions of people (rounded, about 2024). */
  people: number;
  dial: string;
  continent: Continent;
}

type Row = readonly [code: string, name: string, capital: string, people: number, dial: string, continent: Continent];

const ROWS: readonly Row[] = [
  ["DE", "Deutschland", "Berlin", 83.5, "+49", "eu"],
  ["AT", "Österreich", "Wien", 9.1, "+43", "eu"],
  ["CH", "Schweiz", "Bern", 8.9, "+41", "eu"],
  ["LI", "Liechtenstein", "Vaduz", 0.04, "+423", "eu"],
  ["FR", "Frankreich", "Paris", 68.4, "+33", "eu"],
  ["IT", "Italien", "Rom", 58.9, "+39", "eu"],
  ["ES", "Spanien", "Madrid", 48.6, "+34", "eu"],
  ["PT", "Portugal", "Lissabon", 10.4, "+351", "eu"],
  ["NL", "Niederlande", "Amsterdam", 17.9, "+31", "eu"],
  ["BE", "Belgien", "Brüssel", 11.8, "+32", "eu"],
  ["LU", "Luxemburg", "Luxemburg", 0.67, "+352", "eu"],
  ["DK", "Dänemark", "Kopenhagen", 5.96, "+45", "eu"],
  ["SE", "Schweden", "Stockholm", 10.6, "+46", "eu"],
  ["NO", "Norwegen", "Oslo", 5.5, "+47", "eu"],
  ["FI", "Finnland", "Helsinki", 5.6, "+358", "eu"],
  ["IS", "Island", "Reykjavik", 0.39, "+354", "eu"],
  ["IE", "Irland", "Dublin", 5.3, "+353", "eu"],
  ["GB", "Vereinigtes Königreich", "London", 68.3, "+44", "eu"],
  ["PL", "Polen", "Warschau", 36.6, "+48", "eu"],
  ["CZ", "Tschechien", "Prag", 10.9, "+420", "eu"],
  ["SK", "Slowakei", "Bratislava", 5.4, "+421", "eu"],
  ["HU", "Ungarn", "Budapest", 9.6, "+36", "eu"],
  ["RO", "Rumänien", "Bukarest", 19, "+40", "eu"],
  ["BG", "Bulgarien", "Sofia", 6.4, "+359", "eu"],
  ["GR", "Griechenland", "Athen", 10.4, "+30", "eu"],
  ["HR", "Kroatien", "Zagreb", 3.9, "+385", "eu"],
  ["SI", "Slowenien", "Ljubljana", 2.1, "+386", "eu"],
  ["RS", "Serbien", "Belgrad", 6.6, "+381", "eu"],
  ["UA", "Ukraine", "Kiew", 37, "+380", "eu"],
  ["BY", "Belarus", "Minsk", 9.1, "+375", "eu"],
  ["LT", "Litauen", "Vilnius", 2.9, "+370", "eu"],
  ["LV", "Lettland", "Riga", 1.9, "+371", "eu"],
  ["EE", "Estland", "Tallinn", 1.37, "+372", "eu"],
  ["MT", "Malta", "Valletta", 0.54, "+356", "eu"],
  ["CY", "Zypern", "Nikosia", 0.93, "+357", "eu"],
  ["RU", "Russland", "Moskau", 144, "+7", "eu"],
  ["TR", "Türkei", "Ankara", 85.3, "+90", "as"],
  ["US", "USA", "Washington, D.C.", 335, "+1", "na"],
  ["CA", "Kanada", "Ottawa", 40.1, "+1", "na"],
  ["MX", "Mexiko", "Mexiko-Stadt", 128.5, "+52", "na"],
  ["CU", "Kuba", "Havanna", 11.1, "+53", "na"],
  ["BR", "Brasilien", "Brasília", 212, "+55", "sa"],
  ["AR", "Argentinien", "Buenos Aires", 46.2, "+54", "sa"],
  ["CL", "Chile", "Santiago de Chile", 19.6, "+56", "sa"],
  ["CO", "Kolumbien", "Bogotá", 52.1, "+57", "sa"],
  ["PE", "Peru", "Lima", 34.4, "+51", "sa"],
  ["VE", "Venezuela", "Caracas", 28.4, "+58", "sa"],
  ["UY", "Uruguay", "Montevideo", 3.4, "+598", "sa"],
  ["EC", "Ecuador", "Quito", 18, "+593", "sa"],
  ["BO", "Bolivien", "Sucre", 12.4, "+591", "sa"],
  ["CN", "China", "Peking", 1409, "+86", "as"],
  ["JP", "Japan", "Tokio", 124.5, "+81", "as"],
  ["KR", "Südkorea", "Seoul", 51.7, "+82", "as"],
  ["KP", "Nordkorea", "Pjöngjang", 26.2, "+850", "as"],
  ["IN", "Indien", "Neu-Delhi", 1450, "+91", "as"],
  ["PK", "Pakistan", "Islamabad", 251, "+92", "as"],
  ["BD", "Bangladesch", "Dhaka", 173, "+880", "as"],
  ["ID", "Indonesien", "Jakarta", 281, "+62", "as"],
  ["TH", "Thailand", "Bangkok", 71.8, "+66", "as"],
  ["VN", "Vietnam", "Hanoi", 100.3, "+84", "as"],
  ["PH", "Philippinen", "Manila", 115.8, "+63", "as"],
  ["MY", "Malaysia", "Kuala Lumpur", 34.3, "+60", "as"],
  ["SG", "Singapur", "Singapur", 6, "+65", "as"],
  ["IL", "Israel", "Jerusalem", 9.8, "+972", "as"],
  ["SA", "Saudi-Arabien", "Riad", 33.3, "+966", "as"],
  ["AE", "Vereinigte Arabische Emirate", "Abu Dhabi", 10, "+971", "as"],
  ["IR", "Iran", "Teheran", 89.2, "+98", "as"],
  ["IQ", "Irak", "Bagdad", 46, "+964", "as"],
  ["KZ", "Kasachstan", "Astana", 20, "+7", "as"],
  ["AF", "Afghanistan", "Kabul", 42.2, "+93", "as"],
  ["NP", "Nepal", "Kathmandu", 30.9, "+977", "as"],
  ["EG", "Ägypten", "Kairo", 114, "+20", "af"],
  ["ZA", "Südafrika", "Pretoria", 63, "+27", "af"],
  ["NG", "Nigeria", "Abuja", 227, "+234", "af"],
  ["KE", "Kenia", "Nairobi", 56.4, "+254", "af"],
  ["ET", "Äthiopien", "Addis Abeba", 129, "+251", "af"],
  ["MA", "Marokko", "Rabat", 37.8, "+212", "af"],
  ["DZ", "Algerien", "Algier", 46.8, "+213", "af"],
  ["TN", "Tunesien", "Tunis", 12.2, "+216", "af"],
  ["GH", "Ghana", "Accra", 34.1, "+233", "af"],
  ["TZ", "Tansania", "Dodoma", 67.4, "+255", "af"],
  ["SN", "Senegal", "Dakar", 18.4, "+221", "af"],
  ["AU", "Australien", "Canberra", 26.7, "+61", "oc"],
  ["NZ", "Neuseeland", "Wellington", 5.3, "+64", "oc"],
  ["FJ", "Fidschi", "Suva", 0.93, "+679", "oc"],
];

const COUNTRIES: readonly Country[] = ROWS.map(([code, name, capital, people, dial, continent]) => ({ code, name, capital, people, dial, continent }));

const WORLD_PEOPLE = 8100;
const DAY_STEP = [31, 37, 41, 43].find((step) => COUNTRIES.length % step !== 0) ?? 1;
const FALLBACK_COUNTRY: Country = { code: "DE", name: "Deutschland", capital: "Berlin", people: 83.5, dial: "+49", continent: "eu" };

/** The chosen country, or (nothing chosen) the one of the day. */
function pickCountry(code: string, now: number): Country {
  const chosen = code ? COUNTRIES.find((country) => country.code === code) : undefined;
  if (chosen) return chosen;
  const day = Math.floor((now - new Date(now).getTimezoneOffset() * 60_000) / 86_400_000);
  return COUNTRIES[(((day * DAY_STEP) % COUNTRIES.length) + COUNTRIES.length) % COUNTRIES.length] ?? FALLBACK_COUNTRY;
}

function formatPeople(mio: number): string {
  if (mio < 1) return `${Math.round(mio * 1000).toLocaleString("de-DE")} Tsd.`;
  if (mio >= 1000) return `${(mio / 1000).toLocaleString("de-DE", { maximumFractionDigits: 2 })} Mrd.`;
  return `${mio.toLocaleString("de-DE", { maximumFractionDigits: mio < 100 ? 1 : 0 })} Mio.`;
}

function formatShare(mio: number): string {
  const share = (mio / WORLD_PEOPLE) * 100;
  if (share < 0.1) return "unter 0,1 % der Menschheit";
  return `≈ ${share.toLocaleString("de-DE", { maximumFractionDigits: 1 })} % der Menschheit`;
}

/** For searching: lower case, no accents ("Österreich" finds "osterreich"). */
function plain(text: string): string {
  return text.toLowerCase().replace(/ß/g, "ss").normalize("NFD").replace(/[\u0300-\u036f]/g, "");
}

function searchCountries(query: string, continent: Continent | "all"): Country[] {
  const q = plain(query.trim());
  return COUNTRIES.filter((country) => {
    if (continent !== "all" && country.continent !== continent) return false;
    if (!q) return true;
    return plain(country.name).includes(q) || plain(country.capital).includes(q) || country.code.toLowerCase() === q || (/^\+?\d+$/.test(q) && country.dial.replace("+", "").startsWith(q.replace("+", "")));
  });
}

interface CountriesConfig {
  /** ISO code of the shown country; empty: the country of the day. */
  code: string;
}

function CountriesTile({ config, size, preview }: DockWidgetProps<CountriesConfig>) {
  const now = useNow(300_000, !preview && !config.code);
  const country = pickCountry(config.code, now);
  return (
    <TileBox className="pk-countries-timecalc-tile">
      <span className="pk-countries-timecalc-badge" data-tone="teal" aria-hidden>
        {country.code}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{country.name}</b>
          <span className="nova-w-small">{size === "l" ? `${country.capital} · ${formatPeople(country.people)}` : country.capital}</span>
        </span>
      )}
    </TileBox>
  );
}

function CountriesCard({ config, setConfig, preview, keyboard }: DockWidgetProps<CountriesConfig>) {
  const [query, setQuery] = useState("");
  const [continent, setContinent] = useState<Continent | "all">("all");
  const [copied, setCopied] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  const country = pickCountry(config.code, Date.now());
  const daily = !config.code;
  const shown = useMemo(() => searchCountries(query, continent), [query, continent]);
  const choose = (code: string) => {
    if (!preview) setConfig({ code });
  };
  const random = () => {
    const others = COUNTRIES.filter((c) => c.code !== country.code);
    const next = others[Math.floor(Math.random() * others.length)];
    if (next) choose(next.code);
  };
  const copy = async () => {
    if (preview) return;
    if (await copyText(country.dial, keyboard)) {
      setCopied(true);
      setTimeout(() => setCopied(false), 1200);
    }
  };
  return (
    <div className="nova-w-card pk-countries-timecalc-card">
      <CardHead icon={Globe} title="Länder-Steckbrief">
        <button type="button" className="nova-w-icon-btn" aria-label="Land des Tages" title="Land des Tages" disabled={daily} onClick={() => choose("")}>
          <Sparkles size={12} />
        </button>
        <button type="button" className="nova-w-icon-btn" aria-label="Zufälliges Land" title="Zufälliges Land" onClick={random}>
          <Shuffle size={12} />
        </button>
      </CardHead>
      <div className="pk-countries-timecalc-hero" key={country.code}>
        <span className="pk-countries-timecalc-badge" data-big data-tone="teal" aria-hidden>
          {country.code}
        </span>
        <span className="nova-w-stack">
          <b className="pk-countries-timecalc-name">{country.name}</b>
          <span className="nova-w-small">{daily ? `Land des Tages · ${CONTINENT_NAME[country.continent]}` : CONTINENT_NAME[country.continent]}</span>
        </span>
      </div>
      <ul className="pk-countries-timecalc-facts">
        <li>
          <span className="pk-countries-timecalc-fact-icon">
            <Landmark size={14} />
          </span>
          <span className="nova-w-stack">
            <small>Hauptstadt</small>
            <b>{country.capital}</b>
          </span>
        </li>
        <li>
          <span className="pk-countries-timecalc-fact-icon">
            <Users size={14} />
          </span>
          <span className="nova-w-stack">
            <small>Einwohner</small>
            <b>
              {formatPeople(country.people)} <em>{formatShare(country.people)}</em>
            </b>
          </span>
        </li>
        <li>
          <span className="pk-countries-timecalc-fact-icon">
            <Phone size={14} />
          </span>
          <span className="nova-w-stack">
            <small>Vorwahl</small>
            <b>{country.dial}</b>
          </span>
          <button type="button" className="nova-w-icon-btn" aria-label="Vorwahl kopieren" title="Vorwahl kopieren" onClick={() => void copy()}>
            {copied ? <Check size={12} /> : <Copy size={12} />}
          </button>
        </li>
      </ul>
      <label className="pk-countries-timecalc-search">
        <Search size={13} aria-hidden />
        <input
          value={query}
          maxLength={40}
          placeholder="Land, Hauptstadt oder Vorwahl suchen"
          aria-label="Land suchen"
          onPointerDown={() => !preview && keyboard(true)}
          onFocus={() => !preview && keyboard(true)}
          onBlur={() => keyboard(false)}
          onChange={(event) => setQuery(event.target.value)}
        />
      </label>
      <Chips label="Erdteil" value={continent} options={CONTINENTS} onChange={setContinent} />
      {shown.length === 0 ? (
        <p className="nova-w-empty">Dazu kenne ich kein Land. Versuch es mit dem Namen, der Hauptstadt oder einer Vorwahl wie +43.</p>
      ) : (
        <div className="pk-countries-timecalc-list" role="listbox" aria-label="Länder">
          {shown.map((c) => (
            <button key={c.code} type="button" role="option" aria-selected={c.code === config.code} onClick={() => choose(c.code)}>
              <i>{c.code}</i>
              <b>{c.name}</b>
              <span>{c.capital}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

export const countriesWidget = defineWidget<CountriesConfig>({
  kind: "countries",
  name: "Länder-Steckbrief",
  description: "Hauptstadt, Einwohner und Vorwahl von rund 90 Ländern. Ohne Auswahl zeigt es jeden Tag ein anderes.",
  category: "learn",
  icon: Globe,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { code: "" },
  keywords: "land länder hauptstadt einwohner vorwahl telefon geografie erdkunde welt staat bevölkerung land des tages",
  cardWidth: 340,
  Tile: CountriesTile,
  Card: CountriesCard,
});

// ===========================================================================
// Zeitrechner: add hours and minutes, the difference of two times of day
// ===========================================================================

type CalcMode = "sum" | "diff" | "plus";

const CALC_MODES: readonly { value: CalcMode; label: string }[] = [
  { value: "sum", label: "Summe" },
  { value: "diff", label: "Differenz" },
  { value: "plus", label: "Uhrzeit +" },
];

interface TimecalcConfig {
  mode: CalcMode;
  lines: string[];
  from: string;
  to: string;
  /** Break (minutes), taken off the difference. */
  pause: number;
  start: string;
  dur: string;
}

const TIMECALC_DEFAULTS: TimecalcConfig = { mode: "diff", lines: ["1:30", "2:45"], from: "08:00", to: "16:30", pause: 30, start: "09:00", dur: "1:30" };
const MAX_LINES = 8;

/** "1:30", "2h 15m", "1,5 h", "45" (minutes), "-10": minutes, or null when unreadable. */
function parseDuration(text: string): number | null {
  let t = text.trim().toLowerCase().replace(/\s+/g, " ");
  let sign = 1;
  if (t.startsWith("-") || t.startsWith("−")) {
    sign = -1;
    t = t.slice(1).trim();
  } else if (t.startsWith("+")) {
    t = t.slice(1).trim();
  }
  if (!t) return null;
  const colon = /^(\d{1,4}):(\d{1,2})$/.exec(t);
  if (colon) {
    const minutes = Number(colon[2] ?? 0);
    if (minutes > 59) return null;
    return sign * (Number(colon[1] ?? 0) * 60 + minutes);
  }
  if (/^\d{1,5}$/.test(t)) return sign * Number(t);
  const units = /^(?:(\d+(?:[.,]\d+)?) ?(?:h|std\.?|stunden?))?(?: ?(\d+(?:[.,]\d+)?) ?(?:m|min\.?|minuten?))?$/.exec(t);
  if (!units || (units[1] === undefined && units[2] === undefined)) return null;
  const num = (part: string | undefined) => (part === undefined ? 0 : Number(part.replace(",", ".")));
  return sign * Math.round(num(units[1]) * 60 + num(units[2]));
}

/** "8:30", "08.30", "830", "8", "8:30 Uhr": minutes since midnight, or null. */
function parseClock(text: string): number | null {
  const t = text.trim().toLowerCase().replace(/\s*uhr$/, "");
  const parts = /^(\d{1,2})[:.h](\d{2})$/.exec(t) ?? /^(\d{1,2})(\d{2})$/.exec(t) ?? /^(\d{1,2})()$/.exec(t);
  if (!parts) return null;
  const hours = Number(parts[1] ?? 0);
  const minutes = Number(parts[2] || 0);
  if (hours > 23 || minutes > 59) return null;
  return hours * 60 + minutes;
}

const pad2 = (n: number) => String(n).padStart(2, "0");
const clockText = (minutes: number) => {
  const day = ((Math.round(minutes) % 1440) + 1440) % 1440;
  return `${pad2(Math.floor(day / 60))}:${pad2(day % 60)}`;
};
const durText = (minutes: number) => {
  const total = Math.abs(Math.round(minutes));
  return `${minutes < 0 ? "−" : ""}${Math.floor(total / 60)}:${pad2(total % 60)}`;
};
const hoursText = (minutes: number) => `${(minutes / 60).toLocaleString("de-DE", { maximumFractionDigits: 2 })} h`;
const wordsText = (minutes: number) => {
  const total = Math.abs(Math.round(minutes));
  const h = Math.floor(total / 60);
  const m = total % 60;
  const body = h > 0 && m > 0 ? `${h} Std. ${m} Min.` : h > 0 ? `${h} Std.` : `${m} Min.`;
  return minutes < 0 ? `−${body}` : body;
};

interface Outcome {
  big: string;
  unit: string;
  lines: readonly string[];
  /** What the copy button takes along. */
  copy: string;
  ok: boolean;
}

const NOTHING: Outcome = { big: "–", unit: "", lines: [], copy: "", ok: false };

function evaluate(c: TimecalcConfig): Outcome {
  if (c.mode === "sum") {
    const filled = (Array.isArray(c.lines) ? c.lines : []).filter((line) => line.trim() !== "");
    const values = filled.map(parseDuration);
    const good = values.filter((v): v is number => v !== null);
    const bad = values.length - good.length;
    if (good.length === 0) return { ...NOTHING, lines: ["Schreib Zeiten wie 1:30, 2h 15m oder 45."] };
    const total = good.reduce((a, b) => a + b, 0);
    const lines = [wordsText(total), hoursText(total)];
    if (total >= 1440) lines.push(`${Math.floor(total / 1440)} Tag${total >= 2880 ? "e" : ""} ${wordsText(total % 1440)}`);
    if (bad > 0) lines.push(bad === 1 ? "Eine Zeile verstehe ich nicht." : `${bad} Zeilen verstehe ich nicht.`);
    return { big: durText(total), unit: "Std.", lines, copy: durText(total), ok: true };
  }
  if (c.mode === "diff") {
    const from = parseClock(c.from);
    const to = parseClock(c.to);
    if (from === null || to === null) return { ...NOTHING, lines: ["Gib zwei Uhrzeiten an, zum Beispiel 08:00 und 16:30."] };
    const span = (((to - from) % 1440) + 1440) % 1440;
    const pause = Math.max(0, Number.isFinite(c.pause) ? c.pause : 0);
    const net = span - pause;
    const lines = [`${clockText(from)} → ${clockText(to)}${to < from ? " (über Mitternacht)" : ""}`];
    if (pause > 0) lines.push(`${wordsText(span)} minus ${pause} Min. Pause`);
    lines.push(`${wordsText(net)} · ${hoursText(net)}`);
    return { big: durText(net), unit: "Std.", lines, copy: durText(net), ok: true };
  }
  const start = parseClock(c.start);
  const dur = parseDuration(c.dur);
  if (start === null || dur === null) return { ...NOTHING, lines: ["Gib eine Uhrzeit und eine Dauer an, zum Beispiel 09:00 und 1:30."] };
  const total = start + dur;
  const days = Math.floor(total / 1440);
  const lines = [`${clockText(start)} ${dur < 0 ? "−" : "+"} ${durText(Math.abs(dur))} Std.`];
  if (days === 1) lines.push("am nächsten Tag");
  else if (days > 1) lines.push(`${days} Tage später`);
  else if (days === -1) lines.push("am Vortag");
  else if (days < -1) lines.push(`${-days} Tage früher`);
  return { big: clockText(total), unit: "Uhr", lines, copy: clockText(total), ok: true };
}

const withDefaults = (config: TimecalcConfig): TimecalcConfig => ({ ...TIMECALC_DEFAULTS, ...config });

function TimecalcTile({ config, size }: DockWidgetProps<TimecalcConfig>) {
  const result = evaluate(withDefaults(config));
  if (size === "s" || !result.ok) {
    return (
      <TileBox className="pk-countries-timecalc-tile">
        {result.ok ? (
          <b className="nova-w-big pk-countries-timecalc-num" data-long={result.big.length > 5 || undefined}>
            {result.big}
          </b>
        ) : (
          <span className="pk-countries-timecalc-badge" data-tone="amber" aria-hidden>
            <Hourglass size="1.3em" />
          </span>
        )}
      </TileBox>
    );
  }
  return (
    <TileBox className="pk-countries-timecalc-tile">
      <span className="pk-countries-timecalc-badge" data-tone="amber" aria-hidden>
        <Hourglass size="1.3em" />
      </span>
      <span className="nova-w-stack">
        <b className="nova-w-big pk-countries-timecalc-num">
          {result.big} <small>{result.unit}</small>
        </b>
        {size === "l" && <span className="nova-w-small">{result.lines[0]}</span>}
      </span>
    </TileBox>
  );
}

function TimecalcCard({ config, setConfig, preview, keyboard }: DockWidgetProps<TimecalcConfig>) {
  const [draft, setDraft] = useState<TimecalcConfig>(() => withDefaults(config));
  const [copied, setCopied] = useState(false);
  const pending = useRef<Partial<TimecalcConfig>>({});
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const saveRef = useRef(setConfig);
  saveRef.current = setConfig;
  // Typing is kept a moment after the last key, not with every one.
  const flush = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    const patch = pending.current;
    pending.current = {};
    if (Object.keys(patch).length > 0) saveRef.current(patch);
  }, []);
  useEffect(() => flush, [flush]);
  useEffect(() => () => keyboard(false), [keyboard]);
  const update = (patch: Partial<TimecalcConfig>) => {
    setDraft((now) => ({ ...now, ...patch }));
    if (preview) return;
    pending.current = { ...pending.current, ...patch };
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(flush, 500);
  };
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const result = evaluate(draft);
  const copy = async () => {
    if (preview || !result.copy) return;
    if (await copyText(result.copy, keyboard)) {
      setCopied(true);
      setTimeout(() => setCopied(false), 1200);
    }
  };
  const nowClock = () => {
    const at = new Date();
    return clockText(at.getHours() * 60 + at.getMinutes());
  };
  const setField = (key: "from" | "to" | "start", text: string) => update(key === "from" ? { from: text } : key === "to" ? { to: text } : { start: text });
  const clockField = (label: string, key: "from" | "to" | "start") => {
    const value = draft[key];
    const valid = value.trim() === "" || parseClock(value) !== null;
    return (
      <label className="pk-countries-timecalc-field">
        <span>{label}</span>
        <span className="pk-countries-timecalc-input">
          <input
            value={value}
            maxLength={8}
            inputMode="numeric"
            placeholder="08:00"
            aria-label={label}
            aria-invalid={!valid || undefined}
            onPointerDown={takeKeys}
            onFocus={(event) => {
              takeKeys();
              event.target.select();
            }}
            onBlur={() => {
              const minutes = parseClock(value);
              if (minutes !== null && clockText(minutes) !== value) setField(key, clockText(minutes));
            }}
            onChange={(event) => setField(key, event.target.value)}
          />
          <button type="button" className="pk-countries-timecalc-now" title="Jetzt" aria-label={`${label}: jetzt`} onClick={() => setField(key, nowClock())}>
            Jetzt
          </button>
        </span>
      </label>
    );
  };
  const durationField = (label: string, value: string, placeholder: string, onChange: (text: string) => void) => (
    <span className="pk-countries-timecalc-input" data-solo>
      <input
        value={value}
        maxLength={16}
        placeholder={placeholder}
        aria-label={label}
        aria-invalid={(value.trim() !== "" && parseDuration(value) === null) || undefined}
        onPointerDown={takeKeys}
        onFocus={(event) => {
          takeKeys();
          event.target.select();
        }}
        onChange={(event) => onChange(event.target.value)}
      />
      <small>{value.trim() === "" ? "" : parseDuration(value) === null ? "?" : durText(parseDuration(value) ?? 0)}</small>
    </span>
  );
  const lines = draft.lines;
  return (
    <div className="nova-w-card pk-countries-timecalc-card">
      <CardHead icon={Hourglass} title="Zeitrechner" />
      <Chips label="Rechnung" value={draft.mode} options={CALC_MODES} onChange={(mode) => update({ mode })} />
      <div className="pk-countries-timecalc-result" data-ok={result.ok || undefined}>
        <span className="pk-countries-timecalc-result-main">
          <output aria-live="polite" key={result.big}>
            {result.big}
          </output>
          <small>{result.unit}</small>
        </span>
        <ul>
          {result.lines.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
        <button type="button" className="nova-w-icon-btn" aria-label="Ergebnis kopieren" title="Ergebnis kopieren" disabled={!result.copy} onClick={() => void copy()}>
          {copied ? <Check size={12} /> : <Copy size={12} />}
        </button>
      </div>
      {draft.mode === "sum" && (
        <>
          <div className="pk-countries-timecalc-rows">
            {lines.map((line, index) => (
              <div className="pk-countries-timecalc-row" key={index}>
                <i aria-hidden>{index === 0 ? "" : "+"}</i>
                {durationField(`Zeile ${index + 1}`, line, "1:30 oder 2h 15m", (text) => update({ lines: lines.map((l, i) => (i === index ? text : l)) }))}
                <button type="button" className="nova-w-icon-btn" aria-label={`Zeile ${index + 1} entfernen`} title="Entfernen" disabled={lines.length <= 1} onClick={() => update({ lines: lines.filter((_, i) => i !== index) })}>
                  <X size={12} />
                </button>
              </div>
            ))}
          </div>
          <Btn wide label="Zeile hinzufügen" disabled={lines.length >= MAX_LINES} onClick={() => update({ lines: [...lines, ""] })}>
            <Plus size={14} /> Zeile
          </Btn>
        </>
      )}
      {draft.mode === "diff" && (
        <>
          <div className="pk-countries-timecalc-pair">
            {clockField("Von", "from")}
            {clockField("Bis", "to")}
          </div>
          <Stepper label="Pause" value={draft.pause} min={0} max={240} step={5} format={(v) => `${v} Min.`} onChange={(pause) => update({ pause })} />
        </>
      )}
      {draft.mode === "plus" && (
        <div className="pk-countries-timecalc-pair">
          {clockField("Start", "start")}
          <label className="pk-countries-timecalc-field">
            <span>Dauer (− geht auch)</span>
            {durationField("Dauer", draft.dur, "1:30", (text) => update({ dur: text }))}
          </label>
        </div>
      )}
    </div>
  );
}

export const timecalcWidget = defineWidget<TimecalcConfig>({
  kind: "timecalc",
  name: "Zeitrechner",
  description: "Stunden und Minuten addieren, die Differenz zweier Uhrzeiten oder eine Uhrzeit plus Dauer.",
  category: "work",
  icon: Hourglass,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: TIMECALC_DEFAULTS,
  keywords: "zeit rechnen addieren summe differenz arbeitszeit stunden minuten pause uhrzeit dauer subtrahieren rechner",
  cardWidth: 320,
  Tile: TimecalcTile,
  Card: TimecalcCard,
});
