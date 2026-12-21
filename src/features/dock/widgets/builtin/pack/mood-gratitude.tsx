import { Flame, Heart, HeartHandshake, Plus, Smile, Trash2 } from "lucide-react";
import { type CSSProperties, useEffect, useState } from "react";
import { CardHead, TileBox } from "../../kit";
import { todayKey, useNow, useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./mood-gratitude.css";

// ---------------------------------------------------------------------------
// Shared: days as YYYY-MM-DD, kept for a few months
// ---------------------------------------------------------------------------

const KEEP_DAYS = 120;

/** The last `count` days up to today, oldest first. */
function dayKeys(count: number): string[] {
  const now = new Date();
  return Array.from({ length: count }, (_, i) => todayKey(new Date(now.getFullYear(), now.getMonth(), now.getDate() - (count - 1 - i))));
}

function dateOf(key: string): Date {
  const [y, m, d] = key.split("-").map(Number);
  return new Date(y ?? 1970, (m ?? 1) - 1, d ?? 1);
}

/** "Mo", "Di" … */
function weekdayShort(key: string): string {
  return dateOf(key).toLocaleDateString("de-DE", { weekday: "short" }).replace(".", "").slice(0, 2);
}

/** "Heute", "Gestern", else "Montag, 12.12." */
function dayName(key: string): string {
  const keys = dayKeys(2);
  if (key === keys[1]) return "Heute";
  if (key === keys[0]) return "Gestern";
  return dateOf(key).toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "numeric" });
}

/** Only the newest days stay. */
function newest<T>(days: Record<string, T>): Record<string, T> {
  const keys = Object.keys(days).sort().slice(-KEEP_DAYS);
  return Object.fromEntries(keys.map((key) => [key, days[key] as T]));
}

// ---------------------------------------------------------------------------
// Stimmung: one face a day, and the week
// ---------------------------------------------------------------------------

interface MoodEntry {
  m: number;
  note?: string;
}
interface MoodData {
  days: Record<string, MoodEntry>;
}

const MOODS = [
  { value: 1, emoji: "😞", label: "Mies", color: "#f87171" },
  { value: 2, emoji: "😕", label: "Mau", color: "#fb923c" },
  { value: 3, emoji: "😐", label: "Okay", color: "#fbbf24" },
  { value: 4, emoji: "🙂", label: "Gut", color: "#a3e635" },
  { value: 5, emoji: "😄", label: "Super", color: "#4ade80" },
] as const;

const moodInfo = (value: number | undefined) => MOODS.find((mood) => mood.value === value);

const colorVar = (color: string) => ({ "--c": color }) as CSSProperties;

function sampleMood(): MoodData {
  const week = [4, 3, 4, 5, 2, 4, 5];
  return { days: Object.fromEntries(dayKeys(7).map((key, i) => [key, { m: week[i] ?? 3 }])) };
}

function useMood({ widget, preview }: DockWidgetProps) {
  const [stored, setStored] = useWidgetData<MoodData>(widget.id, { days: {} }, !preview, 300);
  useNow(60_000, !preview);
  const days: Record<string, MoodEntry> = preview ? sampleMood().days : stored && typeof stored.days === "object" && stored.days ? stored.days : {};
  /** Changes one day (null: removes it). */
  const update = (key: string, change: ((now: MoodEntry | undefined) => MoodEntry | null) | null) => {
    if (preview) return;
    setStored((now) => {
      const all = { ...(now && typeof now.days === "object" && now.days ? now.days : {}) };
      const next = change ? change(all[key]) : null;
      if (next) all[key] = next;
      else delete all[key];
      return { days: newest(all) };
    });
  };
  return { days, update };
}

