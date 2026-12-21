import { Atom, Calendar, Check, ChevronLeft, ChevronRight, Copy, Pin, Search, Sigma } from "lucide-react";
import { type CSSProperties, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { copyText, useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./periodic-constants.css";

// Periodensystem (118 Elemente zum Suchen, mit Steckbrief) und Naturkonstanten (Lichtgeschwindigkeit
// & Co. zum Kopieren). Both only read; nothing here calls the PC. The tiles hold still: the element
// of the day changes with the date, so one slow tick is enough.

const POLITE = (flag: boolean) => (flag ? true : undefined);

/** The dock takes the keyboard while a search is focused and gives it back. */
function useSearchKeys(keyboard: (on: boolean) => void, preview: boolean) {
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );
  return {
    onFocus: () => {
      if (!preview) keyboard(true);
    },
    onBlur: () => {
      if (!preview) keyboard(false);
    },
  };
}

/** A short "copied" flag that clears itself (and does not outlive the card). */
function useCopied(): [string | null, (id: string) => void] {
  const [id, setId] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  return [
    id,
    (next) => {
      setId(next);
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setId(null), 1400);
    },
  ];
}

// ---------------------------------------------------------------------------
// Periodensystem
// ---------------------------------------------------------------------------

/** Symbol | German name | atomic mass (u; for the unstable ones the longest-lived isotope). */
const ELEMENT_ROWS =
  "H|Wasserstoff|1.008;He|Helium|4.0026;Li|Lithium|6.94;Be|Beryllium|9.0122;B|Bor|10.81;C|Kohlenstoff|12.011;N|Stickstoff|14.007;O|Sauerstoff|15.999;F|Fluor|18.998;Ne|Neon|20.18;" +
  "Na|Natrium|22.99;Mg|Magnesium|24.305;Al|Aluminium|26.982;Si|Silicium|28.085;P|Phosphor|30.974;S|Schwefel|32.06;Cl|Chlor|35.45;Ar|Argon|39.95;K|Kalium|39.098;Ca|Calcium|40.078;" +
  "Sc|Scandium|44.956;Ti|Titan|47.867;V|Vanadium|50.942;Cr|Chrom|51.996;Mn|Mangan|54.938;Fe|Eisen|55.845;Co|Cobalt|58.933;Ni|Nickel|58.693;Cu|Kupfer|63.546;Zn|Zink|65.38;" +
  "Ga|Gallium|69.723;Ge|Germanium|72.63;As|Arsen|74.922;Se|Selen|78.971;Br|Brom|79.904;Kr|Krypton|83.798;Rb|Rubidium|85.468;Sr|Strontium|87.62;Y|Yttrium|88.906;Zr|Zirconium|91.224;" +
  "Nb|Niob|92.906;Mo|Molybdän|95.95;Tc|Technetium|98;Ru|Ruthenium|101.07;Rh|Rhodium|102.91;Pd|Palladium|106.42;Ag|Silber|107.87;Cd|Cadmium|112.41;In|Indium|114.82;Sn|Zinn|118.71;" +
  "Sb|Antimon|121.76;Te|Tellur|127.6;I|Iod|126.9;Xe|Xenon|131.29;Cs|Caesium|132.91;Ba|Barium|137.33;La|Lanthan|138.91;Ce|Cer|140.12;Pr|Praseodym|140.91;Nd|Neodym|144.24;" +
  "Pm|Promethium|145;Sm|Samarium|150.36;Eu|Europium|151.96;Gd|Gadolinium|157.25;Tb|Terbium|158.93;Dy|Dysprosium|162.5;Ho|Holmium|164.93;Er|Erbium|167.26;Tm|Thulium|168.93;Yb|Ytterbium|173.05;" +
  "Lu|Lutetium|174.97;Hf|Hafnium|178.49;Ta|Tantal|180.95;W|Wolfram|183.84;Re|Rhenium|186.21;Os|Osmium|190.23;Ir|Iridium|192.22;Pt|Platin|195.08;Au|Gold|196.97;Hg|Quecksilber|200.59;" +
  "Tl|Thallium|204.38;Pb|Blei|207.2;Bi|Bismut|208.98;Po|Polonium|209;At|Astat|210;Rn|Radon|222;Fr|Francium|223;Ra|Radium|226;Ac|Actinium|227;Th|Thorium|232.04;" +
  "Pa|Protactinium|231.04;U|Uran|238.03;Np|Neptunium|237;Pu|Plutonium|244;Am|Americium|243;Cm|Curium|247;Bk|Berkelium|247;Cf|Californium|251;Es|Einsteinium|252;Fm|Fermium|257;" +
  "Md|Mendelevium|258;No|Nobelium|259;Lr|Lawrencium|266;Rf|Rutherfordium|267;Db|Dubnium|268;Sg|Seaborgium|269;Bh|Bohrium|270;Hs|Hassium|277;Mt|Meitnerium|278;Ds|Darmstadtium|281;" +
  "Rg|Roentgenium|282;Cn|Copernicium|285;Nh|Nihonium|286;Fl|Flerovium|289;Mc|Moscovium|290;Lv|Livermorium|293;Ts|Tenness|294;Og|Oganesson|294";

