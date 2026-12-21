import { Check, Copy, Flame, NotebookPen, PencilLine, Plus, Target, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { CardHead, Btn, Ring, TileBox } from "../../kit";
import { copyText, flushWidgetData, todayKey, useNow, useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { TileButton } from "../extra";
import "./dailygoal-quicknote.css";

// ---------------------------------------------------------------------------
// Tagesziel: ein Ziel für heute, abhaken
// ---------------------------------------------------------------------------

interface GoalData {
  /** The day the goal was set for (YYYY-MM-DD); another day than today: it is yesterday's. */
  day: string;
  text: string;
  done: boolean;
  /** The days the goal was reached (newest last). */
  days: string[];
}

const GOAL_START: GoalData = { day: "", text: "", done: false, days: [] };
const GOAL_MAX = 80;
const WEEKDAYS = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"] as const;

const daysAgo = (back: number, from = new Date()) => new Date(from.getFullYear(), from.getMonth(), from.getDate() - back);

/** The goal as a picture shows it (the gallery, the studio). */
function sampleGoal(): GoalData {
  return { day: todayKey(), text: "Steuererklärung abschicken", done: false, days: [1, 2, 3, 5].map((back) => todayKey(daysAgo(back))) };
}

/** Days in a row the goal was reached; a day not yet done doesn't break the row. */
function goalStreak(days: readonly string[], now = new Date()): number {
  let back = days.includes(todayKey(now)) ? 0 : 1;
  let count = 0;
  while (days.includes(todayKey(daysAgo(back, now)))) {
    count += 1;
    back += 1;
  }
  return count;
}

function useGoal(id: string, preview: boolean) {
  const [stored, setStored] = useWidgetData<GoalData>(id, GOAL_START, !preview);
  // Midnight turns the goal into yesterday's.
  useNow(60_000, !preview);
  const today = todayKey();
  const data = preview && !stored.text ? sampleGoal() : stored;
  const current = data.day === today && data.text !== "";
  return {
    /** Today's goal ("" while none is set). */
    text: current ? data.text : "",
    done: current && data.done,
    /** Yesterday's (or older) goal, offered as a start. */
    last: current ? "" : data.text,
    streak: goalStreak(data.days),
    days: data.days,
    setGoal: (text: string) => {
      if (preview) return;
      setStored((now) => {
        const same = now.day === today && now.text !== "";
        return { day: today, text, done: same && now.done, days: same && now.done ? now.days : now.days.filter((d) => d !== today) };
      });
    },
    toggle: () => {
      if (preview) return;
      setStored((now) => {
        if (now.day !== today || !now.text) return now;
        const done = !now.done;
        return { ...now, done, days: done ? [...now.days.filter((d) => d !== today), today].slice(-90) : now.days.filter((d) => d !== today) };
      });
    },
    clear: () => {
      if (preview) return;
      setStored((now) => ({ day: "", text: "", done: false, days: now.days.filter((d) => d !== today) }));
    },
  };
}

const streakWords = (n: number) => `${n} ${n === 1 ? "Tag" : "Tage"} in Folge`;

function GoalTile({ widget, preview, size }: DockWidgetProps) {
  const goal = useGoal(widget.id, preview);
  const ring = (
    <Ring value={goal.done ? 1 : 0} color="#4ade80" size={size === "s" ? 3 : 2.7} width={3.6}>
      {goal.done ? <Check size="1.25em" strokeWidth={3.2} color="#4ade80" /> : <Target size="1.3em" strokeWidth={2.2} />}
    </Ring>
  );
  return (
    <TileBox className="pk-dailygoal-quicknote-goal" tone={goal.done ? "done" : undefined}>
      {size !== "s" && goal.text ? (
        <TileButton preview={preview} label={goal.done ? "Wieder öffnen" : "Als geschafft abhaken"} className="pk-dailygoal-quicknote-ring" onClick={goal.toggle}>
          {ring}
        </TileButton>
      ) : (
        ring
      )}
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid pk-dailygoal-quicknote-goaltext" data-done={goal.done || undefined}>
            {goal.text || "Ziel für heute"}
          </b>
          <span className="nova-w-small">{goal.done ? "Geschafft" : goal.text ? (goal.streak > 0 ? streakWords(goal.streak) : "Heute abhaken") : "Tippen zum Setzen"}</span>
        </span>
      )}
    </TileBox>
  );
}