function MoodTile(props: DockWidgetProps) {
  const { size } = props;
  const { days } = useMood(props);
  const today = todayKey();
  const info = moodInfo(days[today]?.m);
  const tint = info ? ({ "--tile-bg": `linear-gradient(180deg, color-mix(in srgb, ${info.color} 30%, transparent), color-mix(in srgb, ${info.color} 11%, transparent))` } as CSSProperties) : undefined;
  return (
    <TileBox className="pk-mood-gratitude-tile" style={tint}>
      <span className="pk-mood-gratitude-face" data-lg={size === "l" || undefined}>
        {info ? info.emoji : <Smile size="1.7em" strokeWidth={1.8} />}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Stimmung</b>
          <span className="nova-w-small">{info ? `Heute: ${info.label}` : "Wie geht’s dir?"}</span>
          {size === "l" && (
            <span className="pk-mood-gratitude-dots" aria-hidden>
              {dayKeys(7).map((key) => {
                const mood = moodInfo(days[key]?.m);
                return <i key={key} data-on={mood ? true : undefined} data-today={key === today || undefined} style={colorVar(mood?.color ?? "transparent")} />;
              })}
            </span>
          )}
        </span>
      )}
    </TileBox>
  );
}

function MoodCard(props: DockWidgetProps) {
  const { keyboard } = props;
  const { days, update } = useMood(props);
  const [picked, setPicked] = useState<string | null>(null);
  const [sure, setSure] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  const today = todayKey();
  const week = dayKeys(7);
  const key = picked && week.includes(picked) ? picked : today;
  const entry = days[key];
  const values = week.map((day) => days[day]?.m).filter((value): value is number => typeof value === "number");
  const average = values.length ? values.reduce((sum, value) => sum + value, 0) / values.length : null;
  const averageInfo = average === null ? undefined : moodInfo(Math.round(average));
  const choose = (value: number) => {
    setSure(false);
    update(key, (now) => ({ ...now, m: value }));
  };
  return (
    <div className="nova-w-card">
      <CardHead icon={Smile} title="Stimmung">
        {averageInfo ? `Woche: ${averageInfo.emoji} ${averageInfo.label}` : null}
      </CardHead>
      <span className="pk-mood-gratitude-ask">{key === today ? "Wie fühlst du dich heute?" : `Und am ${dayName(key)}?`}</span>
      <div className="pk-mood-gratitude-picks" role="group" aria-label="Stimmung wählen">
        {MOODS.map((mood) => (
          <button key={mood.value} type="button" className="pk-mood-gratitude-pick" style={colorVar(mood.color)} aria-pressed={entry?.m === mood.value} aria-label={mood.label} onClick={() => choose(mood.value)}>
            <b>{mood.emoji}</b>
            <span>{mood.label}</span>
          </button>
        ))}
      </div>
      <div className="nova-w-add">
        <input
          value={entry?.note ?? ""}
          maxLength={60}
          disabled={!entry}
          placeholder={entry ? "Ein Wort dazu …" : "Erst eine Stimmung wählen"}
          aria-label="Notiz zur Stimmung"
          onPointerDown={() => keyboard(true)}
          onFocus={() => keyboard(true)}
          onChange={(event) => {
            const note = event.target.value;
            update(key, (now) => (now ? { m: now.m, ...(note ? { note } : {}) } : null));
          }}
        />
      </div>
      <div className="pk-mood-gratitude-week" role="group" aria-label="Die letzten sieben Tage">
        {week.map((day) => {
          const mood = moodInfo(days[day]?.m);
          return (
            <button key={day} type="button" className="pk-mood-gratitude-day" style={colorVar(mood?.color ?? "transparent")} data-today={day === today || undefined} aria-pressed={day === key} aria-label={`${dayName(day)}: ${mood ? mood.label : "nichts eingetragen"}`} onClick={() => { setPicked(day); setSure(false); }}>
              <em>{mood ? mood.emoji : "·"}</em>
              <span className="pk-mood-gratitude-bar">
                <i style={{ height: `${mood ? mood.value * 20 : 0}%` }} />
              </span>
              <span>{weekdayShort(day)}</span>
            </button>
          );
        })}
      </div>
      <div className="pk-mood-gratitude-sum">
        <span>
          <b>{values.length}</b> von 7 Tagen eingetragen
        </span>
        {entry && (
          <button
            type="button"
            className="pk-mood-gratitude-link"
            data-sure={sure || undefined}
            onClick={() => {
              if (!sure) return setSure(true);
              setSure(false);
              update(key, null);
            }}
          >
            {sure ? "Wirklich löschen?" : "Eintrag löschen"}
          </button>
        )}
      </div>
    </div>
  );
}

