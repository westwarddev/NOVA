import { CalendarDays, ChevronLeft, ChevronRight, Hand, Music2, Pause, Play, SkipBack, SkipForward, Sunrise, Sunset, Umbrella } from "lucide-react";
import { type CSSProperties, useState } from "react";
import { playedAt, sunTimes } from "@/features/dock/widgets/builtin/media";
import { type NovaAgendaItem, useNovaAgenda } from "@/features/dock/widgets/builtin/nova";
import { germanHolidays, isoWeek, nextHoliday } from "@/features/dock/widgets/builtin/time";
import { formatSpan, todayKey } from "@/features/dock/widgets/runtime";
import { useMedia } from "@/features/island/hooks";
import type { MediaState } from "@/features/media/api";
import { callNative } from "@/lib/native";
import { DayRuler, degrees, Dots, useWallData, useWallWeather, WeatherLine } from "./parts";
import { dateText, dayShare, greetingOf, two, useClock } from "./time";
import { defineWall, type WallProps } from "./types";

// ---------------------------------------------------------------------------
// The greeting
// ---------------------------------------------------------------------------

interface GreetingConfig {
  second: boolean;
  date: boolean;
}

function Greeting({ config, preview }: WallProps<GreetingConfig>) {
  const at = useClock();
  const { name } = useWallData();
  const agenda = useNovaAgenda({ preview, horizonDays: 1 });
  const open = agenda.today.filter((i) => !i.done).length + agenda.overdue.length;
  const holiday = germanHolidays(at.getFullYear()).get(todayKey(at));
  return (
    <div className="nd-greeting">
      <span className="nd-hello">{name ? `${greetingOf(at.getHours())}, ${name}` : greetingOf(at.getHours())}</span>
      {config.second && (
        <span className="nd-second">
          {config.date && `${dateText(at)} · `}
          {holiday ?? (open > 0 ? `${open === 1 ? "eine Aufgabe" : `${open} Aufgaben`} heute` : config.date ? "heute steht nichts an" : "Heute steht nichts an")}
        </span>
      )}
    </div>
  );
}

export const greetingWall = defineWall<GreetingConfig>({
  kind: "wall-greeting",
  name: "Begrüßung",
  description: "Ein Gruß zur Tageszeit und was heute ansteht.",
  icon: Hand,
  keywords: "gruß hallo guten morgen name aufgaben zeile",
  box: (config) => ({ w: 560, h: config.second ? 122 : 88 }),
  defaults: { second: true, date: true },
  defaultStyle: "bare",
  defaultSize: "m",
  options: [
    { kind: "switch", key: "second", label: "Zweite Zeile", hint: "Was heute ansteht" },
    { kind: "switch", key: "date", label: "Mit Datum", when: (config) => Boolean(config.second) },
  ],
  View: Greeting,
});

// ---------------------------------------------------------------------------
// The month
// ---------------------------------------------------------------------------

interface MonthConfig {
  weeks: boolean;
  tasks: boolean;
}

export interface MonthDay {
  date: Date;
  key: string;
  outside: boolean;
}

/** Six weeks from Monday on, so the panel never changes its height. */
export function monthDays(year: number, month: number): MonthDay[] {
  const lead = (new Date(year, month, 1).getDay() + 6) % 7;
  return Array.from({ length: 42 }, (_, i) => {
    const date = new Date(year, month, 1 - lead + i);
    return { date, key: todayKey(date), outside: date.getMonth() !== month };
  });
}

function Month({ config, preview }: WallProps<MonthConfig>) {
  const now = useClock();
  const [away, setAway] = useState(0);
  const agenda = useNovaAgenda({ preview, horizonDays: 1 });
  const first = new Date(now.getFullYear(), now.getMonth() + away, 1);
  const days = monthDays(first.getFullYear(), first.getMonth());
  const holidays = new Map([...germanHolidays(first.getFullYear()), ...germanHolidays(first.getFullYear() + (first.getMonth() === 11 ? 1 : -1))]);
  const today = todayKey(now);
  return (
    <div className="nd-month">
      <header>
        <span className="nd-caps">{first.toLocaleDateString("de-DE", { month: "long", year: "numeric" })}</span>
        <span className="nd-month-ways">
          <button type="button" aria-label="Voriger Monat" onClick={() => setAway((n) => n - 1)}>
            <ChevronLeft size={15} />
          </button>
          <button type="button" aria-label="Nächster Monat" onClick={() => setAway((n) => n + 1)}>
            <ChevronRight size={15} />
          </button>
        </span>
        <button type="button" className="nd-pill" aria-label={away ? "Zurück zu heute" : `Kalenderwoche ${isoWeek(now)}`} disabled={!away} onClick={() => setAway(0)}>
          {away ? "Heute" : `KW ${isoWeek(now)}`}
        </button>
      </header>
      <div className="nd-month-grid" data-weeks={config.weeks || undefined}>
        {config.weeks && <span />}
        {["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"].map((day) => (
          <span key={day} className="nd-month-head">
            {day}
          </span>
        ))}
        {days.map(({ date, key, outside }, i) => {
          const tasks = config.tasks && !outside ? (agenda.days.get(key) ?? []).filter((t) => !t.done).length : 0;
          const holiday = outside ? undefined : holidays.get(key);
          return [
            config.weeks && i % 7 === 0 ? (
              <span key={`w${key}`} className="nd-month-week">
                {isoWeek(date)}
              </span>
            ) : null,
            <span key={key} className="nd-month-day" data-outside={outside || undefined} data-today={key === today || undefined} data-quiet={date.getDay() % 6 === 0 || holiday ? "" : undefined} title={holiday}>
              {date.getDate()}
              {tasks > 0 && <i aria-label={`${tasks} ${tasks === 1 ? "Aufgabe" : "Aufgaben"}`} />}
            </span>,
          ];
        })}
      </div>
    </div>
  );
}