function GoalCard({ widget, preview, keyboard }: DockWidgetProps) {
  const goal = useGoal(widget.id, preview);
  const [draft, setDraft] = useState("");
  const [editing, setEditing] = useState(false);
  const [sure, setSure] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  // "Entfernen" asks again, and only for a moment.
  useEffect(() => {
    if (!sure) return;
    const timer = setTimeout(() => setSure(false), 3000);
    return () => clearTimeout(timer);
  }, [sure]);

  const form = !goal.text || editing;
  const submit = () => {
    const text = draft.trim().slice(0, GOAL_MAX);
    if (!text) return;
    goal.setGoal(text);
    setDraft("");
    setEditing(false);
    keyboard(false);
  };
  const now = new Date();
  const week = [6, 5, 4, 3, 2, 1, 0].map((back) => {
    const at = daysAgo(back, now);
    const key = todayKey(at);
    return { key, label: WEEKDAYS[at.getDay()] ?? "", on: goal.days.includes(key) || (back === 0 && goal.done), today: back === 0 };
  });

  return (
    <div className="nova-w-card pk-dailygoal-quicknote-card">
      <CardHead icon={Target} title="Tagesziel">
        {goal.streak > 0 && (
          <span className="nova-w-streak" title={streakWords(goal.streak)}>
            <Flame size={12} /> {goal.streak}
          </span>
        )}
      </CardHead>
      {form ? (
        <>
          <p className="nova-w-empty">{editing ? "Was ist heute dein Ziel?" : "Ein Ziel für heute. Nur eins, das Wichtigste."}</p>
          <form
            className="nova-w-add"
            onSubmit={(event) => {
              event.preventDefault();
              submit();
            }}
          >
            <input value={draft} maxLength={GOAL_MAX} placeholder="Heute will ich …" aria-label="Ziel für heute" autoFocus={!preview} onPointerDown={() => keyboard(true)} onFocus={() => keyboard(true)} onChange={(event) => setDraft(event.target.value)} />
            <button type="submit" aria-label="Ziel setzen" disabled={!draft.trim()}>
              {editing ? <Check size={15} strokeWidth={3} /> : <Plus size={15} />}
            </button>
          </form>
          {editing ? (
            <Btn tone="ghost" onClick={() => setEditing(false)}>
              <X size={13} /> Abbrechen
            </Btn>
          ) : (
            goal.last && (
              <button type="button" className="pk-dailygoal-quicknote-suggest" title="Als heutiges Ziel übernehmen" onClick={() => goal.setGoal(goal.last)}>
                <span>Nochmal:</span> <b>{goal.last}</b>
              </button>
            )
          )}
        </>
      ) : (
        <>
          <button type="button" className="pk-dailygoal-quicknote-hero" aria-pressed={goal.done} onClick={goal.toggle}>
            <span className="pk-dailygoal-quicknote-box" aria-hidden>
              <Check size={17} strokeWidth={3.4} />
            </span>
            <span className="nova-w-stack">
              <b className="pk-dailygoal-quicknote-title">{goal.text}</b>
              <small>{goal.done ? "Geschafft. Stark!" : "Tippen, wenn es erledigt ist"}</small>
            </span>
          </button>
          <div className="pk-dailygoal-quicknote-week" role="img" aria-label={`${week.filter((d) => d.on).length} von 7 Tagen geschafft`}>
            {week.map((day) => (
              <span key={day.key} data-on={day.on || undefined} data-today={day.today || undefined}>
                <i>{day.on && <Check size={11} strokeWidth={3.4} />}</i>
                <small>{day.label}</small>
              </span>
            ))}
          </div>
          <div className="nova-w-row">
            <Btn
              onClick={() => {
                setDraft(goal.text);
                setEditing(true);
              }}
            >
              <PencilLine size={13} /> Ändern
            </Btn>
            <Btn
              tone={sure ? "danger" : "plain"}
              onClick={() => {
                if (!sure) {
                  setSure(true);
                  return;
                }
                setSure(false);
                goal.clear();
              }}
            >
              <Trash2 size={13} /> {sure ? "Wirklich?" : "Entfernen"}
            </Btn>
          </div>
        </>
      )}
      <p className="nova-w-foot">{goal.streak > 0 ? `${streakWords(goal.streak)} geschafft.` : "Jeden Tag ein neues Ziel – die Serie zählt mit."}</p>
    </div>
  );
}

export const dailygoalWidget = defineWidget<Record<string, unknown>>({
  kind: "dailygoal",
  name: "Tagesziel",
  description: "Ein Ziel für heute, das du in der Leiste siehst und abhakst – mit Serie.",
  category: "work",
  icon: Target,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "ziel tagesziel heute abhaken aufgabe fokus serie streak gewohnheit wichtig",
  cardWidth: 300,
  Tile: GoalTile,
  Card: GoalCard,
});

// ---------------------------------------------------------------------------
// Schnellnotiz: eine Zeile, immer sichtbar in der Leiste
// ---------------------------------------------------------------------------

const NOTE_TONES = {
  sonne: { color: "#fbbf24", name: "Sonne" },
  rose: { color: "#f472b6", name: "Rose" },
  mint: { color: "#4ade80", name: "Mint" },
  himmel: { color: "#60a5fa", name: "Himmel" },
  lila: { color: "#a78bfa", name: "Lila" },
} as const;
type NoteTone = keyof typeof NOTE_TONES;

interface QuickConfig {
  tone: NoteTone;
}
interface QuickData {
  text: string;
}

const QUICK_START: QuickData = { text: "" };
const QUICK_MAX = 140;
const QUICK_SAMPLE = "Milch und Brot mitbringen";

