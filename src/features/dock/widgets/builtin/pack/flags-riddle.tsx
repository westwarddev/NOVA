import { Check, CircleQuestionMark, Eye, Flag as FlagIcon, Flame, Lightbulb, Play, RefreshCw, RotateCcw, ThumbsDown, ThumbsUp, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Btn, CardHead, Chips, Ring, TileBox } from "../../kit";
import { useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./flags-riddle.css";

// ---------------------------------------------------------------------------
// Shared
// ---------------------------------------------------------------------------

/** A kept count, whatever was kept (a broken entry counts as 0). */
const count = (value: unknown) => (typeof value === "number" && Number.isFinite(value) && value > 0 ? Math.floor(value) : 0);

/** The day as a number (local midnight), so a day always gives the same pick. */
function dayNumber(at = new Date()): number {
  return Math.floor(Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()) / 86_400_000);
}
const mod = (n: number, m: number) => ((n % m) + m) % m;
const gcd = (a: number, b: number): number => (b === 0 ? a : gcd(b, a % b));

function shuffled<T>(items: readonly T[]): T[] {
  const out = [...items];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    const keep = out[i]!;
    out[i] = out[j]!;
    out[j] = keep;
  }
  return out;
}

// ---------------------------------------------------------------------------
// Flaggenquiz: the countries
// ---------------------------------------------------------------------------

type Region = "Europa" | "Asien" | "Afrika" | "Amerika" | "Ozeanien";

interface Country {
  code: string;
  name: string;
  region: Region;
  /** How to draw it where the system has no flag emoji (Windows): bands, then shapes. */
  spec: string | null;
}

/**
 * [ISO code, name, part of the world, drawing]. A drawing is `h:` or `v:` or `s:` (one colour) and
 * its colours (`*2` is twice as wide), then `|` and shapes: disc, star, tri, diamond, swiss, cross,
 * nord (colour of the cross, inside colour). Countries without one are asked only where the
 * system draws flag emoji.
 */
const COUNTRY_LIST: readonly (readonly [string, string, Region, string?])[] = [
  // Europa
  ["DE", "Deutschland", "Europa", "h:000000,DD0000,FFCE00"],
  ["AT", "Österreich", "Europa", "h:ED2939,FFFFFF,ED2939"],
  ["CH", "Schweiz", "Europa", "s:DA291C|swiss:FFFFFF"],
  ["FR", "Frankreich", "Europa", "v:0055A4,FFFFFF,EF4135"],
  ["IT", "Italien", "Europa", "v:009246,FFFFFF,CE2B37"],
  ["ES", "Spanien", "Europa", "h:AA151B,F1BF00*2,AA151B"],
  ["PT", "Portugal", "Europa"],
  ["NL", "Niederlande", "Europa", "h:AE1C28,FFFFFF,21468B"],
  ["BE", "Belgien", "Europa", "v:000000,FAE042,ED2939"],
  ["LU", "Luxemburg", "Europa", "h:ED2939,FFFFFF,00A1DE"],
  ["IE", "Irland", "Europa", "v:169B62,FFFFFF,FF883E"],
  ["GB", "Vereinigtes Königreich", "Europa"],
  ["DK", "Dänemark", "Europa", "s:C8102E|nord:FFFFFF"],
  ["SE", "Schweden", "Europa", "s:006AA7|nord:FECC02"],
  ["NO", "Norwegen", "Europa", "s:BA0C2F|nord:FFFFFF:00205B"],
  ["FI", "Finnland", "Europa", "s:FFFFFF|nord:003580"],
  ["IS", "Island", "Europa", "s:02529C|nord:FFFFFF:DC1E35"],
  ["PL", "Polen", "Europa", "h:FFFFFF,DC143C"],
  ["CZ", "Tschechien", "Europa", "h:FFFFFF,D7141A|tri:11457E"],
  ["SK", "Slowakei", "Europa"],
  ["HU", "Ungarn", "Europa", "h:CD2A3E,FFFFFF,436F4D"],
  ["RO", "Rumänien", "Europa", "v:002B7F,FCD116,CE1126"],
  ["BG", "Bulgarien", "Europa", "h:FFFFFF,00966E,D62612"],
  ["GR", "Griechenland", "Europa"],
  ["HR", "Kroatien", "Europa", "h:FF0000,FFFFFF,171796"],
  ["SI", "Slowenien", "Europa"],
  ["RS", "Serbien", "Europa", "h:C6363C,0C4076,FFFFFF"],
  ["UA", "Ukraine", "Europa", "h:0057B7,FFD700"],
  ["EE", "Estland", "Europa", "h:0072CE,000000,FFFFFF"],
  ["LV", "Lettland", "Europa", "h:9E3039*2,FFFFFF,9E3039*2"],
  ["LT", "Litauen", "Europa", "h:FDB913,006A44,C1272D"],
  ["MT", "Malta", "Europa"],
  ["RU", "Russland", "Europa", "h:FFFFFF,0039A6,D52B1E"],
  ["BY", "Belarus", "Europa"],
  ["MK", "Nordmazedonien", "Europa"],
  // Asien
  ["JP", "Japan", "Asien", "s:FFFFFF|disc:BC002D:6"],
  ["CN", "China", "Asien"],
  ["KR", "Südkorea", "Asien"],
  ["IN", "Indien", "Asien", "h:FF9933,FFFFFF,138808|disc:000080:2.2"],
  ["ID", "Indonesien", "Asien", "h:FF0000,FFFFFF"],
  ["TH", "Thailand", "Asien", "h:A51931,F4F5F8,2D2A4A*2,F4F5F8,A51931"],
  ["VN", "Vietnam", "Asien", "s:DA251D|star:FFFF00"],
  ["PH", "Philippinen", "Asien"],
  ["MY", "Malaysia", "Asien"],
  ["SG", "Singapur", "Asien"],
  ["PK", "Pakistan", "Asien"],
  ["BD", "Bangladesch", "Asien", "s:006A4E|disc:F42A41:6"],
  ["NP", "Nepal", "Asien"],
  ["TR", "Türkei", "Asien"],
  ["IL", "Israel", "Asien"],
  ["SA", "Saudi-Arabien", "Asien"],
  ["AE", "Vereinigte Arabische Emirate", "Asien"],
  ["IR", "Iran", "Asien"],
  ["KZ", "Kasachstan", "Asien"],
  ["GE", "Georgien", "Asien", "s:FFFFFF|cross:FF0000"],
  ["AM", "Armenien", "Asien", "h:D90012,0033A0,F2A800"],
  ["MN", "Mongolei", "Asien"],
  // Afrika
  ["EG", "Ägypten", "Afrika"],
  ["MA", "Marokko", "Afrika"],
  ["DZ", "Algerien", "Afrika"],
  ["NG", "Nigeria", "Afrika", "v:008751,FFFFFF,008751"],
  ["GH", "Ghana", "Afrika", "h:CE1126,FCD116,006B3F|star:000000:4"],
  ["SN", "Senegal", "Afrika", "v:00853F,FDEF42,E31B23|star:00853F:3.6"],
  ["CI", "Elfenbeinküste", "Afrika", "v:F77F00,FFFFFF,009E60"],
  ["CM", "Kamerun", "Afrika", "v:007A5E,CE1126,FCD116|star:FCD116:3.6"],
  ["KE", "Kenia", "Afrika"],
  ["ET", "Äthiopien", "Afrika", "h:078930,FCDD09,DA121A|disc:0F47AF:4.5"],
  ["ZA", "Südafrika", "Afrika"],
  ["ML", "Mali", "Afrika", "v:14B53A,FCD116,CE1126"],
  ["NE", "Niger", "Afrika", "h:E05206,FFFFFF,0DB02B|disc:E05206:3.2"],
  ["GA", "Gabun", "Afrika", "h:009E60,FCD116,3A75C4"],
  ["SL", "Sierra Leone", "Afrika", "h:1EB53A,FFFFFF,0072C6"],
  ["SO", "Somalia", "Afrika", "s:4189DD|star:FFFFFF"],
  ["TZ", "Tansania", "Afrika"],
  ["UG", "Uganda", "Afrika"],
  // Amerika
  ["US", "USA", "Amerika"],
  ["CA", "Kanada", "Amerika"],
  ["MX", "Mexiko", "Amerika"],
  ["BR", "Brasilien", "Amerika", "s:009C3B|diamond:FFDF00|disc:002776:5"],
  ["AR", "Argentinien", "Amerika", "h:74ACDF,FFFFFF,74ACDF|disc:F6B40E:2.2"],
  ["CL", "Chile", "Amerika"],
  ["CO", "Kolumbien", "Amerika", "h:FCD116*2,003893,CE1126"],
  ["PE", "Peru", "Amerika", "v:D91023,FFFFFF,D91023"],
  ["VE", "Venezuela", "Amerika"],
  ["EC", "Ecuador", "Amerika"],
  ["BO", "Bolivien", "Amerika", "h:D52B1E,F9E300,007934"],
  ["PY", "Paraguay", "Amerika", "h:D52B1E,FFFFFF,0038A8"],
  ["UY", "Uruguay", "Amerika"],
  ["CU", "Kuba", "Amerika"],
  ["JM", "Jamaika", "Amerika"],
  ["CR", "Costa Rica", "Amerika"],
  // Ozeanien
  ["AU", "Australien", "Ozeanien"],
  ["NZ", "Neuseeland", "Ozeanien"],
  ["FJ", "Fidschi", "Ozeanien"],
];