interface Element {
  z: number;
  sym: string;
  name: string;
  mass: number;
}

const ELEMENTS: readonly Element[] = ELEMENT_ROWS.split(";").map((row, i) => {
  const [sym = "", name = "", mass = "0"] = row.split("|");
  return { z: i + 1, sym, name, mass: Number(mass) };
});

type Family = "alkali" | "erdalkali" | "transition" | "post" | "metalloid" | "nonmetal" | "halogen" | "noble" | "lanthanide" | "actinide";

const FAMILIES: Record<Family, { label: string; color: string }> = {
  alkali: { label: "Alkalimetall", color: "#fb7185" },
  erdalkali: { label: "Erdalkalimetall", color: "#fb923c" },
  transition: { label: "Übergangsmetall", color: "#facc15" },
  post: { label: "Metall", color: "#4ade80" },
  metalloid: { label: "Halbmetall", color: "#2dd4bf" },
  nonmetal: { label: "Nichtmetall", color: "#38bdf8" },
  halogen: { label: "Halogen", color: "#818cf8" },
  noble: { label: "Edelgas", color: "#c084fc" },
  lanthanide: { label: "Lanthanoid", color: "#f472b6" },
  actinide: { label: "Actinoid", color: "#e879f9" },
};

const FAMILY_LEGEND: readonly Family[] = ["alkali", "erdalkali", "transition", "post", "metalloid", "nonmetal", "halogen", "noble", "lanthanide", "actinide"];

const FAMILY_SETS: readonly (readonly [Family, readonly number[]])[] = [
  ["alkali", [3, 11, 19, 37, 55, 87]],
  ["erdalkali", [4, 12, 20, 38, 56, 88]],
  ["halogen", [9, 17, 35, 53, 85, 117]],
  ["noble", [2, 10, 18, 36, 54, 86, 118]],
  ["nonmetal", [1, 6, 7, 8, 15, 16, 34]],
  ["metalloid", [5, 14, 32, 33, 51, 52]],
  ["post", [13, 31, 49, 50, 81, 82, 83, 84, 113, 114, 115, 116]],
];

function familyOf(z: number): Family {
  for (const [family, list] of FAMILY_SETS) if (list.includes(z)) return family;
  if (z >= 57 && z <= 71) return "lanthanide";
  if (z >= 89 && z <= 103) return "actinide";
  return "transition";
}

const GASES = [1, 2, 7, 8, 9, 10, 17, 18, 36, 54, 86];
const LIQUIDS = [35, 80];

function stateOf(z: number): string {
  if (GASES.includes(z)) return "gasförmig";
  if (LIQUIDS.includes(z)) return "flüssig";
  if (z >= 104 || z === 85 || z === 87) return "unbekannt";
  return "fest";
}