function QuickTile({ widget, config, preview, size }: DockWidgetProps<QuickConfig>) {
  const [data] = useWidgetData<QuickData>(widget.id, QUICK_START, !preview);
  const text = (preview && !data.text ? QUICK_SAMPLE : data.text).trim();
  const tone = NOTE_TONES[config.tone] ?? NOTE_TONES.sonne;
  return (
    <TileBox className="pk-dailygoal-quicknote-quick" style={{ "--pk-note": tone.color } as CSSProperties}>
      <NotebookPen size="1.3em" strokeWidth={2.1} className="pk-dailygoal-quicknote-pen" />
      {text && size === "s" && <i className="pk-dailygoal-quicknote-dot" aria-hidden />}
      {size !== "s" && (
        <span className="pk-dailygoal-quicknote-line" data-empty={!text || undefined} data-size={size}>
          {text || "Notiz …"}
        </span>
      )}
    </TileBox>
  );
}

function QuickCard({ widget, config, setConfig, preview, keyboard, closeCard }: DockWidgetProps<QuickConfig>) {
  // Typing is kept a moment after it stops; what is waiting goes when the card closes.
  const [data, setData] = useWidgetData<QuickData>(widget.id, QUICK_START, !preview, 400);
  const field = useRef<HTMLInputElement>(null);
  const [copied, setCopied] = useState(false);
  const [sure, setSure] = useState(false);
  const tone = NOTE_TONES[config.tone] ?? NOTE_TONES.sonne;
  const text = preview && !data.text ? QUICK_SAMPLE : data.text;

  useEffect(
    () => () => {
      flushWidgetData();
      keyboard(false);
    },
    [keyboard],
  );
  // A click on the tile is a click to write: the cursor is in the line.
  useEffect(() => {
    if (preview) return;
    const timer = setTimeout(() => {
      keyboard(true);
      field.current?.focus();
    }, 180);
    return () => clearTimeout(timer);
  }, [preview, keyboard]);
  useEffect(() => {
    if (!sure) return;
    const timer = setTimeout(() => setSure(false), 3000);
    return () => clearTimeout(timer);
  }, [sure]);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);

  return (
    <div className="nova-w-card pk-dailygoal-quicknote-card" style={{ "--pk-note": tone.color } as CSSProperties}>
      <CardHead icon={NotebookPen} title="Schnellnotiz">
        <span className="pk-dailygoal-quicknote-swatches" role="radiogroup" aria-label="Farbe">
          {(Object.keys(NOTE_TONES) as NoteTone[]).map((key) => (
            <button key={key} type="button" role="radio" aria-checked={key === config.tone} aria-label={NOTE_TONES[key].name} className="pk-dailygoal-quicknote-swatch" style={{ "--c": NOTE_TONES[key].color } as CSSProperties} onClick={() => setConfig({ tone: key })} />
          ))}
        </span>
      </CardHead>
      <input
        ref={field}
        className="pk-dailygoal-quicknote-input"
        value={text}
        maxLength={QUICK_MAX}
        readOnly={preview}
        spellCheck
        placeholder="Was darf nicht untergehen?"
        aria-label="Notiz"
        onPointerDown={() => keyboard(true)}
        onFocus={() => keyboard(true)}
        onChange={(event) => setData({ text: event.target.value })}
        onKeyDown={(event) => {
          if (event.key !== "Enter") return;
          flushWidgetData();
          keyboard(false);
          closeCard();
        }}
      />
      <div className="nova-w-row">
        <Btn
          disabled={!text.trim()}
          onClick={() => {
            if (preview) return;
            void copyText(text, keyboard).then((ok) => setCopied(ok));
          }}
        >
          {copied ? <Check size={13} strokeWidth={3} /> : <Copy size={13} />} {copied ? "Kopiert" : "Kopieren"}
        </Btn>
        <Btn
          tone={sure ? "danger" : "plain"}
          disabled={!text.trim()}
          onClick={() => {
            if (!sure) {
              setSure(true);
              return;
            }
            setSure(false);
            setData({ text: "" });
            field.current?.focus();
          }}
        >
          <Trash2 size={13} /> {sure ? "Wirklich leeren?" : "Leeren"}
        </Btn>
      </div>
      <p className="nova-w-foot">{text.trim() ? `${text.length}/${QUICK_MAX} Zeichen · Enter schließt, die Notiz bleibt in der Leiste.` : "Eine Zeile, die immer in der Leiste steht."}</p>
    </div>
  );
}

export const quicknoteWidget = defineWidget<QuickConfig>({
  kind: "quicknote",
  name: "Schnellnotiz",
  description: "Eine Zeile, die immer sichtbar in der Leiste steht. Klick, tippen, Enter.",
  category: "work",
  icon: NotebookPen,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { tone: "sonne" },
  keywords: "notiz notizzettel merken zettel erinnerung stichwort post-it schnell leiste einzeiler",
  cardWidth: 300,
  Tile: QuickTile,
  Card: QuickCard,
});