export const moodWidget = defineWidget<Record<string, unknown>>({
  kind: "mood",
  name: "Stimmung",
  description: "Halte fest, wie es dir heute geht – mit Emoji, kurzer Notiz und dem Verlauf der Woche.",
  category: "well",
  icon: Smile,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "stimmung laune mood emoji tagebuch gefühl befinden wohlbefinden woche verlauf",
  cardWidth: 300,
  Tile: MoodTile,
  Card: MoodCard,
});

// ---------------------------------------------------------------------------
// Dankbar für: three things a day
// ---------------------------------------------------------------------------

const MAX_THINGS = 3;

interface GratitudeData {
  days: Record<string, string[]>;
}

function sampleGratitude(): GratitudeData {
  const keys = dayKeys(3);
  return {
    days: {
      [keys[2] ?? ""]: ["Der Kaffee heute Morgen", "Ein langes Telefonat mit Freunden"],
      [keys[1] ?? ""]: ["Sonne am Nachmittag", "Das Projekt läuft", "Ein ruhiger Abend"],
    },
  };
}

/** Days in a row with at least one thing, up to today (or yesterday while today is still open). */
function gratitudeStreak(days: Record<string, string[]>): number {
  const has = (key: string) => (days[key]?.length ?? 0) > 0;
  const keys = dayKeys(KEEP_DAYS);
  let at = keys.length - 1;
  if (!has(keys[at] ?? "")) at--;
  let streak = 0;
  while (at >= 0 && has(keys[at] ?? "")) {
    streak++;
    at--;
  }
  return streak;
}

function useGratitude({ widget, preview }: DockWidgetProps) {
  const [stored, setStored] = useWidgetData<GratitudeData>(widget.id, { days: {} }, !preview, 300);
  useNow(60_000, !preview);
  const days: Record<string, string[]> = preview ? sampleGratitude().days : stored && typeof stored.days === "object" && stored.days ? stored.days : {};
  const things = (key: string) => (Array.isArray(days[key]) ? (days[key] as string[]).filter((text) => typeof text === "string") : []);
  const change = (key: string, edit: (now: string[]) => string[]) => {
    if (preview) return;
    setStored((now) => {
      const all = { ...(now && typeof now.days === "object" && now.days ? now.days : {}) };
      const next = edit(Array.isArray(all[key]) ? all[key] : []).slice(0, MAX_THINGS);
      if (next.length) all[key] = next;
      else delete all[key];
      return { days: newest(all) };
    });
  };
  return { days, things, change };
}

function GratitudeTile(props: DockWidgetProps) {
  const { size } = props;
  const { things } = useGratitude(props);
  const today = todayKey();
  const list = things(today);
  const latest = list.at(-1);
  const full = list.length >= MAX_THINGS;
  return (
    <TileBox className="pk-mood-gratitude-tile">
      <span className="pk-mood-gratitude-heart" data-col={size === "s" || undefined}>
        <Heart size="1.9em" strokeWidth={2} fill={full ? "currentColor" : "none"} />
        {size === "s" && (
          <span className="pk-mood-gratitude-pips" aria-label={`${list.length} von ${MAX_THINGS}`}>
            {Array.from({ length: MAX_THINGS }, (_, i) => (
              <i key={i} data-on={i < list.length || undefined} />
            ))}
          </span>
        )}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Dankbar für</b>
          <span className="nova-w-small">{full ? "Drei von drei – schön!" : `${list.length} von ${MAX_THINGS} heute`}</span>
          {size === "l" && latest && <span className="pk-mood-gratitude-clamp">{latest}</span>}
        </span>
      )}
    </TileBox>
  );
}