/** No stable isotope at all. */
const radioactive = (z: number) => z === 43 || z === 61 || z >= 84;

const PERIOD_ENDS = [2, 10, 18, 36, 54, 86, 118];
const periodOf = (z: number) => PERIOD_ENDS.findIndex((end) => z <= end) + 1;

/** Where an element sits in the table: row 1–7 as usual, 9 and 10 for the f-block underneath. */
function placeOf(z: number): { row: number; col: number; f: boolean } {
  const period = periodOf(z);
  if (z === 1) return { row: 1, col: 1, f: false };
  if (z === 2) return { row: 1, col: 18, f: false };
  if (period === 2 || period === 3) {
    const i = z - (period === 2 ? 3 : 11);
    return { row: period, col: i < 2 ? i + 1 : i + 11, f: false };
  }
  if (period === 4 || period === 5) return { row: period, col: z - (period === 4 ? 19 : 37) + 1, f: false };
  const start = period === 6 ? 55 : 87;
  const f = period === 6 ? 57 : 89;
  if (z < f) return { row: period, col: z - start + 1, f: false };
  if (z < f + 15) return { row: period === 6 ? 9 : 10, col: z - f + 3, f: true };
  return { row: period, col: z - (f + 15) + 4, f: false };
}

const groupText = (z: number) => {
  const place = placeOf(z);
  return place.f ? "f-Block" : String(place.col);
};

const massText = (e: Element) => (radioactive(e.z) ? `(${e.mass})` : String(e.mass).replace(".", ","));

/** Everything the search looks at, lower case. */
function matches(e: Element, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return false;
  if (String(e.z) === q || e.sym.toLowerCase() === q) return true;
  if (q.length < 2) return e.name.toLowerCase().startsWith(q);
  return e.name.toLowerCase().includes(q) || FAMILIES[familyOf(e.z)].label.toLowerCase().includes(q) || stateOf(e.z).includes(q);
}

/** The element of the day: the same all day, a new one at midnight. */
function elementOfDay(now: number): Element {
  const at = new Date(now);
  const day = Math.floor(Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()) / 86_400_000);
  return ELEMENTS[((day % ELEMENTS.length) + ELEMENTS.length) % ELEMENTS.length] ?? (ELEMENTS[0] as Element);
}

const elementAt = (z: number): Element | null => ELEMENTS[z - 1] ?? null;

interface PeriodicConfig {
  /** Atomic number shown in the bar; 0 = the element of the day. */
  pick: number;
}
const PERIODIC_DEFAULTS: PeriodicConfig = { pick: 0 };

function shownElement(config: Partial<PeriodicConfig>, now: number): { element: Element; daily: boolean } {
  const picked = typeof config.pick === "number" ? elementAt(Math.round(config.pick)) : null;
  return picked ? { element: picked, daily: false } : { element: elementOfDay(now), daily: true };
}

function ElementGlyph({ element, number = true }: { element: Element; number?: boolean }) {
  return (
    <span className="pk-periodic-constants-glyph" style={{ "--pk": FAMILIES[familyOf(element.z)].color } as CSSProperties}>
      {number && <small>{element.z}</small>}
      <b>{element.sym}</b>
    </span>
  );
}

function PeriodicTile({ config, size, preview }: DockWidgetProps<PeriodicConfig>) {
  const now = useNow(3_600_000, !preview);
  const { element, daily } = shownElement(config, preview ? Date.UTC(2026, 11, 17, 12) : now);
  const family = FAMILIES[familyOf(element.z)];
  return (
    <TileBox className="pk-periodic-constants-tile">
      <ElementGlyph element={element} />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{element.name}</b>
          <span className="nova-w-small pk-periodic-constants-tile-value">{size === "l" ? `Nr. ${element.z} · ${family.label}` : daily ? "Element des Tages" : `${massText(element)} u`}</span>
          {size === "l" && <span className="nova-w-small pk-periodic-constants-tile-value">{daily ? "Element des Tages · " : ""}{massText(element)} u</span>}
        </span>
      )}
    </TileBox>
  );
}