const COUNTRIES: readonly Country[] = COUNTRY_LIST.map(([code, name, region, spec]) => ({ code, name, region, spec: spec ?? null }));
const BY_CODE: ReadonlyMap<string, Country> = new Map(COUNTRIES.map((c) => [c.code, c]));
const ROUND = 10;
const REGIONS: readonly Region[] = ["Europa", "Asien", "Afrika", "Amerika"];

const emojiOf = (code: string) => String.fromCodePoint(...Array.from(code, (c) => 0x1f1e6 + c.charCodeAt(0) - 65));

let emojiFlags: boolean | null = null;
/** Whether this system draws flag emoji (Windows draws two letters instead). Looked up once. */
function flagEmojiWorks(): boolean {
  if (emojiFlags !== null) return emojiFlags;
  let works = true;
  try {
    if (typeof document !== "undefined" && typeof navigator !== "undefined" && !/jsdom/i.test(navigator.userAgent)) {
      const context = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
      if (context) {
        context.canvas.width = 44;
        context.canvas.height = 28;
        context.font = "20px 'Segoe UI Emoji', 'Apple Color Emoji', 'Noto Color Emoji', sans-serif";
        context.textBaseline = "top";
        context.fillStyle = "#000";
        // Germany is red and gold: letters in black have no colour at all.
        context.fillText(emojiOf("DE"), 0, 0);
        const { data } = context.getImageData(0, 0, 44, 28);
        works = false;
        for (let i = 0; i < data.length; i += 4) {
          const r = data[i] ?? 0;
          const g = data[i + 1] ?? 0;
          const b = data[i + 2] ?? 0;
          if ((data[i + 3] ?? 0) > 100 && Math.max(r, g, b) - Math.min(r, g, b) > 60) {
            works = true;
            break;
          }
        }
      }
    }
  } catch {
    works = true;
  }
  emojiFlags = works;
  return works;
}

/** The countries that can be asked here, of a part of the world (or all). */
function poolOf(region: string, emoji: boolean): Country[] {
  return COUNTRIES.filter((c) => (emoji || c.spec !== null) && (region === "all" || c.region === region));
}

function starPoints(r: number): string {
  return Array.from({ length: 10 }, (_, i) => {
    const radius = i % 2 === 0 ? r : r * 0.4;
    const angle = -Math.PI / 2 + (i * Math.PI) / 5;
    return `${(15 + radius * Math.cos(angle)).toFixed(2)},${(10 + radius * Math.sin(angle)).toFixed(2)}`;
  }).join(" ");
}

