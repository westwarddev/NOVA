import { CalendarHeart, Martini, PartyPopper, Settings2 } from "lucide-react";
import { useEffect, useState } from "react";
import { Chips, CardHead, Ring, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./holidays-weekend.css";

// Two widgets of the time area: Feiertage (the next German holidays, worked out here, nothing is
// fetched) and Bis zum Wochenende (a countdown to Friday's Feierabend). Both only tick while
// they need to: the tiles every few minutes, the cards once a second while open.

const DAY = 86_400_000;
const WEEKDAYS = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];
const WEEKDAY_SHORT = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"];
const MONTHS = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const MONTH_SHORT = ["Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"];

const pad2 = (n: number) => String(n).padStart(2, "0");
const clamp01 = (v: number) => Math.min(1, Math.max(0, Number.isFinite(v) ? v : 0));
const addDays = (date: Date, n: number) => new Date(date.getFullYear(), date.getMonth(), date.getDate() + n);
const midnight = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate());
/** Whole calendar days from a to b (summer time does not matter). */
const dayDiff = (a: Date, b: Date) => Math.round((Date.UTC(b.getFullYear(), b.getMonth(), b.getDate()) - Date.UTC(a.getFullYear(), a.getMonth(), a.getDate())) / DAY);

// ===========================================================================
// Feiertage
// ===========================================================================

const STATES: readonly { code: string; name: string }[] = [
  { code: "BW", name: "Baden-Württemberg" },
  { code: "BY", name: "Bayern" },
  { code: "BE", name: "Berlin" },
  { code: "BB", name: "Brandenburg" },
  { code: "HB", name: "Bremen" },
  { code: "HH", name: "Hamburg" },
  { code: "HE", name: "Hessen" },
  { code: "MV", name: "Mecklenburg-Vorpommern" },
  { code: "NI", name: "Niedersachsen" },
  { code: "NW", name: "Nordrhein-Westfalen" },
  { code: "RP", name: "Rheinland-Pfalz" },
  { code: "SL", name: "Saarland" },
  { code: "SN", name: "Sachsen" },
  { code: "ST", name: "Sachsen-Anhalt" },
  { code: "SH", name: "Schleswig-Holstein" },
  { code: "TH", name: "Thüringen" },
];

/** Easter Sunday (the Gaussian rule). */
function easterSunday(year: number): Date {
  const a = year % 19;
  const b = Math.floor(year / 100);
  const c = year % 100;
  const d = Math.floor(b / 4);
  const e = b % 4;
  const f = Math.floor((b + 8) / 25);
  const g = Math.floor((b - f + 1) / 3);
  const h = (19 * a + b - d - g + 15) % 30;
  const i = Math.floor(c / 4);
  const k = c % 4;
  const l = (32 + 2 * e + 2 * i - h - k) % 7;
  const m = Math.floor((a + 11 * h + 22 * l) / 451);
  const month = Math.floor((h + l - 7 * m + 114) / 31);
  const day = ((h + l - 7 * m + 114) % 31) + 1;
  return new Date(year, month - 1, day);
}

/** The Wednesday before 23 November. */
function bussUndBettag(year: number): Date {
  let day = new Date(year, 10, 22);
  while (day.getDay() !== 3) day = addDays(day, -1);
  return day;
}

interface HolidayRule {
  name: string;
  date: (year: number) => Date;
  /** Only in these states; everywhere when missing. */
  only?: readonly string[];
}

const fixed = (month: number, day: number) => (year: number) => new Date(year, month - 1, day);
const afterEaster = (days: number) => (year: number) => addDays(easterSunday(year), days);

const RULES: readonly HolidayRule[] = [
  { name: "Neujahr", date: fixed(1, 1) },
  { name: "Heilige Drei Könige", date: fixed(1, 6), only: ["BW", "BY", "ST"] },
  { name: "Frauentag", date: fixed(3, 8), only: ["BE", "MV"] },
  { name: "Karfreitag", date: afterEaster(-2) },
  { name: "Ostermontag", date: afterEaster(1) },
  { name: "Tag der Arbeit", date: fixed(5, 1) },
  { name: "Christi Himmelfahrt", date: afterEaster(39) },
  { name: "Pfingstmontag", date: afterEaster(50) },
  { name: "Fronleichnam", date: afterEaster(60), only: ["BW", "BY", "HE", "NW", "RP", "SL"] },
  { name: "Mariä Himmelfahrt", date: fixed(8, 15), only: ["SL"] },
  { name: "Weltkindertag", date: fixed(9, 20), only: ["TH"] },
  { name: "Tag der Deutschen Einheit", date: fixed(10, 3) },
  { name: "Reformationstag", date: fixed(10, 31), only: ["BB", "HB", "HH", "MV", "NI", "SN", "ST", "SH", "TH"] },
  { name: "Allerheiligen", date: fixed(11, 1), only: ["BW", "BY", "NW", "RP", "SL"] },
  { name: "Buß- und Bettag", date: bussUndBettag, only: ["SN"] },
  { name: "1. Weihnachtstag", date: fixed(12, 25) },
  { name: "2. Weihnachtstag", date: fixed(12, 26) },
];