function PeriodicCard({ config, setConfig, preview, keyboard }: DockWidgetProps<PeriodicConfig>) {
  const now = useNow(3_600_000, false);
  const pick = typeof config.pick === "number" ? Math.round(config.pick) : 0;
  const start = shownElement(config, preview ? Date.UTC(2026, 11, 17, 12) : now).element;
  const [selected, setSelected] = useState(start.z);
  const [query, setQuery] = useState("");
  const [copied, markCopied] = useCopied();
  const keys = useSearchKeys(keyboard, preview);
  const hits = useMemo(() => new Set(ELEMENTS.filter((e) => matches(e, query)).map((e) => e.z)), [query]);
  const searching = query.trim().length > 0;
  const element = elementAt(selected) ?? start;
  const family = FAMILIES[familyOf(element.z)];
  const neutrons = Math.max(0, Math.round(element.mass) - element.z);
  const pinned = pick === element.z;
  const go = (step: number) => setSelected((z) => ((z - 1 + step + ELEMENTS.length) % ELEMENTS.length) + 1);
  const firstHit = ELEMENTS.find((e) => hits.has(e.z));
  const copy = async () => {
    if (preview) return;
    const text = `${element.name} (${element.sym}) · Ordnungszahl ${element.z} · Atommasse ${massText(element)} u`;
    if (await copyText(text, keyboard)) markCopied("element");
  };
  const facts: readonly [string, ReactNode][] = [
    ["Ordnungszahl", element.z],
    ["Atommasse", `${massText(element)} u`],
    ["Zustand 20 °C", stateOf(element.z)],
    ["Periode", periodOf(element.z)],
    ["Gruppe", groupText(element.z)],
    ["Neutronen", `≈ ${neutrons}`],
  ];
  return (
    <div className="nova-w-card" style={{ "--pk": family.color } as CSSProperties}>
      <CardHead icon={Atom} title="Periodensystem">
        <span className="nova-w-small">118 Elemente</span>
      </CardHead>
      <label className="pk-periodic-constants-search">
        <Search size={14} aria-hidden />
        <input
          type="text"
          value={query}
          placeholder="Name, Symbol oder Nummer"
          aria-label="Element suchen"
          spellCheck={false}
          autoComplete="off"
          {...keys}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && firstHit) setSelected(firstHit.z);
            if (event.key === "Escape" && query) {
              event.stopPropagation();
              setQuery("");
            }
          }}
        />
      </label>
      <div className="pk-periodic-constants-table" role="group" aria-label="Elemente">
        <div className="pk-periodic-constants-hint" aria-hidden>
          {FAMILY_LEGEND.map((key) => (
            <span key={key} className="pk-periodic-constants-legend-item" style={{ "--pk": FAMILIES[key].color } as CSSProperties}>
              <i />
              {FAMILIES[key].label}
            </span>
          ))}
        </div>
        {ELEMENTS.map((e) => {
          const at = placeOf(e.z);
          return (
            <button
              key={e.z}
              type="button"
              className="pk-periodic-constants-cell"
              data-sel={POLITE(e.z === selected)}
              data-hit={POLITE(searching && hits.has(e.z))}
              data-dim={POLITE(searching && !hits.has(e.z))}
              aria-label={`${e.name}, Ordnungszahl ${e.z}`}
              aria-pressed={e.z === selected}
              title={`${e.z} · ${e.name}`}
              style={{ gridRow: at.row, gridColumn: at.col, "--pk": FAMILIES[familyOf(e.z)].color } as CSSProperties}
              onClick={() => setSelected(e.z)}
            >
              {e.sym}
            </button>
          );
        })}
      </div>
      <div className="pk-periodic-constants-detail" key={element.z}>
        <ElementGlyph element={element} />
        <span className="pk-periodic-constants-title">
          <strong>{element.name}</strong>
          <span>
            {family.label}
            {radioactive(element.z) ? " · radioaktiv" : ""}
          </span>
        </span>
        <span className="pk-periodic-constants-nav">
          <button type="button" className="pk-periodic-constants-icon" aria-label="Vorheriges Element" title="Vorheriges Element" onClick={() => go(-1)}>
            <ChevronLeft size={15} />
          </button>
          <button type="button" className="pk-periodic-constants-icon" aria-label="Nächstes Element" title="Nächstes Element" onClick={() => go(1)}>
            <ChevronRight size={15} />
          </button>
        </span>
      </div>
      <dl className="pk-periodic-constants-facts">
        {facts.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <div className="pk-periodic-constants-actions">
        <Btn wide tone="primary" onClick={() => void copy()}>
          {copied === "element" ? <Check size={14} strokeWidth={3} /> : <Copy size={14} />}
          {copied === "element" ? "Kopiert" : "Steckbrief kopieren"}
        </Btn>
        <Btn wide label={pinned ? "Wieder das Element des Tages zeigen" : "Dieses Element in der Leiste zeigen"} onClick={() => setConfig({ pick: pinned ? 0 : element.z })}>
          {pinned ? <Calendar size={14} /> : <Pin size={14} />}
          {pinned ? "Element des Tages" : "In der Leiste"}
        </Btn>
      </div>
    </div>
  );
}