/** A flag drawn from its few lines, 3 by 2. */
function DrawnFlag({ spec }: { spec: string }) {
  const [base = "", ...shapes] = spec.split("|");
  const [kind = "s", list = "FFFFFF"] = base.split(":");
  const bands = list.split(",").map((item) => {
    const [color = "FFFFFF", weight] = item.split("*");
    return { color, weight: Number(weight) || 1 };
  });
  const total = bands.reduce((sum, band) => sum + band.weight, 0);
  let at = 0;
  return (
    <svg viewBox="0 0 30 20" preserveAspectRatio="none" aria-hidden>
      {bands.map((band, i) => {
        const from = at / total;
        at += band.weight;
        const span = band.weight / total;
        return kind === "h" ? <rect key={i} x={0} y={from * 20} width={30} height={span * 20 + 0.05} fill={`#${band.color}`} /> : <rect key={i} x={from * 30} y={0} width={span * 30 + 0.05} height={20} fill={`#${band.color}`} />;
      })}
      {shapes.map((shape, i) => {
        const [name, a = "000000", b] = shape.split(":");
        const fill = `#${a}`;
        switch (name) {
          case "disc":
            return <circle key={i} cx={15} cy={10} r={Number(b) || 6} fill={fill} />;
          case "star":
            return <polygon key={i} points={starPoints(Number(b) || 5.5)} fill={fill} />;
          case "tri":
            return <polygon key={i} points="0,0 12,10 0,20" fill={fill} />;
          case "diamond":
            return <polygon key={i} points="15,1.5 28,10 15,18.5 2,10" fill={fill} />;
          case "swiss":
            return (
              <g key={i} fill={fill}>
                <rect x={12.5} y={3.5} width={5} height={13} />
                <rect x={8.5} y={7.5} width={13} height={5} />
              </g>
            );
          case "cross":
            return (
              <g key={i} fill={fill}>
                <rect x={12.5} y={0} width={5} height={20} />
                <rect x={0} y={7.5} width={30} height={5} />
              </g>
            );
          case "nord":
            return (
              <g key={i}>
                <rect x={8} y={0} width={4} height={20} fill={fill} />
                <rect x={0} y={8} width={30} height={4} fill={fill} />
                {b && (
                  <>
                    <rect x={9} y={0} width={2} height={20} fill={`#${b}`} />
                    <rect x={0} y={9} width={30} height={2} fill={`#${b}`} />
                  </>
                )}
              </g>
            );
          default:
            return null;
        }
      })}
    </svg>
  );
}

/** A flag: the emoji where the system has them, else drawn. Its size is its font size. */
function Flag({ country }: { country: Country }) {
  if (flagEmojiWorks()) {
    return (
      <span className="pk-flags-riddle-flag" data-kind="emoji" role="img" aria-label="Flagge">
        <span>{emojiOf(country.code)}</span>
      </span>
    );
  }
  return (
    <span className="pk-flags-riddle-flag" data-kind="drawn" role="img" aria-label="Flagge">
      {country.spec ? <DrawnFlag spec={country.spec} /> : <b>{country.code}</b>}
    </span>
  );
}

// ---------------------------------------------------------------------------
// Flaggenquiz: what it keeps
// ---------------------------------------------------------------------------

interface FlagQuestion {
  code: string;
  /** Four countries (codes): the right one and three others, shuffled. */
  options: string[];
}
interface FlagsRound {
  questions: FlagQuestion[];
  answers: string[];
}
interface FlagsData {
  /** The best score of a round per part of the world ("all" for the mix). */
  best: Record<string, number>;
  rounds: number;
  region: string;
  streak: number;
  bestStreak: number;
  round: FlagsRound | null;
}

const FLAGS_START: FlagsData = { best: {}, rounds: 0, region: "all", streak: 0, bestStreak: 0, round: null };
const FLAGS_SAMPLE: FlagsData = { ...FLAGS_START, best: { all: 8 }, rounds: 3, streak: 4, bestStreak: 6 };

function readRound(raw: unknown): FlagsRound | null {
  if (!raw || typeof raw !== "object") return null;
  const r = raw as { questions?: unknown; answers?: unknown };
  if (!Array.isArray(r.questions) || r.questions.length === 0 || !Array.isArray(r.answers)) return null;
  const questions: FlagQuestion[] = [];
  for (const q of r.questions) {
    const entry = q as { code?: unknown; options?: unknown } | null;
    if (!entry || typeof entry.code !== "string" || !BY_CODE.has(entry.code) || !Array.isArray(entry.options)) return null;
    if (!entry.options.every((o): o is string => typeof o === "string" && BY_CODE.has(o))) return null;
    questions.push({ code: entry.code, options: entry.options });
  }
  if (!r.answers.every((a): a is string => typeof a === "string") || r.answers.length > questions.length) return null;
  return { questions, answers: r.answers };
}

function readFlags(raw: unknown): FlagsData {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return FLAGS_START;
  const r = raw as Record<string, unknown>;
  const best: Record<string, number> = {};
  if (r.best && typeof r.best === "object") for (const [key, value] of Object.entries(r.best)) best[key] = count(value);
  return { best, rounds: count(r.rounds), region: typeof r.region === "string" ? r.region : "all", streak: count(r.streak), bestStreak: count(r.bestStreak), round: readRound(r.round) };
}

/** A round: different countries, each among three others (of the same part of the world first). */
function makeRound(region: string, emoji: boolean): FlagsRound {
  const everything = poolOf("all", emoji);
  const picks = shuffled(poolOf(region, emoji)).slice(0, ROUND);
  const questions = picks.map((country) => {
    const near = shuffled(everything.filter((c) => c.region === country.region && c.code !== country.code));
    const far = shuffled(everything.filter((c) => c.region !== country.region));
    const wrong = [...near, ...far].slice(0, 3).map((c) => c.code);
    return { code: country.code, options: shuffled([country.code, ...wrong]) };
  });
  return { questions, answers: [] };
}