const PLACEHOLDERS = ["Wofür bist du heute dankbar?", "Was war heute schön?", "Und noch etwas Gutes …"];

function GratitudeCard(props: DockWidgetProps) {
  const { keyboard } = props;
  const { days, things, change } = useGratitude(props);
  const [text, setText] = useState("");
  useEffect(() => () => keyboard(false), [keyboard]);
  const today = todayKey();
  const list = things(today);
  const streak = gratitudeStreak(days);
  const earlier = dayKeys(14)
    .slice(0, -1)
    .reverse()
    .filter((key) => things(key).length > 0)
    .slice(0, 3);
  const add = () => {
    const trimmed = text.trim().slice(0, 80);
    if (!trimmed || list.length >= MAX_THINGS) return;
    change(today, (now) => [...now, trimmed]);
    setText("");
  };
  return (
    <div className="nova-w-card">
      <CardHead icon={HeartHandshake} title="Dankbar für">
        {streak > 0 ? (
          <span className="nova-w-streak" title={`${streak} ${streak === 1 ? "Tag" : "Tage"} in Folge`}>
            <Flame size={12} /> {streak}
          </span>
        ) : (
          `${list.length}/${MAX_THINGS}`
        )}
      </CardHead>
      <ul className="pk-mood-gratitude-list">
        {Array.from({ length: MAX_THINGS }, (_, i) => {
          const thing = list[i];
          return thing === undefined ? (
            <li key={`empty-${i}`} data-empty>
              <Heart size={14} />
              <span>{i === list.length ? "…" : ""}</span>
            </li>
          ) : (
            <li key={`${i}-${thing}`}>
              <Heart size={14} fill="currentColor" />
              <span>{thing}</span>
              <button type="button" className="pk-mood-gratitude-del" aria-label={`„${thing}“ entfernen`} onClick={() => change(today, (now) => now.filter((_, at) => at !== i))}>
                <Trash2 size={12} />
              </button>
            </li>
          );
        })}
      </ul>
      {list.length < MAX_THINGS ? (
        <form
          className="nova-w-add"
          onSubmit={(event) => {
            event.preventDefault();
            add();
          }}
        >
          <input value={text} maxLength={80} placeholder={PLACEHOLDERS[list.length] ?? PLACEHOLDERS[0]} aria-label="Wofür bist du dankbar?" onPointerDown={() => keyboard(true)} onFocus={() => keyboard(true)} onChange={(event) => setText(event.target.value)} />
          <button type="submit" aria-label="Hinzufügen" disabled={!text.trim()}>
            <Plus size={15} />
          </button>
        </form>
      ) : (
        <span className="pk-mood-gratitude-done">Drei Dinge für heute – genieß den Tag.</span>
      )}
      {earlier.length > 0 && (
        <div className="pk-mood-gratitude-past">
          <h4>Früher</h4>
          {earlier.map((key) => (
            <p key={key}>
              <b>{dayName(key)}</b>
              <span>{things(key).join(" · ")}</span>
            </p>
          ))}
        </div>
      )}
    </div>
  );
}

export const gratitudeWidget = defineWidget<Record<string, unknown>>({
  kind: "gratitude",
  name: "Dankbar für",
  description: "Drei Dinge pro Tag, für die du dankbar bist – mit Serie und Rückblick auf die letzten Tage.",
  category: "well",
  icon: HeartHandshake,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "dankbarkeit dankbar gratitude tagebuch journal positiv drei dinge herz achtsamkeit",
  cardWidth: 300,
  Tile: GratitudeTile,
  Card: GratitudeCard,
});