export const periodicWidget = defineWidget<PeriodicConfig>({
  kind: "periodic",
  name: "Periodensystem",
  description: "Alle 118 Elemente zum Suchen – mit Steckbrief, Atommasse und dem Element des Tages in der Leiste.",
  category: "learn",
  icon: Atom,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: PERIODIC_DEFAULTS,
  keywords: "periodensystem element chemie atom ordnungszahl atommasse symbol edelgas metall schule lernen steckbrief",
  cardWidth: 560,
  Tile: PeriodicTile,
  Card: PeriodicCard,
});

// ---------------------------------------------------------------------------
// Naturkonstanten
// ---------------------------------------------------------------------------

type ConstGroup = "general" | "particle" | "heat" | "space" | "math";

interface Constant {
  id: string;
  /** "m_e" shows as m with a small e. */
  sym: string;
  name: string;
  /** The digits before the exponent, with a dot (no thousands marks). */
  mant: string;
  exp: number;
  unit: string;
  /** Fixed by definition, not measured. */
  exact?: boolean;
  group: ConstGroup;
}

const CONST_GROUPS: readonly { value: ConstGroup | "all"; label: string }[] = [
  { value: "all", label: "Alle" },
  { value: "general", label: "Physik" },
  { value: "particle", label: "Teilchen" },
  { value: "heat", label: "Wärme" },
  { value: "space", label: "Weltall" },
  { value: "math", label: "Mathe" },
];

const GROUP_COLORS: Record<ConstGroup, string> = {
  general: "#60a5fa",
  particle: "#f472b6",
  heat: "#fb923c",
  space: "#a78bfa",
  math: "#4ade80",
};

