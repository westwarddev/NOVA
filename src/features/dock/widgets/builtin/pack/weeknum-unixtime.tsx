import { CalendarRange, Check, ChevronLeft, ChevronRight, Copy, Hash } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { copyText, useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./weeknum-unixtime.css";

const DAY = 86_400_000;
const WEEKDAYS = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"] as const;
/** For pictures (gallery, studio): Thursday, 17 December 2026, noon (week 51). */
const SAMPLE_DATE = new Date(2026, 11, 17, 12, 0, 0);
const SAMPLE_UNIX_MS = Date.UTC(2026, 11, 17, 11, 0, 0);

// ---------------------------------------------------------------------------
// Kalenderwoche
// ---------------------------------------------------------------------------

/** The ISO 8601 week of a day (Monday first, week 1 holds the first Thursday) and its week-year. */
export function isoWeek(date: Date): { week: number; year: number } {
  const day = new Date(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()));
  day.setUTCDate(day.getUTCDate() + 4 - (day.getUTCDay() || 7));
  const year = day.getUTCFullYear();
  const week = Math.ceil(((day.getTime() - Date.UTC(year, 0, 1)) / DAY + 1) / 7);
  return { week, year };
}

/** How many weeks an ISO year has (52 or 53). */
function weeksInYear(year: number): number {
  return isoWeek(new Date(year, 11, 28)).week;
}

/** The Monday of the week `date` is in (local, midnight). */
function mondayOf(date: Date): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() - ((date.getDay() + 6) % 7));
}

function addDays(date: Date, days: number): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);
}

const sameDay = (a: Date, b: Date) => a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();

/** 1-based day of the year. */
function dayOfYear(date: Date): number {
  return Math.round((new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime() - new Date(date.getFullYear(), 0, 1).getTime()) / DAY) + 1;
}

const shortDate = (date: Date) => date.toLocaleDateString("de-DE", { day: "numeric", month: "short" });
const longDate = (date: Date) => date.toLocaleDateString("de-DE", { weekday: "short", day: "numeric", month: "short" });

function useToday(preview: boolean): Date {
  const now = useNow(60_000, !preview);
  return preview ? SAMPLE_DATE : new Date(now);
}

function WeekTile({ size, preview }: DockWidgetProps) {
  const today = useToday(preview);
  const { week } = isoWeek(today);
  const todayIndex = (today.getDay() + 6) % 7;
  return (
    <TileBox className="pk-weeknum-unixtime-weektile">
      {size === "s" ? (
        <span className="pk-weeknum-unixtime-col">
          <span className="pk-weeknum-unixtime-kw">KW</span>
          <b className="pk-weeknum-unixtime-kwnum">{week}</b>
        </span>
      ) : (
        <>
          <span className="pk-weeknum-unixtime-col">
            <span className="pk-weeknum-unixtime-kw">KW</span>
            <b className="pk-weeknum-unixtime-kwnum">{week}</b>
          </span>
          <span className="pk-weeknum-unixtime-side">
            <b className="nova-w-mid">{today.toLocaleDateString("de-DE", { weekday: "long" })}</b>
            <span className="nova-w-small">{today.toLocaleDateString("de-DE", { day: "numeric", month: "long" })}</span>
            {size === "l" && (
              <span className="pk-weeknum-unixtime-days" aria-hidden>
                {WEEKDAYS.map((label, index) => (
                  <i key={label} data-past={index < todayIndex || undefined} data-today={index === todayIndex || undefined} />
                ))}
              </span>
            )}
          </span>
        </>
      )}
    </TileBox>
  );
}

function CopyButton({ text, label, keyboard }: { text: string; label: string; keyboard: (on: boolean) => void }) {
  const [done, setDone] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  const copy = () => {
    void copyText(text, keyboard).then((ok) => {
      if (!ok) return;
      setDone(true);
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setDone(false), 1400);
    });
  };
  return (
    <button type="button" className="pk-weeknum-unixtime-copy" data-done={done || undefined} aria-label={done ? "Kopiert" : label} title={done ? "Kopiert" : label} onClick={copy}>
      {done ? <Check size={14} strokeWidth={3} /> : <Copy size={13} />}
    </button>
  );
}