const scoreOf = (round: FlagsRound) => round.answers.filter((a, i) => a === round.questions[i]?.code).length;
const bestOverall = (data: FlagsData) => Object.values(data.best).reduce((top, value) => Math.max(top, value), 0);

function verdictFor(score: number, total: number): string {
  if (score === total) return "Perfekt – du kennst jede Flagge!";
  if (score >= total * 0.8) return "Stark! Fast alles erkannt.";
  if (score >= total * 0.5) return "Gut gemacht – da geht noch was.";
  return "Die Welt ist bunt. Nächste Runde?";
}
const PRAISE = ["Richtig!", "Genau!", "Stimmt!", "Super!", "Klasse!"];

function FlagsTile({ widget, preview, size }: DockWidgetProps) {
  const [raw] = useWidgetData<unknown>(widget.id, FLAGS_START, !preview);
  const data = useMemo(() => (preview ? FLAGS_SAMPLE : readFlags(raw)), [preview, raw]);
  const pool = poolOf("all", flagEmojiWorks());
  // A flag of the day to look at (not a question of the quiz).
  const country = pool[mod(dayNumber() * 7, Math.max(1, pool.length))] ?? COUNTRIES[0]!;
  const best = bestOverall(data);
  return (
    <TileBox className="nova-w-flags">
      {size === "s" ? (
        <span className="pk-flags-riddle-flagtile">
          <Flag country={country} />
          {best > 0 && (
            <b className="pk-flags-riddle-flagtile-best">
              {best}/{ROUND}
            </b>
          )}
        </span>
      ) : (
        <span className="pk-flags-riddle-flagrow">
          <Flag country={country} />
          <span className="nova-w-stack">
            <b className="nova-w-big">{size === "l" ? "Flaggenquiz" : best > 0 ? `${best}/${ROUND}` : "Flaggen"}</b>
            <span className="nova-w-small">{best > 0 ? (size === "l" ? `Bestwert ${best}/${ROUND}${data.streak > 1 ? ` · Serie ${data.streak}` : ""}` : "Bestwert") : "Land raten"}</span>
          </span>
        </span>
      )}
    </TileBox>
  );
}

function FlagsCard({ widget, preview }: DockWidgetProps) {
  const [raw, setRaw] = useWidgetData<unknown>(widget.id, FLAGS_START, !preview);
  const data = useMemo(() => readFlags(raw), [raw]);
  const emoji = flagEmojiWorks();
  const [hold, setHold] = useState<number | null>(null);
  const [record, setRecord] = useState(false);
  const update = (change: (now: FlagsData) => FlagsData) => setRaw((now: unknown) => change(readFlags(now)));

  // Chips only for the parts of the world with enough countries to fill a round here.
  const regionOptions = useMemo(() => [{ value: "all", label: "Alle" }, ...REGIONS.filter((r) => poolOf(r, emoji).length >= ROUND).map((r) => ({ value: r as string, label: r }))], [emoji]);
  const region = regionOptions.some((o) => o.value === data.region) ? data.region : "all";

  const round = data.round;
  const total = round?.questions.length ?? ROUND;
  const answered = round?.answers.length ?? 0;
  const at = hold ?? answered;
  const question = round?.questions[at];
  const picked = round?.answers[at];
  const revealing = hold !== null && picked !== undefined;
  const revealRight = revealing && picked === question?.code;

  // After an answer the next flag comes on its own (a wrong one shows the right country longer).
  useEffect(() => {
    if (hold === null) return;
    const timer = setTimeout(() => setHold(null), revealRight ? 1000 : 1800);
    return () => clearTimeout(timer);
  }, [hold, revealRight]);

  const begin = () => {
    update((d) => ({ ...d, region, round: makeRound(region, emoji) }));
    setHold(null);
    setRecord(false);
  };
  const pick = (code: string) => {
    if (!round || !question) return;
    if (revealing) return setHold(null);
    if (answered !== at) return;
    const right = code === question.code;
    const answers = [...round.answers, code];
    const done = answers.length === total;
    const score = scoreOf({ ...round, answers });
    if (done) setRecord(score > 0 && score > (data.best[region] ?? 0));
    update((d) => {
      const streak = right ? d.streak + 1 : 0;
      return { ...d, round: { ...round, answers }, streak, bestStreak: Math.max(d.bestStreak, streak), ...(done ? { rounds: d.rounds + 1, best: { ...d.best, [region]: Math.max(d.best[region] ?? 0, score) } } : {}) };
    });
    setHold(answers.length - 1);
  };

  const best = data.best[region] ?? 0;
  const picker = region === "all" && regionOptions.length === 1 ? null : <Chips label="Welt" value={region} options={regionOptions} onChange={(value) => update((d) => ({ ...d, region: value }))} />;
  let body;
  if (!round) {
    const fan = ["DE", "BR", "JP"].map((code) => BY_CODE.get(code)).filter((c): c is Country => c !== undefined);
    body = (
      <div className="pk-flags-riddle-intro">
        <span className="pk-flags-riddle-fan" aria-hidden>
          {fan.map((c) => (
            <Flag key={c.code} country={c} />
          ))}
        </span>
        <b>Erkennst du die Flagge?</b>
        <span>
          {ROUND} Flaggen, je vier Länder zur Wahl – {poolOf(region, emoji).length} Länder sind im Spiel.
        </span>
        {picker}
        <Btn tone="primary" wide onClick={begin}>
          <Play size={14} fill="currentColor" /> Los geht’s
        </Btn>
        {(best > 0 || data.rounds > 0) && (
          <span className="pk-flags-riddle-stats">
            {best > 0 ? `Bestwert ${best}/${ROUND}` : ""}
            {best > 0 && data.bestStreak > 1 ? " · " : ""}
            {data.bestStreak > 1 ? `Längste Serie ${data.bestStreak}` : ""}
          </span>
        )}
      </div>
    );
  } else if (at >= total || !question) {
    const score = scoreOf(round);
    const mistakes = round.questions.filter((q, i) => round.answers[i] !== q.code);
    body = (
      <div className="pk-flags-riddle-result">
        <Ring value={score / total} size={6.6} width={2.8} color={score >= total * 0.8 ? "#4ade80" : score >= total * 0.5 ? "var(--dock-accent)" : "#fb923c"}>
          <b className="pk-flags-riddle-score">
            {score}
            <small>/{total}</small>
          </b>
        </Ring>
        <b className="pk-flags-riddle-verdict">{verdictFor(score, total)}</b>
        {record && <em className="pk-flags-riddle-record">Neuer Bestwert!</em>}
        {mistakes.length > 0 && (
          <ul className="pk-flags-riddle-learn" aria-label="Zum Merken">
            {mistakes.slice(0, 3).map((q) => {
              const country = BY_CODE.get(q.code);
              return (
                country && (
                  <li key={q.code}>
                    <Flag country={country} />
                    <span>{country.name}</span>
                  </li>
                )
              );
            })}
          </ul>
        )}
        {picker}
        <Btn tone="primary" wide onClick={begin}>
          <RotateCcw size={14} /> Neue Runde
        </Btn>
      </div>
    );
  } else {
    const target = BY_CODE.get(question.code);
    const right = scoreOf({ ...round, answers: round.answers.slice(0, at) });
    body = (
      <>
        <div className="pk-flags-riddle-dots" role="progressbar" aria-label={`Flagge ${at + 1} von ${total}`} aria-valuemin={0} aria-valuemax={total} aria-valuenow={at + 1}>
          {round.questions.map((q, i) => (
            <i key={i} data-state={i < answered && (i < at || revealing) ? (round.answers[i] === q.code ? "right" : "wrong") : i === at ? "now" : undefined} />
          ))}
        </div>
        <div className="pk-flags-riddle-stage" key={at}>
          {target && <Flag country={target} />}
        </div>
        <div className="pk-flags-riddle-opts">
          {question.options.map((option) => {
            const state = !revealing ? undefined : option === question.code ? "right" : option === picked ? "wrong" : "off";
            return (
              <button key={option} type="button" data-state={state} onClick={() => pick(option)}>
                <span>{BY_CODE.get(option)?.name ?? option}</span>
                {state === "right" && <Check size={14} strokeWidth={3} />}
                {state === "wrong" && <X size={14} strokeWidth={3} />}
              </button>
            );
          })}
        </div>
        <p className="nova-w-foot pk-flags-riddle-foot" data-state={!revealing ? undefined : revealRight ? "right" : "wrong"}>
          {!revealing ? `${right} von ${at} richtig${best > 0 ? ` · Bestwert ${best}/${total}` : ""}` : revealRight ? (PRAISE[at % PRAISE.length] ?? "Richtig!") : `Das war ${BY_CODE.get(question.code)?.name ?? ""}.`}
        </p>
      </>
    );
  }

  return (
    <div className="nova-w-card pk-flags-riddle-card">
      <CardHead icon={FlagIcon} title="Flaggenquiz">
        {data.streak > 1 && (
          <span className="pk-flags-riddle-count" title="Richtige in Folge">
            <Flame size={13} />
            {data.streak}
          </span>
        )}
        {round && at < total && (
          <span className="pk-flags-riddle-count">
            {Math.min(at + 1, total)}/{total}
          </span>
        )}
      </CardHead>
      {body}
    </div>
  );
}

