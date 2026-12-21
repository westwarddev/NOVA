import { CalendarClock, CalendarRange, Check, Plus, Repeat, Trash2 } from "lucide-react";
import { type CSSProperties, useEffect, useRef, useState } from "react";
import { Btn, CardHead, Chips, Ring, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./daycount-yearprogress.css";

// Two small calendar widgets: Tage-Zähler (days since or until your own dates, several of them,
// yearly ones for birthdays and anniversaries) and Jahresfortschritt (how far the year, month,
// week and day have come). Both are pure arithmetic on the clock: nothing native, no animation
// in a tile; a minute's tick is all they need. A picture (`preview`) starts no timer.

const DAY = 86_400_000;
const MONTH_NAMES = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const MONTH_LETTERS = ["J", "F", "M", "A", "M", "J", "J", "A", "S", "O", "N", "D"];
const clamp01 = (v: number) => Math.min(1, Math.max(0, Number.isFinite(v) ? v : 0));

// ===========================================================================
// Tage-Zähler
// ===========================================================================

export interface DayEvent {
  id: string;
  title: string;
  /** YYYY-MM-DD. */
  date: string;
  /** Comes back every year (a birthday): it always counts to the next one. */
  repeat: boolean;
}

interface DaycountConfig {
  events: DayEvent[];
  /** The one the tile shows (the first when empty or gone). */
  shown: string;
}

const MAX_EVENTS = 8;
const DATE_PATTERN = /^(\d{4})-(\d{2})-(\d{2})$/;

/** What was saved, made safe: anything unreadable drops out. */
function readEvents(value: unknown): DayEvent[] {
  if (!Array.isArray(value)) return [];
  const out: DayEvent[] = [];
  for (const item of value as unknown[]) {
    if (typeof item !== "object" || item === null) continue;
    const e = item as Partial<DayEvent>;
    if (typeof e.id !== "string" || typeof e.date !== "string" || !DATE_PATTERN.test(e.date)) continue;
    out.push({ id: e.id, title: typeof e.title === "string" ? e.title : "", date: e.date, repeat: e.repeat === true });
    if (out.length >= MAX_EVENTS) break;
  }
  return out;
}

const dateKey = (at: Date) => `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, "0")}-${String(at.getDate()).padStart(2, "0")}`;

/** `base` moved by whole days, as YYYY-MM-DD. */
function plusDays(base: Date, days: number): string {
  return dateKey(new Date(base.getFullYear(), base.getMonth(), base.getDate() + days));
}

interface Count {
  /** Days from today: positive = still to come, negative = gone by. */
  days: number;
  /** For a yearly one: how many years the coming day makes (a birthday's age). */
  years: number | null;
  /** The day the count aims at or comes from (UTC midnight). */
  on: number;
}

/** How far `event` is from `today`. */
export function countFor(event: DayEvent, today: Date): Count | null {
  const m = DATE_PATTERN.exec(event.date);
  if (!m) return null;
  const y = Number(m[1]);
  const mo = Number(m[2]) - 1;
  const d = Number(m[3]);
  const now = Date.UTC(today.getFullYear(), today.getMonth(), today.getDate());
  if (!event.repeat) {
    const on = Date.UTC(y, mo, d);
    return { days: Math.round((on - now) / DAY), years: null, on };
  }
  let year = today.getFullYear();
  let on = Date.UTC(year, mo, d);
  if (on < now) {
    year += 1;
    on = Date.UTC(year, mo, d);
  }
  return { days: Math.round((on - now) / DAY), years: year - y, on };
}

/** "1 Jahr, 2 Monate, 1 Woche, 3 Tage" for `span` days around `from` (UTC midnight): the
 * calendar's own months, not 30 days each. Empty under a week. */
export function spanWords(from: number, to: number): string {
  const a = new Date(Math.min(from, to));
  const b = new Date(Math.max(from, to));
  let months = (b.getUTCFullYear() - a.getUTCFullYear()) * 12 + b.getUTCMonth() - a.getUTCMonth();
  if (b.getUTCDate() < a.getUTCDate()) months -= 1;
  months = Math.max(0, months);
  const total = a.getUTCMonth() + months;
  const lastOfMonth = new Date(Date.UTC(a.getUTCFullYear() + Math.floor(total / 12), (total % 12) + 1, 0)).getUTCDate();
  const anchor = Date.UTC(a.getUTCFullYear() + Math.floor(total / 12), total % 12, Math.min(a.getUTCDate(), lastOfMonth));
  const rest = Math.max(0, Math.round((b.getTime() - anchor) / DAY));
  const parts: string[] = [];
  const years = Math.floor(months / 12);
  if (years) parts.push(`${years} ${years === 1 ? "Jahr" : "Jahre"}`);
  if (months % 12) parts.push(`${months % 12} ${months % 12 === 1 ? "Monat" : "Monate"}`);
  if (Math.floor(rest / 7)) parts.push(`${Math.floor(rest / 7)} ${Math.floor(rest / 7) === 1 ? "Woche" : "Wochen"}`);
  if (rest % 7) parts.push(`${rest % 7} ${rest % 7 === 1 ? "Tag" : "Tage"}`);
  return parts.length > 1 ? parts.join(", ") : "";
}

const unit = (days: number) => (Math.abs(days) === 1 ? "Tag" : "Tage");

/** "noch 12 Tage", "heute", "seit 3 Tagen". */
export function countWords(days: number): string {
  if (days === 0) return "heute";
  const n = Math.abs(days).toLocaleString("de-DE");
  return days > 0 ? `noch ${n} ${unit(days)}` : `seit ${n} ${days === -1 ? "Tag" : "Tagen"}`;
}

const TONE_AHEAD = "var(--dock-accent)";
const TONE_TODAY = "#fcd34d";
const TONE_GONE = "#c4b5fd";
const toneOf = (days: number) => (days === 0 ? TONE_TODAY : days > 0 ? TONE_AHEAD : TONE_GONE);

/** What the picture (gallery, studio) shows while nothing is set up. */
function sampleEvents(today: Date): DayEvent[] {
  return [
    { id: "s1", title: "Urlaub", date: plusDays(today, 23), repeat: false },
    { id: "s2", title: "Zusammen seit", date: plusDays(today, -412), repeat: false },
    { id: "s3", title: "Geburtstag", date: plusDays(today, 87), repeat: true },
  ];
}

function useEvents(config: DaycountConfig, preview: boolean, today: Date): { events: DayEvent[]; sample: boolean } {
  const events = readEvents(config.events);
  if (preview && events.length === 0) return { events: sampleEvents(today), sample: true };
  return { events, sample: false };
}

function DaycountTile({ config, size, preview }: DockWidgetProps<DaycountConfig>) {
  const today = new Date(useNow(60_000, !preview));
  const { events } = useEvents(config, preview, today);
  const event = events.find((e) => e.id === config.shown) ?? events[0];
  const count = event ? countFor(event, today) : null;
  if (!event || !count) {
    return (
      <TileBox className="pk-daycount-yearprogress-tile">
        <span className="pk-daycount-yearprogress-empty">
          <CalendarClock size="1.7em" strokeWidth={2} aria-hidden />
          {size !== "s" && <span className="nova-w-small">Datum wählen</span>}
        </span>
      </TileBox>
    );
  }
  const days = count.days;
  const text = Math.abs(days).toLocaleString("de-DE");
  const caption = days === 0 ? "heute" : days > 0 ? "noch" : "seit";
  const style = { "--pk-c": toneOf(days) } as CSSProperties;
  const scale = text.length <= 3 ? 1.55 : text.length <= 5 ? 1.2 : 0.95;
  const number = (
    <span className="pk-daycount-yearprogress-num" style={{ fontSize: `${scale}em` }}>
      {text}
    </span>
  );
  if (size === "s") {
    return (
      <TileBox className="pk-daycount-yearprogress-tile" style={style}>
        <span className="pk-daycount-yearprogress-s">
          <em>{caption}</em>
          {number}
          <small>{unit(days)}</small>
        </span>
      </TileBox>
    );
  }
  const words = spanWords(count.on, Date.UTC(today.getFullYear(), today.getMonth(), today.getDate()));
  return (
    <TileBox className="pk-daycount-yearprogress-tile" style={style}>
      <span className="pk-daycount-yearprogress-m">
        {number}
        <small>{unit(days)}</small>
      </span>
      <span className="nova-w-stack pk-daycount-yearprogress-text">
        <b className="nova-w-mid">{event.title || "Ohne Namen"}</b>
        <span className="nova-w-small">{days === 0 ? (count.years ? `${count.years}. Mal heute!` : "heute!") : size === "l" && words ? `${caption} ${words}` : days > 0 ? "noch" : "her"}</span>
      </span>
    </TileBox>
  );
}

function DaycountCard({ config, setConfig, keyboard, preview }: DockWidgetProps<DaycountConfig>) {
  const today = new Date(useNow(60_000, !preview));
  const { events, sample } = useEvents(config, preview, today);
  const shown = events.find((e) => e.id === config.shown) ?? events[0];
  const count = shown ? countFor(shown, today) : null;
  const [title, setTitle] = useState("");
  const [date, setDate] = useState("");
  const [repeat, setRepeat] = useState(false);
  const [armed, setArmed] = useState<string | null>(null);
  const todayMs = Date.UTC(today.getFullYear(), today.getMonth(), today.getDate());

  // A second click on the bin deletes; if it doesn't come the first one is forgotten.
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(null), 3000);
    return () => clearTimeout(timer);
  }, [armed]);
  const give = useRef(keyboard);
  give.current = keyboard;
  useEffect(() => () => give.current(false), []);

  const full = events.length >= MAX_EVENTS;
  const ready = DATE_PATTERN.test(date) && !full && !sample;
  const add = () => {
    if (!ready) return;
    const id = `${Date.now().toString(36)}${Math.floor(Math.random() * 1296).toString(36)}`;
    setConfig({ events: [...events, { id, title: title.trim(), date, repeat }], shown: events.length === 0 ? id : config.shown });
    setTitle("");
    setDate("");
    setRepeat(false);
  };
  const remove = (id: string) => {
    if (sample) return;
    if (armed !== id) {
      setArmed(id);
      return;
    }
    setArmed(null);
    setConfig({ events: events.filter((e) => e.id !== id), shown: config.shown === id ? "" : config.shown });
  };

  return (
    <div className="nova-w-card pk-daycount-yearprogress-card" style={{ "--pk-c": count ? toneOf(count.days) : TONE_AHEAD } as CSSProperties}>
      <CardHead icon={CalendarClock} title="Tage-Zähler">
        {events.length} / {MAX_EVENTS}
      </CardHead>
      {shown && count ? (
        <div className="pk-daycount-yearprogress-hero">
          <b>{Math.abs(count.days).toLocaleString("de-DE")}</b>
          <span className="pk-daycount-yearprogress-hero-line">
            {count.days === 0 ? "Heute ist es so weit!" : `${unit(count.days)} ${count.days > 0 ? "bis" : "seit"} ${shown.title || "dem Tag"}`}
          </span>
          {(count.years !== null || spanWords(count.on, todayMs)) && (
            <span className="pk-daycount-yearprogress-hero-sub">{count.years !== null && count.years > 0 ? `${count.years}. Wiederkehr${spanWords(count.on, todayMs) ? " · " : ""}` : ""}{spanWords(count.on, todayMs)}</span>
          )}
        </div>
      ) : (
        <div className="pk-daycount-yearprogress-hero">
          <b>–</b>
          <span className="pk-daycount-yearprogress-hero-line">Leg unten dein erstes Datum an.</span>
        </div>
      )}
      {events.length > 0 && (
        <ul className="pk-daycount-yearprogress-list">
          {events.map((event) => {
            const c = countFor(event, today);
            const on = event.id === shown?.id;
            return (
              <li key={event.id} className="pk-daycount-yearprogress-row" data-on={on || undefined} style={{ "--pk-c": c ? toneOf(c.days) : TONE_AHEAD } as CSSProperties}>
                <button type="button" className="pk-daycount-yearprogress-pick" aria-pressed={on} aria-label={`${event.title || "Ohne Namen"} im Dock zeigen`} onClick={() => !sample && setConfig({ shown: event.id })}>
                  <span className="pk-daycount-yearprogress-dot" aria-hidden>
                    {on && <Check size={9} strokeWidth={3.4} />}
                  </span>
                  <span className="pk-daycount-yearprogress-row-text">
                    <b>
                      {event.title || "Ohne Namen"}
                      {event.repeat && <Repeat size={10} strokeWidth={2.4} aria-label="jährlich" />}
                    </b>
                    <small>{new Date(`${event.date}T12:00:00`).toLocaleDateString("de-DE", { day: "numeric", month: "long", year: "numeric" })}</small>
                  </span>
                  <em>{c ? countWords(c.days) : "?"}</em>
                </button>
                <button type="button" className="pk-daycount-yearprogress-bin" data-armed={armed === event.id || undefined} aria-label={armed === event.id ? "Wirklich entfernen" : "Entfernen"} title={armed === event.id ? "Nochmal klicken zum Entfernen" : "Entfernen"} onClick={() => remove(event.id)}>
                  {armed === event.id ? <Check size={13} strokeWidth={2.8} /> : <Trash2 size={13} strokeWidth={2.2} />}
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <div className="pk-daycount-yearprogress-add">
        <label className="nova-w-field">
          <span>Was</span>
          <input value={title} maxLength={32} placeholder="z. B. Urlaub" onPointerDown={() => keyboard(true)} onFocus={() => keyboard(true)} onChange={(event) => setTitle(event.target.value)} onKeyDown={(event) => event.key === "Enter" && add()} />
        </label>
        <label className="nova-w-field">
          <span>Wann</span>
          <input type="date" value={date} onPointerDown={() => keyboard(true)} onChange={(event) => setDate(event.target.value)} />
        </label>
        <div className="pk-daycount-yearprogress-add-end">
          <Chips
            label="Wiederholung"
            value={repeat ? "year" : "once"}
            options={[
              { value: "once", label: "Einmalig" },
              { value: "year", label: "Jedes Jahr" },
            ]}
            onChange={(value) => setRepeat(value === "year")}
          />
          <Btn tone="primary" disabled={!ready} onClick={add} label="Datum hinzufügen">
            <Plus size={14} strokeWidth={2.6} aria-hidden />
            Hinzufügen
          </Btn>
        </div>
      </div>
    </div>
  );
}

export const daycountWidget = defineWidget<DaycountConfig>({
  kind: "daycount",
  name: "Tage-Zähler",
  description: "Wie viele Tage seit oder bis zu deinen eigenen Daten: Urlaub, Jahrestag, Geburtstag.",
  category: "time",
  icon: CalendarClock,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { events: [], shown: "" },
  keywords: "tage zähler seit bis datum jahrestag geburtstag urlaub countdown zählen days since until anniversary",
  cardWidth: 310,
  Tile: DaycountTile,
  Card: DaycountCard,
});

// ===========================================================================
// Jahresfortschritt
// ===========================================================================

type PeriodId = "year" | "month" | "week" | "day";

interface YearConfig {
  /** The period the small tile's ring shows. */
  focus: PeriodId;
  /** Digits after the comma. */
  decimals: number;
}

interface Period {
  id: PeriodId;
  label: string;
  color: string;
  detail: string;
  of: string;
  fraction: number;
  left: number;
}

const PERIOD_LOOK: Record<PeriodId, { label: string; color: string }> = {
  year: { label: "Jahr", color: "var(--dock-accent)" },
  month: { label: "Monat", color: "#c4b5fd" },
  week: { label: "Woche", color: "#5eead4" },
  day: { label: "Tag", color: "#fcd34d" },
};
const FOCUS_OPTIONS = (Object.keys(PERIOD_LOOK) as PeriodId[]).map((id) => ({ value: id, label: PERIOD_LOOK[id].label }));
const DECIMAL_OPTIONS = [
  { value: 0, label: "Ganz" },
  { value: 1, label: "1 Stelle" },
  { value: 2, label: "2 Stellen" },
];

function periodRange(id: PeriodId, at: Date): [number, number] {
  const y = at.getFullYear();
  const m = at.getMonth();
  const d = at.getDate();
  switch (id) {
    case "day":
      return [new Date(y, m, d).getTime(), new Date(y, m, d + 1).getTime()];
    case "week": {
      const back = (at.getDay() + 6) % 7;
      return [new Date(y, m, d - back).getTime(), new Date(y, m, d - back + 7).getTime()];
    }
    case "month":
      return [new Date(y, m, 1).getTime(), new Date(y, m + 1, 1).getTime()];
    case "year":
      return [new Date(y, 0, 1).getTime(), new Date(y + 1, 0, 1).getTime()];
  }
}

/** The ISO week number (Monday first; week 1 holds the year's first Thursday). */
export function isoWeek(at: Date): number {
  const d = new Date(Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()));
  d.setUTCDate(d.getUTCDate() - ((d.getUTCDay() + 6) % 7) + 3);
  return 1 + Math.floor((d.getTime() - Date.UTC(d.getUTCFullYear(), 0, 1)) / DAY / 7);
}

/** "noch 14 Min.", "noch 5 Std.", "noch 18 Tage". */
function leftWords(ms: number): string {
  const minutes = Math.max(0, Math.ceil(ms / 60_000));
  if (minutes < 60) return `noch ${minutes} Min.`;
  const hours = Math.floor(minutes / 60);
  if (hours < 48) return `noch ${hours} Std.`;
  const days = Math.ceil(ms / DAY);
  return `noch ${days} Tage`;
}

export function periodsAt(at: Date): Period[] {
  const t = at.getTime();
  const [yearStart, yearEnd] = periodRange("year", at);
  const yearDays = Math.round((yearEnd - yearStart) / DAY);
  const yearDay = Math.floor((new Date(at.getFullYear(), at.getMonth(), at.getDate()).getTime() - yearStart) / DAY + 0.5) + 1;
  const monthDays = new Date(at.getFullYear(), at.getMonth() + 1, 0).getDate();
  const details: Record<PeriodId, { detail: string; of: string }> = {
    year: { detail: `${at.getFullYear()} · Q${Math.floor(at.getMonth() / 3) + 1}`, of: `Tag ${yearDay} von ${yearDays}` },
    month: { detail: MONTH_NAMES[at.getMonth()] ?? "", of: `Tag ${at.getDate()} von ${monthDays}` },
    week: { detail: `KW ${isoWeek(at)}`, of: `Tag ${((at.getDay() + 6) % 7) + 1} von 7` },
    day: { detail: at.toLocaleDateString("de-DE", { weekday: "long" }), of: `Stunde ${at.getHours() + 1} von 24` },
  };
  return (["year", "month", "week", "day"] as const).map((id) => {
    const [start, end] = periodRange(id, at);
    return { id, ...PERIOD_LOOK[id], ...details[id], fraction: clamp01((t - start) / (end - start)), left: Math.max(0, end - t) };
  });
}

/** How far each month of the year has come (0–1): the strip's twelve cells. */
export function monthFractions(at: Date): number[] {
  const y = at.getFullYear();
  const t = at.getTime();
  return Array.from({ length: 12 }, (_, i) => {
    const start = new Date(y, i, 1).getTime();
    const end = new Date(y, i + 1, 1).getTime();
    return clamp01((t - start) / (end - start));
  });
}

/** Rounded down, so it never says 100 before the end: "95,8". */
export function percentText(fraction: number, decimals: number): string {
  const digits = Math.min(2, Math.max(0, Math.round(decimals)));
  const scale = 10 ** digits;
  const value = Math.floor(clamp01(fraction) * 100 * scale + 1e-9) / scale;
  return value.toLocaleString("de-DE", { minimumFractionDigits: digits, maximumFractionDigits: digits });
}

function MonthStrip({ at, letters }: { at: Date; letters?: boolean }) {
  const fractions = monthFractions(at);
  const current = at.getMonth();
  return (
    <span className="pk-daycount-yearprogress-strip" data-letters={letters || undefined} aria-hidden>
      {fractions.map((f, i) => (
        <span key={i} className="pk-daycount-yearprogress-cell" data-now={i === current || undefined}>
          <i style={{ width: `${(f * 100).toFixed(1)}%` }} />
          {letters && <em>{MONTH_LETTERS[i]}</em>}
        </span>
      ))}
    </span>
  );
}

function YearTile({ config, size, preview }: DockWidgetProps<YearConfig>) {
  const at = new Date(useNow(60_000, !preview));
  const periods = periodsAt(at);
  const focus = periods.find((p) => p.id === config.focus) ?? periods[0]!;
  const year = periods[0]!;
  const decimals = Number.isFinite(config.decimals) ? config.decimals : 0;
  if (size === "s") {
    const text = percentText(focus.fraction, 0);
    return (
      <TileBox className="pk-daycount-yearprogress-tile" style={{ "--pk-c": focus.color } as CSSProperties}>
        <Ring value={focus.fraction} size={3.3} width={3.3} color={focus.color}>
          <span className="pk-daycount-yearprogress-ring">
            <b style={{ fontSize: text.length > 2 ? "0.9em" : "1.15em" }}>{text}</b>
            <small>{focus.label}</small>
          </span>
        </Ring>
      </TileBox>
    );
  }
  return (
    <TileBox className="pk-daycount-yearprogress-tile" style={{ "--pk-c": year.color } as CSSProperties}>
      {size === "l" && (
        <Ring value={year.fraction} size={2.9} width={3.6} color={year.color}>
          <span className="pk-daycount-yearprogress-ring">
            <b style={{ fontSize: "0.95em" }}>{at.getFullYear() % 100}</b>
          </span>
        </Ring>
      )}
      <span className="nova-w-stack pk-daycount-yearprogress-wide">
        <span className="pk-daycount-yearprogress-line">
          <b>{percentText(year.fraction, decimals)}</b>
          <small>%</small>
          <em>{size === "l" ? `${year.detail}` : year.detail.slice(0, 4)}</em>
        </span>
        <MonthStrip at={at} />
        <span className="nova-w-small">{size === "l" ? `${year.of} · ${leftWords(year.left)}` : leftWords(year.left)}</span>
      </span>
    </TileBox>
  );
}

function YearCard({ config, setConfig, preview }: DockWidgetProps<YearConfig>) {
  const at = new Date(useNow(10_000, !preview));
  const periods = periodsAt(at);
  const year = periods[0]!;
  const decimals = Number.isFinite(config.decimals) ? config.decimals : 0;
  const focus = periods.find((p) => p.id === config.focus)?.id ?? "year";
  return (
    <div className="nova-w-card pk-daycount-yearprogress-card" style={{ "--pk-c": year.color } as CSSProperties}>
      <CardHead icon={CalendarRange} title="Jahresfortschritt">
        {at.toLocaleDateString("de-DE", { weekday: "short", day: "numeric", month: "short" })}
      </CardHead>
      <div className="pk-daycount-yearprogress-hero">
        <b>
          {percentText(year.fraction, decimals)}
          <small> %</small>
        </b>
        <span className="pk-daycount-yearprogress-hero-line">
          {year.detail} · {year.of}
        </span>
        <span className="pk-daycount-yearprogress-hero-sub">{leftWords(year.left)} bis Neujahr</span>
      </div>
      <MonthStrip at={at} letters />
      <div className="pk-daycount-yearprogress-bars">
        {periods.slice(1).map((p) => (
          <div key={p.id} className="pk-daycount-yearprogress-bar" style={{ "--pk-c": p.color } as CSSProperties}>
            <span className="pk-daycount-yearprogress-bar-top">
              <b>{p.label}</b>
              <span>{p.detail}</span>
              <em>{leftWords(p.left)}</em>
            </span>
            <span className="pk-daycount-yearprogress-bar-row">
              <span className="pk-daycount-yearprogress-track">
                <i style={{ width: `${(p.fraction * 100).toFixed(2)}%` }} />
              </span>
              <strong>{percentText(p.fraction, decimals)} %</strong>
            </span>
          </div>
        ))}
      </div>
      <div className="pk-daycount-yearprogress-set">
        <span>Im Dock</span>
        <Chips label="Im Dock zeigen" value={focus} options={FOCUS_OPTIONS} onChange={(value) => setConfig({ focus: value })} />
      </div>
      <div className="pk-daycount-yearprogress-set">
        <span>Genau</span>
        <Chips label="Nachkommastellen" value={Math.min(2, Math.max(0, Math.round(decimals)))} options={DECIMAL_OPTIONS} onChange={(value) => setConfig({ decimals: value })} />
      </div>
    </div>
  );
}

export const yearprogressWidget = defineWidget<YearConfig>({
  kind: "yearprogress",
  name: "Jahresfortschritt",
  description: "Wie weit Jahr, Monat, Woche und Tag in Prozent schon sind, mit Monatsleiste.",
  category: "time",
  icon: CalendarRange,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { focus: "year", decimals: 1 },
  keywords: "jahr fortschritt prozent monat woche tag kalenderwoche quartal verbleibend neujahr year progress percent",
  cardWidth: 320,
  Tile: YearTile,
  Card: YearCard,
});