function WeekCard({ preview, keyboard }: DockWidgetProps) {
  const today = useToday(preview);
  const [offset, setOffset] = useState(0);
  const shown = addDays(today, offset * 7);
  const { week, year } = isoWeek(shown);
  const monday = mondayOf(shown);
  const sunday = addDays(monday, 6);
  const days = WEEKDAYS.map((label, index) => ({ label, date: addDays(monday, index) }));
  const total = weeksInYear(year);
  const todayWeek = isoWeek(today);
  const here = offset === 0;
  const left = here ? 6 - ((today.getDay() + 6) % 7) : null;
  const yearDays = new Date(today.getFullYear(), 11, 31).getTime() - new Date(today.getFullYear(), 0, 1).getTime();
  const yearLength = Math.round(yearDays / DAY) + 1;
  const relative = offset === 0 ? "Diese Woche" : offset === 1 ? "Nächste Woche" : offset === -1 ? "Letzte Woche" : offset > 0 ? `In ${offset} Wochen` : `Vor ${-offset} Wochen`;
  return (
    <div className="nova-w-card" style={{ "--w-color": "#7dd3fc" } as CSSProperties}>
      <CardHead icon={CalendarRange} title="Kalenderwoche">
        {relative}
      </CardHead>
      <div className="pk-weeknum-unixtime-hero">
        <Btn label="Vorherige Woche" round onClick={() => setOffset((value) => value - 1)}>
          <ChevronLeft size={16} />
        </Btn>
        <div>
          <b>KW {week}</b>
          <span>
            {shortDate(monday)} – {sunday.toLocaleDateString("de-DE", { day: "numeric", month: "short", year: "numeric" })}
          </span>
        </div>
        <Btn label="Nächste Woche" round onClick={() => setOffset((value) => value + 1)}>
          <ChevronRight size={16} />
        </Btn>
      </div>
      <div className="pk-weeknum-unixtime-grid" role="list" aria-label="Tage der Woche">
        {days.map((day, index) => (
          <span key={day.label} role="listitem" data-today={sameDay(day.date, today) || undefined} data-weekend={index >= 5 || undefined} title={longDate(day.date)}>
            {day.label}
            <b>{day.date.getDate()}</b>
          </span>
        ))}
      </div>
      <div className="pk-weeknum-unixtime-facts">
        <span>
          Woche im Jahr
          <b>
            {week} von {total}
          </b>
        </span>
        <span>
          Tag im Jahr
          <b>
            {dayOfYear(here ? today : shown)} von {yearLength}
          </b>
        </span>
        <span>
          {here ? "Noch in dieser Woche" : "Heute ist"}
          <b>{here ? (left === 0 ? "letzter Tag" : `${left} ${left === 1 ? "Tag" : "Tage"}`) : `KW ${todayWeek.week}`}</b>
        </span>
        <span>
          Bis Jahresende
          <b>{Math.max(0, total - todayWeek.week)} Wochen</b>
        </span>
      </div>
      <div className="nova-w-row nova-w-row-center">
        <Btn wide disabled={here} onClick={() => setOffset(0)}>
          Heute
        </Btn>
        <CopyButton text={`KW ${week}/${year}`} label="KW kopieren" keyboard={keyboard} />
      </div>
    </div>
  );
}

export const weeknumWidget = defineWidget<Record<string, unknown>>({
  kind: "weeknum",
  name: "Kalenderwoche",
  description: "Die aktuelle KW groß, mit Datum und Wochentagen – blättere durch die Wochen.",
  category: "time",
  icon: CalendarRange,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "kw woche wochennummer kalender datum iso 8601 jahr tag woche",
  cardWidth: 310,
  Tile: WeekTile,
  Card: WeekCard,
});

// ---------------------------------------------------------------------------
// Zeitstempel
// ---------------------------------------------------------------------------

interface UnixConfig {
  unit: "s" | "ms";
}

const UNIT_OPTIONS = [
  { value: "s" as const, label: "Sekunden" },
  { value: "ms" as const, label: "Millisekunden" },
];

function useUnixNow(preview: boolean, active = true): number {
  const now = useNow(1000, active && !preview);
  return preview ? SAMPLE_UNIX_MS : now;
}