export const flagsWidget = defineWidget<Record<string, unknown>>({
  kind: "flags",
  name: "Flaggenquiz",
  description: "Zehn Flaggen, vier Länder: Weißt du, wessen Fahne das ist?",
  category: "games",
  icon: FlagIcon,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "flagge flaggen fahne fahnen länder quiz raten geografie erdkunde welt emoji land wissen",
  cardWidth: 300,
  Tile: FlagsTile,
  Card: FlagsCard,
});

// ---------------------------------------------------------------------------
// Rätsel des Tages: the riddles
// ---------------------------------------------------------------------------

type RiddleType = "K" | "L" | "R" | "W";
const RIDDLE_TYPES: Record<RiddleType, string> = { K: "Klassiker", L: "Knobelei", R: "Rechnen", W: "Wortspiel" };

interface Riddle {
  type: RiddleType;
  question: string;
  answer: string;
  note: string | null;
}

/** [type, riddle, answer, a word more on the answer]. */
const RIDDLE_LIST: readonly (readonly [RiddleType, string, string, string?])[] = [
  ["K", "Was hat Städte, aber keine Häuser, Berge, aber keine Bäume und Wasser, aber keine Fische?", "Eine Landkarte"],
  ["K", "Je mehr du davon nimmst, desto mehr lässt du zurück. Was ist es?", "Schritte", "Deine Fußspuren."],
  ["K", "Ich habe Zähne und beiße doch nie. Morgens hast du oft mit mir zu tun.", "Ein Kamm"],
  ["K", "Was wird nasser, je mehr es trocknet?", "Ein Handtuch"],
  ["K", "Was hat einen Hals, aber keinen Kopf?", "Eine Flasche"],
  ["K", "Was hat zwei Hände und ein Gesicht, kann aber weder klatschen noch lächeln?", "Eine Uhr"],
  ["K", "Was kann man brechen, ohne es zu berühren?", "Ein Versprechen", "Auch ein Schweigen lässt sich brechen."],
  ["K", "Was gehört dir, wird aber meistens von anderen benutzt?", "Dein Name"],
  ["K", "Was steigt jedes Jahr, ohne je zu fallen?", "Das Alter"],
  ["K", "Es hat Beine und Arme, aber keine Muskeln, und es trägt dich, sobald du dich setzt.", "Ein Stuhl", "Die Arme sind die Lehnen."],
  ["K", "Was läuft, ohne zu gehen, und hat ein Bett, in dem es nie schläft?", "Ein Fluss"],
  ["K", "Was hat ein Auge, kann aber nicht sehen?", "Eine Nadel"],
  ["K", "Was wird größer, je mehr man davon wegnimmt?", "Ein Loch"],
  ["K", "Was hat viele Tasten, aber kein Schloss, einen Platz, aber kein Zimmer, und man kann eintreten, aber nie hinaus?", "Eine Tastatur", "Space und Enter lassen grüßen."],
  ["K", "Was ist leichter als eine Feder, aber selbst der stärkste Mensch kann es nicht lange halten?", "Der Atem"],
  ["K", "Was fliegt ohne Flügel und weint ohne Augen?", "Eine Wolke"],
  ["K", "Ich spreche ohne Mund und höre ohne Ohren. Rufst du in die Berge, antworte ich dir.", "Ein Echo"],
  ["K", "Was kann man fangen, aber nicht werfen?", "Eine Erkältung"],
  ["K", "Es hat einen Rücken und viele Seiten, kann aber weder sitzen noch laufen. Was ist es?", "Ein Buch"],
  ["K", "Am Morgen geht es auf vier, mittags auf zwei und abends auf drei Beinen. Was ist es?", "Der Mensch", "Das berühmte Rätsel der Sphinx: krabbeln, laufen, am Stock gehen."],
  ["K", "Was bleibt in der Ecke und reist doch um die Welt?", "Eine Briefmarke"],
  ["K", "Was wird mehr, wenn man es teilt?", "Freude", "Auch Wissen wird mehr, wenn man es teilt."],
  ["K", "Ich bin immer vor dir, aber du kannst mich nicht sehen.", "Die Zukunft"],
  ["K", "Wenn du mich hast, willst du mich teilen. Wenn du mich teilst, hast du mich nicht mehr.", "Ein Geheimnis"],
  ["K", "Was zerbricht, sobald man es ausspricht?", "Die Stille"],
  ["K", "Was hat einen Daumen und vier Finger, ist aber nicht lebendig?", "Ein Handschuh"],
  ["K", "Was hat einen Kopf und einen Schwanz, aber keinen Körper?", "Eine Münze"],
  ["K", "Es hat einen Bart, ist aber kein Mann, und es öffnet Türen.", "Ein Schlüssel"],
  ["K", "Was hat eine Zunge, kann aber nicht sprechen, und läuft den ganzen Tag mit dir?", "Ein Schuh"],
  ["K", "Es steht im Wald auf einem Bein, trägt einen Hut und ist doch kein Mann.", "Ein Pilz"],
  ["K", "Was hat Zähne, kann aber nicht essen, und zerlegt Holz?", "Eine Säge"],
  ["K", "Was wächst im Winter nach unten?", "Ein Eiszapfen"],
  ["K", "Je älter ich werde, desto kürzer werde ich.", "Eine Kerze"],
  ["K", "Ich bin voller Löcher und halte trotzdem Wasser.", "Ein Schwamm"],
  ["K", "Tag und Nacht arbeite ich ohne Pause und klopfe leise in deiner Brust.", "Das Herz"],
  ["K", "Je öfter ich arbeite, desto kleiner werde ich. Mit mir verschwinden Fehler.", "Ein Radiergummi"],
  ["K", "Ich bin mal rund, mal halb, mal gar nicht zu sehen und nachts am Himmel zu Hause.", "Der Mond"],
  ["K", "Was geht durch Dörfer und Felder, bewegt sich aber nie?", "Eine Straße"],
  ["K", "Es ist so groß wie du, wiegt aber nichts, und du wirst es nie los.", "Dein Schatten"],
  ["K", "Was fällt vom Himmel, ohne sich wehzutun?", "Der Regen", "Schnee fällt auch ganz sanft."],
  ["K", "Was hat dreizehn Herzen, aber keinen Puls?", "Ein Kartenspiel", "Im französischen Blatt gibt es dreizehn Herzkarten."],
  ["W", "Welcher Buchstabe ist ein Getränk?", "Das T", "T wie Tee."],
  ["W", "Wie nennt man Wörter, die vorwärts und rückwärts gleich gelesen werden, wie „Anna“ oder „Otto“?", "Palindrome"],
  ["W", "Aus welchem Glas kann man nicht trinken?", "Ein Fernglas", "Ein Brillenglas geht auch nicht."],
  ["W", "Welcher Schlüssel öffnet keine Tür?", "Der Notenschlüssel"],
  ["W", "Welche Uhr tickt nicht, hat keine Zeiger und läuft trotzdem ab?", "Eine Sanduhr"],
  ["W", "Welche Frage kann man nie mit „Ja“ beantworten?", "Schläfst du gerade?", "Wer „Ja“ sagt, schläft ja nicht."],
  ["W", "Was hat vier Räder und Fliegen?", "Ein Müllwagen"],
  ["W", "Was kann man nicht zum Frühstück essen?", "Mittag- und Abendessen"],
  ["L", "Zwei Mütter und zwei Töchter gehen spazieren, aber es sind nur drei Personen. Wie geht das?", "Großmutter, Mutter und Tochter", "Die Mutter ist zugleich Tochter."],
  ["L", "Ein Hahn legt auf der Spitze eines Dachs ein Ei. Auf welche Seite rollt es?", "Auf keine", "Hähne legen keine Eier."],
  ["L", "Wie viele Tiere jeder Art nahm Moses mit auf die Arche?", "Keine", "Es war Noah, nicht Moses."],
  ["L", "Was ist schwerer: ein Kilo Federn oder ein Kilo Blei?", "Beides wiegt gleich viel"],
  ["L", "Du überholst beim Rennen den Zweiten. Auf welchem Platz bist du jetzt?", "Auf dem zweiten Platz"],
  ["L", "Welcher Monat hat 28 Tage?", "Alle zwölf"],
  ["L", "Ein Mann zeigt auf ein Foto: „Ich habe keine Geschwister, aber der Vater dieses Mannes ist der Sohn meines Vaters.“ Wer ist auf dem Foto?", "Sein Sohn", "Der Sohn meines Vaters bin ich selbst."],
  ["L", "Du stehst im Dunkeln vor einer Kerze, einer Öllampe und einem Ofen und hast nur ein Streichholz. Was zündest du zuerst an?", "Das Streichholz"],
  ["L", "Es regnet um Mitternacht. Kann es in 72 Stunden sonnig sein?", "Nein", "Nach 72 Stunden ist wieder Mitternacht."],
  ["L", "Eine Ente vor zwei Enten, eine Ente hinter zwei Enten und eine Ente zwischen zwei Enten. Wie viele Enten sind es mindestens?", "Drei", "Sie gehen hintereinander."],
  ["L", "Was ist die Hälfte von zwei plus zwei?", "Drei", "Die Hälfte von zwei ist eins, plus zwei."],
  ["L", "Wie oft kannst du 10 von 100 abziehen?", "Einmal", "Danach sind es nur noch 90."],
  ["L", "Wie viel Erde ist in einem Loch, das einen Meter lang, breit und tief ist?", "Keine", "Es ist ein Loch."],
  ["R", "Ein Schläger und ein Ball kosten zusammen 1,10 €. Der Schläger kostet 1 € mehr als der Ball. Was kostet der Ball?", "5 Cent", "Der Schläger kostet 1,05 €."],
  ["R", "Ich habe zwei Münzen, zusammen 30 Cent. Eine davon ist kein 10-Cent-Stück. Welche Münzen sind es?", "20 Cent und 10 Cent", "Nur eine ist kein Zehner, die andere schon."],
  ["R", "Ein Seerosenfeld verdoppelt sich jeden Tag. Nach 48 Tagen bedeckt es den ganzen See. Wann war er halb bedeckt?", "Am 47. Tag"],
  ["R", "Drei Katzen fangen in drei Minuten drei Mäuse. Wie lange brauchen hundert Katzen für hundert Mäuse?", "Drei Minuten", "Jede Katze fängt ihre Maus in drei Minuten."],
  ["R", "Als ich sechs war, war meine Schwester halb so alt wie ich. Heute bin ich 70. Wie alt ist sie?", "67 Jahre", "Sie ist drei Jahre jünger."],
  ["R", "Ein Bauer hat 17 Schafe. Alle bis auf neun laufen davon. Wie viele hat er noch?", "Neun"],
  ["R", "Ein Mann hat drei Äpfel und nimmt zwei weg. Wie viele Äpfel hat er?", "Zwei", "Die, die er genommen hat."],
  ["R", "Wie oft kommt die Ziffer 9 zwischen 1 und 100 vor?", "20-mal", "Zehnmal als Einer (9, 19 … 99) und zehnmal als Zehner (90 bis 99)."],
  ["R", "Wie viele Beine haben drei Enten und zwei Katzen zusammen?", "14 Beine"],
  ["R", "Eine Schnecke klettert tagsüber drei Meter an einer zehn Meter hohen Wand hoch und rutscht nachts zwei Meter ab. Am wievielten Tag ist sie oben?", "Am 8. Tag", "Nach sieben Tagen ist sie bei sieben Metern, am achten schafft sie die letzten drei."],
  ["R", "Ich denke mir eine Zahl, verdopple sie, addiere 10, teile durch 2 und ziehe die Zahl von vorhin ab. Was kommt heraus?", "5", "Egal, welche Zahl du dir denkst."],
];