interface Holiday {
  date: Date;
  name: string;
}

function holidaysOf(year: number, state: string): Holiday[] {
  return RULES.filter((rule) => !rule.only || rule.only.includes(state))
    .map((rule) => ({ date: rule.date(year), name: rule.name }))
    .sort((a, b) => a.date.getTime() - b.date.getTime());
}

/** The next `count` holidays from today on (today's included). */
function upcoming(today: Date, state: string, count: number): Holiday[] {
  const start = midnight(today).getTime();
  const all = [...holidaysOf(today.getFullYear(), state), ...holidaysOf(today.getFullYear() + 1, state)];
  return all.filter((holiday) => holiday.date.getTime() >= start).slice(0, count);
}

interface HolidaysConfig {
  state: string;
}

const HOLIDAYS_DEFAULTS: HolidaysConfig = { state: "NW" };

const stateInfo = (code: string | undefined) => STATES.find((s) => s.code === code) ?? STATES.find((s) => s.code === HOLIDAYS_DEFAULTS.state) ?? STATES[0]!;

function inText(days: number): string {
  if (days <= 0) return "heute";
  if (days === 1) return "morgen";
  if (days === 2) return "übermorgen";
  return `in ${days} Tagen`;
}

const dateText = (date: Date) => `${date.getDate()}. ${MONTHS[date.getMonth()] ?? ""}`;

/** A holiday on a Tuesday or Thursday invites a bridge day; one on a weekend is lost. */
function weekdayNote(date: Date): { text: string; kind?: "bridge" | "lost" } {
  const day = date.getDay();
  const name = WEEKDAYS[day] ?? "";
  if (day === 0 || day === 6) return { text: `${name} · leider Wochenende`, kind: "lost" };
  if (day === 2 || day === 4) return { text: `${name} · Brückentag möglich`, kind: "bridge" };
  return { text: name };
}

function Leaf({ date, today }: { date: Date; today: boolean }) {
  return (
    <span className="pk-holidays-weekend-leaf" data-today={today || undefined} aria-hidden>
      <span>{MONTH_SHORT[date.getMonth()]}</span>
      <b>{date.getDate()}</b>
    </span>
  );
}

function HolidaysTile({ config, size, preview }: DockWidgetProps<HolidaysConfig>) {
  const now = new Date(useNow(600_000, !preview));
  const [next, after] = upcoming(now, stateInfo(config.state).code, 2);
  if (!next) return <TileBox className="pk-holidays-weekend-holidays"><CalendarHeart size="1.5em" /></TileBox>;
  const days = dayDiff(now, next.date);
  if (size === "s") {
    return (
      <TileBox className="pk-holidays-weekend-holidays" tone={days === 0 ? "today" : undefined}>
        {days === 0 ? (
          <PartyPopper className="pk-holidays-weekend-glyph" size="1.9em" />
        ) : (
          <span className="nova-w-stack pk-holidays-weekend-days">
            <b>{days}</b>
            <span className="nova-w-small">{days === 1 ? "Tag" : "Tage"}</span>
          </span>
        )}
      </TileBox>
    );
  }
  return (
    <TileBox className="pk-holidays-weekend-holidays" tone={days === 0 ? "today" : undefined}>
      <Leaf date={next.date} today={days === 0} />
      <span className="nova-w-stack pk-holidays-weekend-text">
        <b className="nova-w-mid">{next.name}</b>
        <span className="nova-w-small">{days === 0 ? "heute 🎉" : `${inText(days)} · ${WEEKDAY_SHORT[next.date.getDay()]}`}</span>
        {size === "l" && after && (
          <span className="nova-w-small">
            Danach: {after.name} ({dateText(after.date)})
          </span>
        )}
      </span>
    </TileBox>
  );
}