const CONSTANTS: readonly Constant[] = [
  { id: "c", sym: "c", name: "Lichtgeschwindigkeit", mant: "299792458", exp: 0, unit: "m/s", exact: true, group: "general" },
  { id: "h", sym: "h", name: "Plancksches Wirkungsquantum", mant: "6.62607015", exp: -34, unit: "J·s", exact: true, group: "general" },
  { id: "hbar", sym: "ħ", name: "Reduziertes Wirkungsquantum", mant: "1.054571817", exp: -34, unit: "J·s", group: "general" },
  { id: "G", sym: "G", name: "Gravitationskonstante", mant: "6.6743", exp: -11, unit: "m³/(kg·s²)", group: "general" },
  { id: "g", sym: "g", name: "Normfallbeschleunigung", mant: "9.80665", exp: 0, unit: "m/s²", exact: true, group: "general" },
  { id: "alpha", sym: "α", name: "Feinstrukturkonstante", mant: "7.2973525693", exp: -3, unit: "", group: "general" },
  { id: "eps0", sym: "ε_0", name: "Elektrische Feldkonstante", mant: "8.8541878128", exp: -12, unit: "F/m", group: "general" },
  { id: "mu0", sym: "μ_0", name: "Magnetische Feldkonstante", mant: "1.25663706212", exp: -6, unit: "N/A²", group: "general" },
  { id: "e", sym: "e", name: "Elementarladung", mant: "1.602176634", exp: -19, unit: "C", exact: true, group: "particle" },
  { id: "me", sym: "m_e", name: "Elektronenmasse", mant: "9.1093837015", exp: -31, unit: "kg", group: "particle" },
  { id: "mp", sym: "m_p", name: "Protonenmasse", mant: "1.67262192369", exp: -27, unit: "kg", group: "particle" },
  { id: "mn", sym: "m_n", name: "Neutronenmasse", mant: "1.67492749804", exp: -27, unit: "kg", group: "particle" },
  { id: "u", sym: "u", name: "Atomare Masseneinheit", mant: "1.6605390666", exp: -27, unit: "kg", group: "particle" },
  { id: "NA", sym: "N_A", name: "Avogadro-Konstante", mant: "6.02214076", exp: 23, unit: "1/mol", exact: true, group: "particle" },
  { id: "a0", sym: "a_0", name: "Bohrscher Radius", mant: "5.29177210903", exp: -11, unit: "m", group: "particle" },
  { id: "Rinf", sym: "R∞", name: "Rydberg-Konstante", mant: "10973731.56816", exp: 0, unit: "1/m", group: "particle" },
  { id: "kB", sym: "k_B", name: "Boltzmann-Konstante", mant: "1.380649", exp: -23, unit: "J/K", exact: true, group: "heat" },
  { id: "R", sym: "R", name: "Universelle Gaskonstante", mant: "8.314462618", exp: 0, unit: "J/(mol·K)", group: "heat" },
  { id: "sigma", sym: "σ", name: "Stefan-Boltzmann-Konstante", mant: "5.670374419", exp: -8, unit: "W/(m²·K⁴)", group: "heat" },
  { id: "F", sym: "F", name: "Faraday-Konstante", mant: "96485.33212", exp: 0, unit: "C/mol", group: "heat" },
  { id: "T0", sym: "T_0", name: "Nullpunkt der Celsius-Skala", mant: "273.15", exp: 0, unit: "K", exact: true, group: "heat" },
  { id: "atm", sym: "atm", name: "Normdruck", mant: "101325", exp: 0, unit: "Pa", exact: true, group: "heat" },
  { id: "Vm", sym: "V_m", name: "Molares Normvolumen idealer Gase", mant: "22.41396954", exp: 0, unit: "l/mol", group: "heat" },
  { id: "AU", sym: "AE", name: "Astronomische Einheit", mant: "149597870700", exp: 0, unit: "m", exact: true, group: "space" },
  { id: "ly", sym: "ly", name: "Lichtjahr", mant: "9460730472580800", exp: 0, unit: "m", exact: true, group: "space" },
  { id: "pc", sym: "pc", name: "Parsec", mant: "3.0856775814914", exp: 16, unit: "m", group: "space" },
  { id: "Merde", sym: "M_Erde", name: "Erdmasse", mant: "5.9722", exp: 24, unit: "kg", group: "space" },
  { id: "Rerde", sym: "R_Erde", name: "Mittlerer Erdradius", mant: "6.371", exp: 6, unit: "m", group: "space" },
  { id: "Msonne", sym: "M_Sonne", name: "Sonnenmasse", mant: "1.9885", exp: 30, unit: "kg", group: "space" },
  { id: "pi", sym: "π", name: "Kreiszahl Pi", mant: "3.14159265358979", exp: 0, unit: "", group: "math" },
  { id: "euler", sym: "e", name: "Eulersche Zahl", mant: "2.71828182845905", exp: 0, unit: "", group: "math" },
  { id: "phi", sym: "φ", name: "Goldener Schnitt", mant: "1.61803398874989", exp: 0, unit: "", group: "math" },
  { id: "sqrt2", sym: "√2", name: "Wurzel aus 2", mant: "1.4142135623731", exp: 0, unit: "", group: "math" },
  { id: "ln2", sym: "ln 2", name: "Natürlicher Logarithmus von 2", mant: "0.693147180559945", exp: 0, unit: "", group: "math" },
];