export const monthWall = defineWall<MonthConfig>({
  kind: "wall-month",
  name: "Monat",
  description: "Der ganze Monat mit Feiertagen, Kalenderwoche und deinen Aufgaben als Punkte.",
  icon: CalendarDays,
  keywords: "kalender monat feiertage kw woche termine",
  box: (config) => ({ w: config.weeks ? 380 : 352, h: 296 }),
  defaults: { weeks: false, tasks: true },
  defaultStyle: "glass",
  defaultSize: "m",
  options: [
    { kind: "switch", key: "tasks", label: "Aufgaben als Punkte" },
    { kind: "switch", key: "weeks", label: "Kalenderwochen am Rand" },
  ],
  View: Month,
});

// ---------------------------------------------------------------------------
// What plays
// ---------------------------------------------------------------------------

interface PlayingConfig {
  controls: boolean;
}

const SAMPLE: MediaState = {
  sourceAppId: "Spotify.exe",
  title: "Sommernacht",
  artist: "Die Lichter",
  album: "Stadt am Meer",
  status: "playing",
  canPlayPause: true,
  canNext: true,
  canPrevious: true,
  canSeek: true,
  positionMs: 83_000,
  durationMs: 214_000,
  sampledAtMs: 0,
  artworkKey: null,
};

function Playing({ config, style, preview }: WallProps<PlayingConfig>) {
  const live = useMedia(true);
  const state = live.state ?? (preview ? { ...SAMPLE, sampledAtMs: Date.now() } : null);
  const playing = state?.status === "playing";
  const position = playedAt(state, Date.now());
  const share = position !== null && state?.durationMs ? Math.min(1, Math.max(0, position / state.durationMs)) : null;
  const ask = (action: "toggle" | "next" | "previous") => !preview && void callNative("media_control", { action }).catch(() => {});
  return (
    <div className="nd-playing" data-playing={playing || undefined}>
      {live.artwork && <span className="nd-playing-glow" style={{ backgroundImage: `url("${live.artwork}")` }} aria-hidden />}
      <span className="nd-cover">{live.artwork ? <img src={live.artwork} alt="" draggable={false} /> : <Music2 size={34} strokeWidth={1.4} aria-hidden />}</span>
      <span className="nd-playing-text">
        <b>{state?.title ?? "Nichts läuft"}</b>
        <span className="nd-soft">{state ? state.artist || state.album : "Musik, Videos und Podcasts erscheinen hier"}</span>
        {share !== null && state?.durationMs && (
          <span className="nd-playing-time">
            {style === "kiln" ? (
              <span className="nd-playing-dots" aria-hidden>
                {Array.from({ length: 24 }, (_, i) => (
                  <i key={i} data-on={i / 24 < share || undefined} />
                ))}
              </span>
            ) : (
              <span className="nd-playing-line" aria-hidden>
                <i style={{ "--p": share } as CSSProperties} />
              </span>
            )}
            <span className="nd-soft">{formatSpan(position ?? 0)}</span>
          </span>
        )}
      </span>
      {config.controls && state && (
        <span className="nd-playing-ways">
          <button type="button" aria-label="Voriger Titel" disabled={!state.canPrevious} onClick={() => ask("previous")}>
            <SkipBack size={17} fill="currentColor" />
          </button>
          <button type="button" className="nd-playing-main" aria-label={playing ? "Pause" : "Abspielen"} onClick={() => ask("toggle")}>
            {playing ? <Pause size={19} fill="currentColor" /> : <Play size={19} fill="currentColor" />}
          </button>
          <button type="button" aria-label="Nächster Titel" disabled={!state.canNext} onClick={() => ask("next")}>
            <SkipForward size={17} fill="currentColor" />
          </button>
        </span>
      )}
    </div>
  );
}