function HolidaysCard({ config, setConfig, preview }: DockWidgetProps<HolidaysConfig>) {
  const now = new Date(useNow(600_000, !preview));
  const [picking, setPicking] = useState(false);
  const state = stateInfo(config.state);
  const list = upcoming(now, state.code, 7);
  const [hero, ...rest] = list;
  const days = hero ? dayDiff(now, hero.date) : 0;
  const todayMs = midnight(now).getTime();
  const left = holidaysOf(now.getFullYear(), state.code).filter((holiday) => holiday.date.getTime() >= todayMs).length;
  return (
    <div className="nova-w-card pk-holidays-weekend-holidays-card">
      <CardHead icon={CalendarHeart} title="Feiertage">
        <button type="button" className="nova-w-link pk-holidays-weekend-gear" aria-pressed={picking} onClick={() => setPicking((p) => !p)}>
          {picking ? (
            "Fertig"
          ) : (
            <>
              <Settings2 size={12} /> {state.code}
            </>
          )}
        </button>
      </CardHead>
      {picking ? (
        <div className="pk-holidays-weekend-states">
          <Chips label="Bundesland" value={state.code} options={STATES.map((s) => ({ value: s.code, label: s.code }))} onChange={(code) => setConfig({ state: code })} />
          <span className="pk-holidays-weekend-statename">{state.name}</span>
          <p className="nova-w-foot">Die Feiertage werden für dein Bundesland berechnet, nichts wird aus dem Netz geholt. Regionale Feiertage einzelner Gemeinden (etwa Augsburger Friedensfest) fehlen.</p>
        </div>
      ) : (
        <>
          {hero && (
            <div className="pk-holidays-weekend-hero" data-today={days === 0 || undefined}>
              <span className="pk-holidays-weekend-kicker">{days === 0 ? "Heute ist" : "Nächster Feiertag"}</span>
              <b>{days === 0 ? hero.name : `${days} ${days === 1 ? "Tag" : "Tage"}`}</b>
              {days !== 0 && <span className="pk-holidays-weekend-hero-name">{hero.name}</span>}
              <span className="pk-holidays-weekend-hero-sub">
                {days === 0 ? "Genieß den freien Tag 🎉" : `${WEEKDAYS[hero.date.getDay()]}, ${dateText(hero.date)}`}
              </span>
            </div>
          )}
          <ul className="pk-holidays-weekend-list">
            {rest.map((holiday) => {
              const d = dayDiff(now, holiday.date);
              const note = weekdayNote(holiday.date);
              return (
                <li key={holiday.date.getTime()} className="pk-holidays-weekend-item" data-today={d === 0 || undefined}>
                  <span className="pk-holidays-weekend-item-date">
                    <b>{holiday.date.getDate()}</b>
                    <span>{MONTH_SHORT[holiday.date.getMonth()]}</span>
                  </span>
                  <span className="pk-holidays-weekend-item-name">
                    <b>{holiday.name}</b>
                    <span data-bridge={note.kind === "bridge" || undefined} data-lost={note.kind === "lost" || undefined}>
                      {note.text}
                    </span>
                  </span>
                  <span className="pk-holidays-weekend-item-in">{d <= 0 ? "heute" : d === 1 ? "morgen" : `${d} Tage`}</span>
                </li>
              );
            })}
          </ul>
          <p className="nova-w-foot">
            {left > 0 ? `Noch ${left} ${left === 1 ? "Feiertag" : "Feiertage"} in ${now.getFullYear()}` : `${now.getFullYear()} sind alle Feiertage durch`} · {state.name}
          </p>
        </>
      )}
    </div>
  );
}

export const holidaysWidget = defineWidget<HolidaysConfig>({
  kind: "holidays",
  name: "Feiertage",
  description: "Die nächsten Feiertage in Deutschland: mit Countdown, Brückentagen und deinem Bundesland.",
  category: "time",
  icon: CalendarHeart,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: HOLIDAYS_DEFAULTS,
  keywords: "feiertag feiertage frei freier tag urlaub brückentag brücke ostern weihnachten pfingsten bundesland deutschland kalender countdown",
  cardWidth: 320,
  Tile: HolidaysTile,
  Card: HolidaysCard,
});

// ===========================================================================
// Bis zum Wochenende
// ===========================================================================

interface WeekendConfig {
  /** Monday: the week starts. */
  start: string;
  /** Every weekday: the day ends (Friday's is the Feierabend we count to). */
  end: string;
}