const RIDDLES: readonly Riddle[] = RIDDLE_LIST.map(([type, question, answer, note]) => ({ type, question, answer, note: note ?? null }));
/** A step through the list that reaches every riddle before one comes again. */
const RIDDLE_STEP = [7, 11, 13, 17, 19, 23, 29, 31, 37, 41].find((step) => gcd(step, RIDDLES.length) === 1) ?? 1;

/** The riddle of a day (`offset`: how many times "Noch eins" was pressed). */
function riddleOfDay(day: number, offset: number): Riddle {
  return RIDDLES[mod(day * RIDDLE_STEP + offset, RIDDLES.length)]!;
}

/** Two small hints for an answer: how long it is, how it begins. */
function hintsOf(answer: string): [string, string] {
  const core = answer.replace(/^(ein|eine|einen|der|die|das|dein|deine)\s+/i, "");
  const words = core.split(/\s+/).filter(Boolean).length;
  const letters = core.match(/\p{L}/gu)?.length ?? 0;
  const first = core.match(/\p{L}/u)?.[0]?.toUpperCase() ?? "?";
  return [words > 1 ? `${words} Wörter, zusammen ${letters} Buchstaben` : `${letters} Buchstaben`, `Beginnt mit „${first}“`];
}

// ---------------------------------------------------------------------------
// Rätsel des Tages: what it keeps
// ---------------------------------------------------------------------------