const SUPER: Record<string, string> = { "-": "⁻", "0": "⁰", "1": "¹", "2": "²", "3": "³", "4": "⁴", "5": "⁵", "6": "⁶", "7": "⁷", "8": "⁸", "9": "⁹" };
const superscript = (n: number) => [...String(n)].map((ch) => SUPER[ch] ?? ch).join("");

/** "299792458" -> "299 792 458" (thin spaces); decimals stay as they are. */
function groupDigits(mant: string): string {
  const [whole = "", fraction] = mant.split(".");
  const grouped = whole.length > 5 ? whole.replace(/\B(?=(\d{3})+(?!\d))/g, "\u202f") : whole;
  return fraction === undefined ? grouped : `${grouped},${fraction}`;
}

/** For reading: 6,62607015 × 10⁻³⁴. */
const valueText = (c: Constant) => `${groupDigits(c.mant)}${c.exp ? ` × 10${superscript(c.exp)}` : ""}`;
/** For pasting into code: 6.62607015e-34. */
const plainText = (c: Constant) => `${c.mant}${c.exp ? `e${c.exp}` : ""}`;

type CopyMode = "plain" | "full";

interface ConstantsConfig {
  /** The constant shown in the bar. */
  pin: string;
  copyAs: CopyMode;
}
const CONSTANTS_DEFAULTS: ConstantsConfig = { pin: "c", copyAs: "plain" };

const copyValue = (c: Constant, mode: CopyMode) => (mode === "plain" ? plainText(c) : `${valueText(c)}${c.unit ? ` ${c.unit}` : ""}`);

/** The symbol with its index small: m_e -> m, e. */
function Sym({ sym }: { sym: string }) {
  const [base = "", sub] = sym.split("_");
  return (
    <b data-long={POLITE(sym.length > 3)}>
      {base}
      {sub && <sub>{sub}</sub>}
    </b>
  );
}

function ValueText({ c }: { c: Constant }) {
  return (
    <>
      {groupDigits(c.mant)}
      {c.exp ? (
        <>
          {" × 10"}
          <sup>{c.exp}</sup>
        </>
      ) : null}
    </>
  );
}

function ConstantGlyph({ c }: { c: Constant }) {
  return (
    <span className="pk-periodic-constants-glyph" style={{ "--pk": GROUP_COLORS[c.group] } as CSSProperties}>
      <Sym sym={c.sym} />
    </span>
  );
}

function pinnedConstant(config: Partial<ConstantsConfig>): Constant {
  return CONSTANTS.find((c) => c.id === config.pin) ?? (CONSTANTS[0] as Constant);
}

function ConstantsTile({ config, size }: DockWidgetProps<ConstantsConfig>) {
  const c = pinnedConstant(config);
  return (
    <TileBox className="pk-periodic-constants-tile">
      <ConstantGlyph c={c} />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{size === "l" ? c.name : <ValueText c={c} />}</b>
          <span className="nova-w-small pk-periodic-constants-tile-value">{size === "l" ? <><ValueText c={c} /> {c.unit}</> : c.unit || c.name}</span>
        </span>
      )}
    </TileBox>
  );
}