const WEEKEND_DEFAULTS: WeekendConfig = { start: "08:00", end: "16:00" };

function clockMinutes(text: string | undefined, fallback: number): number {
  const match = /^(\d{1,2}):(\d{2})$/.exec(text ?? "");
  if (!match) return fallback;
  const minutes = Number(match[1]) * 60 + Number(match[2]);
  return minutes >= 0 && minutes < 1440 ? minutes : fallback;
}

type WeekPhase = "week" | "weekend";

interface WeekState {
  phase: WeekPhase;
  /** The stretch we are in (the work week, or the weekend) and what is left of it. */
  left: number;
  fraction: number;
  /** How far each working day (Mo–Fr) is. */
  days: number[];
  /** 0 = Monday … 6 = Sunday. */
  weekday: number;
  startMinutes: number;
  endMinutes: number;
}

function weekState(now: Date, config: WeekendConfig): WeekState {
  const startMinutes = clockMinutes(config.start, 480);
  const endMinutes = Math.max(clockMinutes(config.end, 960), Math.min(startMinutes + 60, 1439));
  const t = now.getTime();
  const weekday = (now.getDay() + 6) % 7;
  const monday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - weekday);
  const at = (offset: number, minutes: number) => new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + offset, 0, minutes).getTime();
  const mondayStart = at(0, startMinutes);
  const fridayEnd = at(4, endMinutes);
  const days = [0, 1, 2, 3, 4].map((i) => clamp01((t - at(i, startMinutes)) / (at(i, endMinutes) - at(i, startMinutes))));
  let phase: WeekPhase = "week";
  let from = mondayStart;
  let to = fridayEnd;
  if (t < mondayStart) {
    phase = "weekend";
    from = at(-3, endMinutes);
    to = mondayStart;
  } else if (t >= fridayEnd) {
    phase = "weekend";
    from = fridayEnd;
    to = at(7, startMinutes);
  }
  return { phase, left: Math.max(0, to - t), fraction: clamp01((t - from) / (to - from)), days, weekday, startMinutes, endMinutes };
}

function parts(ms: number) {
  const total = Math.floor(Math.max(0, ms) / 1000);
  return { d: Math.floor(total / 86_400), h: Math.floor((total % 86_400) / 3600), m: Math.floor((total % 3600) / 60), s: total % 60 };
}

/** "2 T 4 Std", "4:12 Std", "gleich". */
function shortLeft(ms: number): string {
  const { d, h, m } = parts(ms);
  if (d > 0) return `${d} T ${h} Std`;
  if (h === 0 && m === 0) return "gleich";
  return `${h}:${pad2(m)} Std`;
}

const clockText = (minutes: number) => `${Math.floor(minutes / 60)}:${pad2(minutes % 60)}`;
const percentText = (fraction: number) => `${Math.round(clamp01(fraction) * 100)} %`;

const WEEK_NOTES = ["Neue Woche, neues Glück.", "Ein Tag ist schon geschafft.", "Bergfest! Ab jetzt geht es bergab.", "Fast geschafft.", "Endspurt, gleich ist es soweit."];

function WeekendTile({ config, size, preview }: DockWidgetProps<WeekendConfig>) {
  const now = new Date(useNow(30_000, !preview));
  const state = weekState(now, config);
  const weekend = state.phase === "weekend";
  const { d, h, m } = parts(state.left);
  const color = weekend ? "#4ade80" : "var(--dock-accent)";
  const center = weekend ? <PartyPopper size="1.2em" /> : <b className="pk-holidays-weekend-num">{d > 0 ? `${d} T` : `${h}:${pad2(m)}`}</b>;
  const [title, small] = weekend
    ? size === "l"
      ? ["Wochenende! 🎉", `noch ${shortLeft(state.left)} bis Montag`]
      : ["Wochenende!", `noch ${shortLeft(state.left)}`]
    : size === "l"
      ? [`Wochenende in ${shortLeft(state.left)}`, `Fr ${clockText(state.endMinutes)} · ${percentText(state.fraction)} der Woche`]
      : [shortLeft(state.left), "bis Wochenende"];
  return (
    <TileBox className="pk-holidays-weekend-weekend" tone={weekend ? "free" : "week"}>
      <Ring value={state.fraction} size={size === "s" ? 3.3 : 2.95} width={3.4} color={color}>
        {center}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack pk-holidays-weekend-text">
          <b className="nova-w-mid">{title}</b>
          {size === "l" && (
            <span className="pk-holidays-weekend-tilebar">
              <i style={{ width: `${(state.fraction * 100).toFixed(1)}%` }} />
            </span>
          )}
          <span className="nova-w-small">{small}</span>
        </span>
      )}
    </TileBox>
  );
}