interface RiddleData {
  day: number;
  offset: number;
  revealed: boolean;
  verdict: "yes" | "no" | null;
  known: number;
  missed: number;
  /** Days in a row with a riddle known, counted up to `lastKnown`. */
  streak: number;
  lastKnown: number;
}

const RIDDLE_START: RiddleData = { day: 0, offset: 0, revealed: false, verdict: null, known: 0, missed: 0, streak: 0, lastKnown: 0 };

function readRiddle(raw: unknown): RiddleData {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return RIDDLE_START;
  const r = raw as Record<string, unknown>;
  return { day: count(r.day), offset: count(r.offset), revealed: r.revealed === true, verdict: r.verdict === "yes" || r.verdict === "no" ? r.verdict : null, known: count(r.known), missed: count(r.missed), streak: count(r.streak), lastKnown: count(r.lastKnown) };
}

/** What is kept, as of `day`: a new day starts with a new riddle. */
const fresh = (data: RiddleData, day: number): RiddleData => (data.day === day ? data : { ...data, day, offset: 0, revealed: false, verdict: null });

function useRiddle({ widget, preview }: DockWidgetProps) {
  const [raw, setRaw] = useWidgetData<unknown>(widget.id, RIDDLE_START, !preview);
  const day = dayNumber();
  const data = useMemo(() => fresh(readRiddle(raw), day), [raw, day]);
  const riddle = riddleOfDay(day, data.offset);
  const update = (change: (now: RiddleData) => RiddleData) => setRaw((now: unknown) => change(fresh(readRiddle(now), dayNumber())));
  const streak = data.lastKnown >= day - 1 ? data.streak : 0;
  return { data, riddle, streak, day, update };
}