const unixOf = (ms: number, unit: "s" | "ms") => (unit === "ms" ? ms : Math.floor(ms / 1000));

function UnixTile({ size, preview, config }: DockWidgetProps<UnixConfig>) {
  const now = useUnixNow(preview);
  const text = String(unixOf(now, config.unit));
  const local = new Date(now).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  return (
    <TileBox className="pk-weeknum-unixtime-unixtile">
      {size === "s" ? (
        <span className="pk-weeknum-unixtime-col" aria-label={`Unix-Zeit ${text}`}>
          <span className="pk-weeknum-unixtime-digits">{text.slice(0, 4)}</span>
          <span className="pk-weeknum-unixtime-digits">{text.slice(4, 10)}</span>
          {text.length > 10 && <span className="pk-weeknum-unixtime-digits">{text.slice(10)}</span>}
        </span>
      ) : (
        <span className="pk-weeknum-unixtime-col">
          <span className="pk-weeknum-unixtime-tag">UNIX</span>
          <b className="pk-weeknum-unixtime-digits pk-weeknum-unixtime-digits-big">{text}</b>
          {size === "l" && <span className="nova-w-small">{local} Uhr</span>}
        </span>
      )}
    </TileBox>
  );
}

/** Seconds or milliseconds: from 1e11 on (year 5138 as seconds) a number is milliseconds. */
export function parseStamp(text: string): { ms: number; guessed: "s" | "ms" } | null {
  const clean = text.trim().replace(/[\s'_.]/g, "");
  if (!/^-?\d{1,16}$/.test(clean)) return null;
  const value = Number(clean);
  if (!Number.isSafeInteger(value)) return null;
  const guessed = Math.abs(value) >= 1e11 ? "ms" : "s";
  const ms = guessed === "ms" ? value : value * 1000;
  return Number.isNaN(new Date(ms).getTime()) ? null : { ms, guessed };
}

const pad = (n: number) => String(n).padStart(2, "0");

/** A value for <input type="datetime-local">, local time to the second. */
function toLocalInput(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/** "vor 3 Std.", "in 2 Tagen" */
export function relativeTime(diffMs: number): string {
  const abs = Math.abs(diffMs);
  const units: readonly [number, string, string][] = [
    [365 * DAY, "Jahr", "Jahren"],
    [30 * DAY, "Monat", "Monaten"],
    [DAY, "Tag", "Tagen"],
    [3_600_000, "Std.", "Std."],
    [60_000, "Min.", "Min."],
  ];
  if (abs < 5000) return "jetzt";
  for (const [size, one, many] of units) {
    if (abs >= size) {
      const n = Math.floor(abs / size);
      const word = n === 1 ? one : many;
      return diffMs < 0 ? `vor ${n} ${word}` : `in ${n} ${word}`;
    }
  }
  const seconds = Math.floor(abs / 1000);
  return diffMs < 0 ? `vor ${seconds} Sek.` : `in ${seconds} Sek.`;
}

const fullDate = (ms: number) => new Date(ms).toLocaleString("de-DE", { weekday: "short", day: "2-digit", month: "2-digit", year: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit" });

function UnixCard({ preview, config, setConfig, keyboard }: DockWidgetProps<UnixConfig>) {
  const now = useUnixNow(preview);
  const [stamp, setStamp] = useState(() => String(Math.floor((preview ? SAMPLE_UNIX_MS : Date.now()) / 1000)));
  const [when, setWhen] = useState(() => toLocalInput(preview ? SAMPLE_UNIX_MS : Date.now()));
  // The keyboard goes back to the dock when the card closes while a field is focused.
  const release = useRef(keyboard);
  release.current = keyboard;
  useEffect(() => () => release.current(false), []);

  const parsed = parseStamp(stamp);
  const whenMs = when ? new Date(when).getTime() : Number.NaN;
  const whenOk = Number.isFinite(whenMs);
  const whenUnix = whenOk ? String(unixOf(whenMs, config.unit)) : "";
  const field = {
    onPointerDown: () => keyboard(true),
    onFocus: () => keyboard(true),
    onBlur: () => keyboard(false),
  };
  return (
    <div className="nova-w-card" style={{ "--w-color": "#a5b4fc" } as CSSProperties}>
      <CardHead icon={Hash} title="Zeitstempel">
        Unix-Zeit
      </CardHead>
      <Chips label="Einheit" value={config.unit} options={UNIT_OPTIONS} onChange={(unit) => setConfig({ unit })} />
      <div className="pk-weeknum-unixtime-live">
        <b>{unixOf(now, config.unit)}</b>
        <CopyButton text={String(unixOf(now, config.unit))} label="Zeitstempel kopieren" keyboard={keyboard} />
      </div>

      <div className="pk-weeknum-unixtime-box">
        <span className="pk-weeknum-unixtime-label">Zeitstempel → Datum</span>
        <input inputMode="numeric" spellCheck={false} placeholder="z. B. 1797508800" value={stamp} aria-label="Zeitstempel" aria-invalid={stamp.trim() !== "" && !parsed} onChange={(event) => setStamp(event.target.value)} {...field} />
        {parsed ? (
          <>
            <div className="pk-weeknum-unixtime-out">
              <span>
                <small>Lokal · erkannt als {parsed.guessed === "ms" ? "Millisekunden" : "Sekunden"}</small>
                <b>{fullDate(parsed.ms)}</b>
              </span>
              <CopyButton text={fullDate(parsed.ms)} label="Datum kopieren" keyboard={keyboard} />
            </div>
            <div className="pk-weeknum-unixtime-out">
              <span>
                <small>UTC · ISO 8601</small>
                <b>{new Date(parsed.ms).toISOString()}</b>
              </span>
              <CopyButton text={new Date(parsed.ms).toISOString()} label="ISO-Datum kopieren" keyboard={keyboard} />
            </div>
            <div className="pk-weeknum-unixtime-out">
              <span>
                <small>Von jetzt aus</small>
                <b>{relativeTime(parsed.ms - (preview ? SAMPLE_UNIX_MS : now))}</b>
              </span>
            </div>
          </>
        ) : (
          <div className="pk-weeknum-unixtime-out">
            <span>
              <small>{stamp.trim() === "" ? "Tipp eine Zahl ein." : "Das ist keine gültige Zahl."}</small>
            </span>
          </div>
        )}
        <div className="nova-w-row">
          <Btn onClick={() => setStamp(String(Math.floor((preview ? SAMPLE_UNIX_MS : Date.now()) / 1000)))}>Jetzt</Btn>
        </div>
      </div>

      <div className="pk-weeknum-unixtime-box">
        <span className="pk-weeknum-unixtime-label">Datum → Zeitstempel</span>
        <input type="datetime-local" step={1} value={when} aria-label="Datum und Uhrzeit" aria-invalid={when !== "" && !whenOk} onChange={(event) => setWhen(event.target.value)} {...field} />
        <div className="pk-weeknum-unixtime-out">
          <span>
            <small>{config.unit === "ms" ? "Millisekunden" : "Sekunden"} (lokale Zeit)</small>
            <b>{whenOk ? whenUnix : "–"}</b>
          </span>
          {whenOk && <CopyButton text={whenUnix} label="Zeitstempel kopieren" keyboard={keyboard} />}
        </div>
        <div className="nova-w-row">
          <Btn onClick={() => setWhen(toLocalInput(preview ? SAMPLE_UNIX_MS : Date.now()))}>Jetzt</Btn>
          <Btn
            onClick={() => {
              const d = new Date(preview ? SAMPLE_UNIX_MS : Date.now());
              setWhen(toLocalInput(new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()));
            }}
          >
            Heute 0:00
          </Btn>
        </div>
      </div>
    </div>
  );
}

export const unixtimeWidget = defineWidget<UnixConfig>({
  kind: "unixtime",
  name: "Zeitstempel",
  description: "Die Unix-Zeit live und ein Umrechner zwischen Zeitstempel und Datum.",
  category: "work",
  icon: Hash,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { unit: "s" },
  keywords: "unix epoch timestamp zeit umrechner datum konvertieren entwickler iso utc millisekunden",
  cardWidth: 340,
  Tile: UnixTile,
  Card: UnixCard,
});