function WeekendCard({ config, setConfig, keyboard, preview }: DockWidgetProps<WeekendConfig>) {
  const now = new Date(useNow(1000, !preview));
  const state = weekState(now, config);
  const weekend = state.phase === "weekend";
  const [settings, setSettings] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const { d, h, m, s } = parts(state.left);
  const cells: readonly [string, string][] = [
    [String(d), d === 1 ? "Tag" : "Tage"],
    [pad2(h), "Std"],
    [pad2(m), "Min"],
    [pad2(s), "Sek"],
  ];
  const note = weekend ? `Genieß es! Montag um ${clockText(state.startMinutes)} geht's weiter.` : (WEEK_NOTES[state.weekday] ?? "");
  const time = (key: "start" | "end", label: string) => (
    <label className="pk-holidays-weekend-time">
      <span>{label}</span>
      <input type="time" value={config[key]} step={300} onPointerDown={takeKeys} onFocus={takeKeys} onChange={(event) => event.target.value && setConfig({ [key]: event.target.value } as Partial<WeekendConfig>)} />
    </label>
  );
  return (
    <div className="nova-w-card pk-holidays-weekend-weekend-card" data-phase={state.phase}>
      <CardHead icon={weekend ? PartyPopper : Martini} title="Bis zum Wochenende">
        <button type="button" className="nova-w-link pk-holidays-weekend-gear" aria-pressed={settings} onClick={() => setSettings((v) => !v)}>
          {settings ? (
            "Fertig"
          ) : (
            <>
              <Settings2 size={12} /> Zeiten
            </>
          )}
        </button>
      </CardHead>
      {settings ? (
        <div className="pk-holidays-weekend-settings">
          <div className="pk-holidays-weekend-times">
            {time("start", "Wochenbeginn (Mo)")}
            {time("end", "Feierabend (Mo–Fr)")}
          </div>
          <p className="nova-w-foot">Gezählt wird bis Freitag zum Feierabend. Danach läuft das Wochenende bis Montag zum Beginn.</p>
        </div>
      ) : (
        <>
          <div className="pk-holidays-weekend-hero">
            <span className="pk-holidays-weekend-kicker">{weekend ? "Wochenende! Noch" : `Freitag ${clockText(state.endMinutes)} Uhr in`}</span>
          </div>
          <div className="pk-holidays-weekend-clock" role="timer" aria-label={shortLeft(state.left)}>
            {cells.map(([value, unit]) => (
              <span key={unit}>
                <b>{value}</b>
                <i>{unit}</i>
              </span>
            ))}
          </div>
          <div className="pk-holidays-weekend-week" aria-label={`${percentText(state.fraction)} ${weekend ? "des Wochenendes" : "der Woche"}`}>
            {[0, 1, 2, 3, 4].map((i) => (
              <span key={i} className="pk-holidays-weekend-day" data-today={(!weekend && state.weekday === i) || undefined}>
                {WEEKDAY_SHORT[(i + 1) % 7]}
                <i>
                  <i style={{ width: `${((state.days[i] ?? 0) * 100).toFixed(1)}%` }} />
                </i>
              </span>
            ))}
            <span className="pk-holidays-weekend-day" data-free data-today={weekend || undefined}>
              Sa · So
              <i>
                <i style={{ width: `${((weekend ? state.fraction : 0) * 100).toFixed(1)}%` }} />
              </i>
            </span>
          </div>
          <p className="nova-w-foot">
            {note} · {weekend ? `${percentText(state.fraction)} des Wochenendes vorbei` : `${percentText(state.fraction)} der Woche geschafft`}
          </p>
        </>
      )}
    </div>
  );
}

export const weekendWidget = defineWidget<WeekendConfig>({
  kind: "weekend",
  name: "Bis zum Wochenende",
  description: "Der Countdown bis Freitag Feierabend: mit Wochenfortschritt und einem Gruß, wenn das Wochenende da ist.",
  category: "time",
  icon: Martini,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: WEEKEND_DEFAULTS,
  keywords: "wochenende freitag feierabend countdown woche arbeitswoche bergfest samstag sonntag frei endspurt",
  cardWidth: 320,
  Tile: WeekendTile,
  Card: WeekendCard,
});