function ConstantsCard({ config, setConfig, preview, keyboard }: DockWidgetProps<ConstantsConfig>) {
  const mode: CopyMode = config.copyAs === "full" ? "full" : "plain";
  const pin = pinnedConstant(config).id;
  const [group, setGroup] = useState<ConstGroup | "all">("all");
  const [query, setQuery] = useState("");
  const [copied, markCopied] = useCopied();
  const keys = useSearchKeys(keyboard, preview);
  const q = query.trim().toLowerCase();
  const list = CONSTANTS.filter((c) => (group === "all" || c.group === group) && (!q || c.name.toLowerCase().includes(q) || c.sym.replace("_", "").toLowerCase().includes(q) || c.unit.toLowerCase().includes(q) || c.id.toLowerCase() === q));
  const copy = async (c: Constant) => {
    if (preview) return;
    if (await copyText(copyValue(c, mode), keyboard)) markCopied(c.id);
  };
  return (
    <div className="nova-w-card">
      <CardHead icon={Sigma} title="Naturkonstanten">
        <span className="nova-w-small">{list.length} von {CONSTANTS.length}</span>
      </CardHead>
      <label className="pk-periodic-constants-search">
        <Search size={14} aria-hidden />
        <input type="text" value={query} placeholder="Konstante suchen" aria-label="Konstante suchen" spellCheck={false} autoComplete="off" {...keys} onChange={(event) => setQuery(event.target.value)} />
      </label>
      <Chips label="Bereich" value={group} options={CONST_GROUPS} onChange={setGroup} />
      <ul className="pk-periodic-constants-list">
        {list.map((c) => (
          <li key={c.id} className="pk-periodic-constants-row">
            <button type="button" className="pk-periodic-constants-copy" data-done={POLITE(copied === c.id)} aria-label={`${c.name} kopieren`} title={`${copyValue(c, mode)} kopieren`} onClick={() => void copy(c)}>
              <ConstantGlyph c={c} />
              <span className="pk-periodic-constants-text">
                <span>
                  {c.name}
                  {c.exact && <em>exakt</em>}
                </span>
                <b>
                  <ValueText c={c} />
                  {c.unit && <i>{c.unit}</i>}
                </b>
              </span>
              {copied === c.id ? <Check size={15} strokeWidth={3} /> : <Copy size={14} />}
            </button>
            <button type="button" className="pk-periodic-constants-icon" data-on={POLITE(pin === c.id)} aria-label={pin === c.id ? "In der Leiste gezeigt" : "In der Leiste zeigen"} title={pin === c.id ? "In der Leiste gezeigt" : "In der Leiste zeigen"} aria-pressed={pin === c.id} onClick={() => setConfig({ pin: c.id })}>
              <Pin size={14} />
            </button>
          </li>
        ))}
        {list.length === 0 && <li className="pk-periodic-constants-empty">Nichts gefunden.</li>}
      </ul>
      <div className="pk-periodic-constants-mode">
        <span>Kopieren als</span>
        <Chips
          label="Kopierformat"
          value={mode}
          options={[
            { value: "plain", label: "Zahl (6.6e-34)" },
            { value: "full", label: "Mit Einheit" },
          ]}
          onChange={(copyAs) => setConfig({ copyAs })}
        />
      </div>
    </div>
  );
}

export const constantsWidget = defineWidget<ConstantsConfig>({
  kind: "constants",
  name: "Naturkonstanten",
  description: "Lichtgeschwindigkeit, Planck, Avogadro & Co. – ein Klick kopiert den Wert, die Lieblingskonstante bleibt in der Leiste.",
  category: "learn",
  icon: Sigma,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: CONSTANTS_DEFAULTS,
  keywords: "naturkonstanten konstanten lichtgeschwindigkeit planck avogadro boltzmann gravitation elementarladung physik pi euler formel kopieren schule",
  cardWidth: 400,
  Tile: ConstantsTile,
  Card: ConstantsCard,
});