export const playingWall = defineWall<PlayingConfig>({
  kind: "wall-playing",
  name: "Was gerade läuft",
  description: "Cover, Titel und Steuerung für Spotify, Browser und jeden anderen Player.",
  icon: Music2,
  keywords: "musik spotify cover player titel song",
  box: (config) => ({ w: config.controls ? 470 : 360, h: 136 }),
  defaults: { controls: true },
  defaultStyle: "glass",
  defaultSize: "m",
  options: [{ kind: "switch", key: "controls", label: "Knöpfe" }],
  View: Playing,
});

// ---------------------------------------------------------------------------
// The day at a glance
// ---------------------------------------------------------------------------

interface DayConfig {
  weather: boolean;
  tasks: boolean;
}

const MOST_TASKS = 4;
const shareOfTime = (time: string) => (Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5))) / 1440;
const clock = (ms: number) => {
  const at = new Date(ms);
  return `${two(at.getHours())}:${two(at.getMinutes())}`;
};

function Day({ config, style, preview }: WallProps<DayConfig>) {
  const at = useClock();
  const weather = useWallWeather(config.weather, preview);
  const agenda = useNovaAgenda({ preview, horizonDays: 7 });
  const today = agenda.today.filter((i) => !i.done);
  const list: NovaAgendaItem[] = [...agenda.overdue, ...today, ...agenda.upcoming].slice(0, MOST_TASKS);
  const marks = today.flatMap((i) => (i.time ? [shareOfTime(i.time)] : []));
  const holiday = nextHoliday(at);
  const span = weather?.data.daily[0];
  const sun = weather ? sunTimes(at, weather.place.latitude, weather.place.longitude) : null;
  const when = (item: NovaAgendaItem) => {
    if (item.overdue && item.date < todayKey(at)) return "überfällig";
    if (item.date === todayKey(at)) return item.time ?? "heute";
    return new Date(Number(item.date.slice(0, 4)), Number(item.date.slice(5, 7)) - 1, Number(item.date.slice(8, 10))).toLocaleDateString("de-DE", { weekday: "short" }).replace(".", "");
  };
  return (
    <div className="nd-day">
      <header>
        {style === "kiln" ? <Dots text={String(at.getDate())} pitch={9} bare /> : <span className="nd-day-number">{at.getDate()}</span>}
        <span className="nd-day-name">
          <b>{at.toLocaleDateString("de-DE", { weekday: "long" })}</b>
          <span className="nd-soft">{at.toLocaleDateString("de-DE", { month: "long", year: "numeric" })}</span>
        </span>
        <span className="nd-pill">KW {isoWeek(at)}</span>
      </header>
      <DayRuler at={at} marks={marks} />
      {config.weather && weather && (
        <div className="nd-day-weather">
          <WeatherLine weather={weather} />
          <span className="nd-day-facts nd-soft">
            {span && `${degrees(span.max)} / ${degrees(span.min)}`}
            {(span?.precipitationProbability ?? 0) >= 30 && (
              <span>
                <Umbrella size={13} aria-label="Regen" /> {span!.precipitationProbability} %
              </span>
            )}
            {sun?.rise && sun.set && (dayShare(at) * 1440 < new Date(sun.set).getHours() * 60 + new Date(sun.set).getMinutes() ? (
              <span>
                <Sunset size={13} aria-label="Sonnenuntergang" /> {clock(sun.set)}
              </span>
            ) : (
              <span>
                <Sunrise size={13} aria-label="Sonnenaufgang" /> {clock(sun.rise)}
              </span>
            ))}
          </span>
        </div>
      )}
      {config.tasks && (
        <ul className="nd-day-tasks">
          {list.map((item) => (
            <li key={item.id} data-late={item.overdue || undefined}>
              <i style={item.color ? { background: item.color } : undefined} aria-hidden />
              <span>{item.title}</span>
              <span className="nd-soft">{when(item)}</span>
            </li>
          ))}
          {list.length === 0 && <li className="nd-day-free nd-soft">{agenda.ready ? "Heute steht nichts an." : ""}</li>}
        </ul>
      )}
      {holiday && holiday.days <= 60 && (
        <footer className="nd-soft">
          {holiday.name} {holiday.days === 0 ? "ist heute" : holiday.days === 1 ? "ist morgen" : `in ${holiday.days} Tagen`}
        </footer>
      )}
    </div>
  );
}

export const dayWall = defineWall<DayConfig>({
  kind: "wall-day",
  name: "Der Tag",
  description: "Datum, Wetter, Sonne und deine nächsten Aufgaben auf einen Blick.",
  icon: Sunrise,
  keywords: "heute tag übersicht aufgaben wetter sonne termine agenda",
  box: (config) => ({ w: 352, h: 176 + (config.weather ? 58 : 0) + (config.tasks ? 138 : 0) }),
  defaults: { weather: true, tasks: true },
  defaultStyle: "glass",
  defaultSize: "m",
  options: [
    { kind: "switch", key: "weather", label: "Wetter", hint: "Für den Ort aus den Live-Infos" },
    { kind: "switch", key: "tasks", label: "Nächste Aufgaben" },
  ],
  View: Day,
});