function RiddleTile(props: DockWidgetProps) {
  const { size, preview } = props;
  const { data, riddle, streak } = useRiddle(props);
  const open = preview ? true : !data.revealed;
  const mark = (
    <span className="pk-flags-riddle-qtile">
      <CircleQuestionMark size={size === "s" ? "2.15em" : "1.9em"} strokeWidth={1.8} />
      {open && <i className="pk-flags-riddle-qdot" />}
    </span>
  );
  return (
    <TileBox className="nova-w-riddle">
      {size === "s" ? (
        mark
      ) : (
        <span className="pk-flags-riddle-qrow">
          {mark}
          <span className="nova-w-stack">
            <b className="nova-w-big">{size === "l" ? "Rätsel des Tages" : "Rätsel"}</b>
            <span className="nova-w-small">{size === "l" ? riddle.question : data.revealed ? (data.verdict === "yes" ? `Gewusst${streak > 1 ? ` · ${streak} Tage` : ""}` : "Aufgedeckt") : "Heute neu"}</span>
          </span>
        </span>
      )}
    </TileBox>
  );
}

function RiddleCard(props: DockWidgetProps) {
  const { data, riddle, streak, day, update } = useRiddle(props);
  const [hint, setHint] = useState(0);
  const hints = hintsOf(riddle.answer);
  const canHint = riddle.type === "K" || riddle.type === "W";
  const date = new Date().toLocaleDateString("de-DE", { day: "numeric", month: "long" });

  const reveal = () => update((d) => ({ ...d, revealed: true }));
  const next = () => {
    setHint(0);
    update((d) => ({ ...d, offset: d.offset + 1, revealed: false, verdict: null }));
  };
  const mark = (yes: boolean) =>
    update((d) => {
      if (d.verdict) return d;
      const streakNow = !yes ? d.streak : d.lastKnown === day ? d.streak : d.lastKnown === day - 1 ? d.streak + 1 : 1;
      return { ...d, verdict: yes ? "yes" : "no", known: d.known + (yes ? 1 : 0), missed: d.missed + (yes ? 0 : 1), streak: streakNow, lastKnown: yes ? day : d.lastKnown };
    });

  return (
    <div className="nova-w-card pk-flags-riddle-rcard">
      <CardHead icon={CircleQuestionMark} title="Rätsel des Tages">
        <span>{data.offset > 0 ? `${data.offset + 1}. Rätsel heute` : date}</span>
      </CardHead>
      <div className="pk-flags-riddle-puzzle" key={`${day}-${data.offset}`}>
        <span className="pk-flags-riddle-tag">{RIDDLE_TYPES[riddle.type]}</span>
        <p className="pk-flags-riddle-q" lang="de">
          {riddle.question}
        </p>
        {hint > 0 && !data.revealed && <p className="pk-flags-riddle-hint">{hint === 1 ? hints[0] : `${hints[0]} · ${hints[1]}`}</p>}
      </div>
      {data.revealed ? (
        <>
          <div className="pk-flags-riddle-answer">
            <span>Lösung</span>
            <b lang="de">{riddle.answer}</b>
            {riddle.note && <p>{riddle.note}</p>}
          </div>
          {data.verdict === null ? (
            <>
              <p className="pk-flags-riddle-ask">Hattest du es?</p>
              <div className="pk-flags-riddle-pair">
                <Btn tone="primary" onClick={() => mark(true)}>
                  <ThumbsUp size={14} /> Gewusst
                </Btn>
                <Btn onClick={() => mark(false)}>
                  <ThumbsDown size={14} /> Nicht gewusst
                </Btn>
              </div>
            </>
          ) : (
            <p className="pk-flags-riddle-done" data-state={data.verdict}>
              {data.verdict === "yes" ? "Stark – gewusst!" : "Nicht schlimm, morgen gibt es ein neues."}
            </p>
          )}
        </>
      ) : (
        <div className="pk-flags-riddle-pair">
          <Btn tone="primary" onClick={reveal}>
            <Eye size={14} /> Lösung zeigen
          </Btn>
          <Btn disabled={!canHint || hint >= 2} onClick={() => setHint((h) => Math.min(2, h + 1))}>
            <Lightbulb size={14} /> Tipp
          </Btn>
        </div>
      )}
      <Btn wide tone="ghost" onClick={next}>
        <RefreshCw size={14} /> Noch eins
      </Btn>
      {(data.known > 0 || data.missed > 0) && (
        <div className="pk-flags-riddle-tally">
          <span>
            Gewusst <b>{data.known}</b>
          </span>
          <span>
            Nicht <b>{data.missed}</b>
          </span>
          {streak > 1 && (
            <span>
              <Flame size={12} /> <b>{streak}</b> Tage
            </span>
          )}
        </div>
      )}
    </div>
  );
}

export const riddleWidget = defineWidget<Record<string, unknown>>({
  kind: "riddle",
  name: "Rätsel des Tages",
  description: "Jeden Tag ein neues deutsches Rätsel – raten, Tipp holen, Lösung aufdecken.",
  category: "learn",
  icon: CircleQuestionMark,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "rätsel knobeln denksport logik wortspiel raten tag täglich gehirn quiz scherzfrage",
  cardWidth: 316,
  Tile: RiddleTile,
  Card: RiddleCard,
});
