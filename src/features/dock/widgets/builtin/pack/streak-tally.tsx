import { CalendarCheck, Check, Flame, Minus, Pin, Plus, RotateCcw, Tally5, Trash2, Trophy } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { CardHead, Ring, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { TileButton } from "../extra";
import "./streak-tally.css";

// Serien-Zähler (Tage am Stück für eine Gewohnheit) und Strichliste (zählen mit +/−).
// Alles bleibt in den Einstellungen des Widgets; nichts davon fragt das System. Ein Bild
// (`preview`) zeigt Beispieldaten und speichert nichts.

const DAY_MS = 86_400_000;
const KEEP_DAYS = 800;

/** "2026-12-17" in local time. */
function dayKey(date: Date): string {
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${date.getFullYear()}-${month}-${day}`;
}

/** A day as a number of days (only for counting between two keys). */
function dayIndex(key: string): number {
  const [y, m, d] = key.split("-").map(Number);
  return Math.round(Date.UTC(y ?? 1970, (m ?? 1) - 1, d ?? 1) / DAY_MS);
}

const KEY_PATTERN = /^\d{4}-\d{2}-\d{2}$/;

function daysOf(value: unknown): Set<string> {
  const set = new Set<string>();
  if (Array.isArray(value)) for (const item of value) if (typeof item === "string" && KEY_PATTERN.test(item)) set.add(item);
  return set;
}

/** Days in a row, ending today (or yesterday while today is still open), and the best run ever. */
function streakOf(days: ReadonlySet<string>, today: string): { current: number; best: number; doneToday: boolean } {
  const doneToday = days.has(today);
  const start = dayIndex(today) - (doneToday ? 0 : 1);
  const indexes = new Set<number>();
  for (const key of days) indexes.add(dayIndex(key));
  let current = 0;
  while (indexes.has(start - current)) current += 1;
  let best = 0;
  for (const index of indexes) {
    if (indexes.has(index - 1)) continue;
    let run = 1;
    while (indexes.has(index + run)) run += 1;
    best = Math.max(best, run);
  }
  return { current, best, doneToday };
}

const GOALS = [3, 7, 14, 30, 50, 100, 200, 365, 500, 1000] as const;

function nextGoal(current: number): number {
  return GOALS.find((goal) => goal > current) ?? current + 100;
}

function dayWord(count: number): string {
  return count === 1 ? "Tag" : "Tage";
}

const WEEKDAY = ["S", "M", "D", "M", "D", "F", "S"] as const;
const FLAME = "#fb923c";

interface StreakConfig {
  habit: string;
  days: string[];
}

function habitOf(config: StreakConfig): string {
  return typeof config.habit === "string" && config.habit.trim() ? config.habit.trim().slice(0, 40) : "Gewohnheit";
}

function sampleDays(today: Date): Set<string> {
  const set = new Set<string>();
  for (let back = 0; back < 9; back += 1) set.add(dayKey(new Date(today.getFullYear(), today.getMonth(), today.getDate() - back)));
  set.add(dayKey(new Date(today.getFullYear(), today.getMonth(), today.getDate() - 11)));
  set.add(dayKey(new Date(today.getFullYear(), today.getMonth(), today.getDate() - 12)));
  return set;
}

function useStreak({ config, setConfig, preview }: Pick<DockWidgetProps<StreakConfig>, "config" | "setConfig" | "preview">) {
  // The date rolls over at midnight: look again once a minute (not in a picture).
  const now = useNow(60_000, !preview);
  const today = new Date(now);
  const todayKey = dayKey(today);
  const days = preview ? sampleDays(today) : daysOf(config.days);
  const stats = streakOf(days, todayKey);
  const toggle = (key: string) => {
    if (preview) return;
    const next = new Set(days);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    setConfig({ days: [...next].sort().slice(-KEEP_DAYS) });
  };
  return { today, todayKey, days, stats, toggle, habit: preview ? "Lesen" : habitOf(config) };
}

function StreakTile({ config, setConfig, size, vertical, preview }: DockWidgetProps<StreakConfig>) {
  const { todayKey, stats, toggle, habit } = useStreak({ config, setConfig, preview });
  const lit = stats.doneToday;
  const color = lit ? FLAME : "var(--dock-muted)";
  const compact = vertical || size === "s";
  const goal = nextGoal(stats.current);
  const title = `${habit}: ${stats.current} ${dayWord(stats.current)} am Stück${lit ? "" : " – heute noch offen"}`;
  if (compact) {
    return (
      <TileBox tone={lit ? "on" : "idle"}>
        <span className="pk-streak-tally-center" title={title} style={{ color }}>
          <Flame size={15} strokeWidth={2.3} fill={lit ? "currentColor" : "none"} aria-hidden />
          <b className="nova-w-num">{stats.current}</b>
        </span>
      </TileBox>
    );
  }
  const check = (
    <TileButton preview={preview} label={lit ? "Heute zurücknehmen" : "Heute erledigt"} className="pk-streak-tally-round" onClick={() => toggle(todayKey)}>
      <Check size={15} strokeWidth={2.6} />
    </TileButton>
  );
  return (
    <TileBox tone={lit ? "on" : "idle"}>
      {size === "l" ? (
        <Ring value={stats.current / goal} size={2.7} color={FLAME}>
          <Flame size={15} strokeWidth={2.3} fill={lit ? FLAME : "none"} style={{ color }} aria-hidden />
        </Ring>
      ) : (
        <Flame size={20} strokeWidth={2.2} fill={lit ? FLAME : "none"} style={{ color, flex: "none" }} aria-hidden />
      )}
      <span className="nova-w-stack" style={{ flex: 1, minWidth: 0 }} title={title}>
        <span className="nova-w-big">{stats.current}</span>
        <span className="nova-w-small">{size === "l" ? `${dayWord(stats.current)} · ${habit}` : dayWord(stats.current)}</span>
      </span>
      <span data-done={lit || undefined} className="pk-streak-tally-check">
        {check}
      </span>
    </TileBox>
  );
}

function StreakCard({ config, setConfig, preview, keyboard }: DockWidgetProps<StreakConfig>) {
  const { today, todayKey, days, stats, toggle, habit } = useStreak({ config, setConfig, preview });
  const [name, setName] = useState(habitOf(config));
  const [armed, setArmed] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(false), 4000);
    return () => clearTimeout(timer);
  }, [armed]);
  const goal = nextGoal(stats.current);
  const cells: { key: string; label: string; future: boolean }[] = [];
  for (let back = 13; back >= 0; back -= 1) {
    const day = new Date(today.getFullYear(), today.getMonth(), today.getDate() - back);
    cells.push({ key: dayKey(day), label: WEEKDAY[day.getDay()] ?? "", future: false });
  }
  const saveName = () => {
    if (preview) return;
    setConfig({ habit: name.trim().slice(0, 40) });
  };
  return (
    <div className="nova-w-card pk-streak-tally-card" style={{ "--w-color": FLAME } as CSSProperties}>
      <CardHead icon={Flame} title="Serie">
        <span className="pk-streak-tally-best" title="Deine längste Serie">
          <Trophy size={12} /> {stats.best}
        </span>
      </CardHead>
      <form
        className="nova-w-add pk-streak-tally-name"
        onSubmit={(event) => {
          event.preventDefault();
          saveName();
        }}
      >
        <input
          value={preview ? habit : name}
          maxLength={40}
          placeholder="Wofür zählst du?"
          aria-label="Gewohnheit"
          readOnly={preview}
          onPointerDown={() => keyboard(true)}
          onFocus={() => keyboard(true)}
          onBlur={() => {
            saveName();
            keyboard(false);
          }}
          onChange={(event) => setName(event.target.value)}
        />
      </form>
      <div className="pk-streak-tally-hero">
        <Ring value={stats.current / goal} size={5.2} width={3} color={FLAME} className="pk-streak-tally-ring">
          <span className="pk-streak-tally-hero-text">
            <b>{stats.current}</b>
            <small>{dayWord(stats.current)}</small>
          </span>
        </Ring>
        <div className="nova-w-stack pk-streak-tally-hero-side">
          <span className="nova-w-mid">{stats.doneToday ? "Heute erledigt" : stats.current > 0 ? "Heute noch offen" : "Fang heute an"}</span>
          <span className="nova-w-small">
            Noch {goal - stats.current} {dayWord(goal - stats.current)} bis {goal}
          </span>
        </div>
      </div>
      <div className="pk-streak-tally-days" role="group" aria-label="Letzte 14 Tage">
        {cells.map((cell) => (
          <button
            key={cell.key}
            type="button"
            className="pk-streak-tally-day"
            data-on={days.has(cell.key) || undefined}
            data-today={cell.key === todayKey || undefined}
            aria-pressed={days.has(cell.key)}
            title={cell.key}
            onClick={() => toggle(cell.key)}
          >
            <small>{cell.label}</small>
            {days.has(cell.key) && <Check size={11} strokeWidth={3} />}
          </button>
        ))}
      </div>
      <button type="button" className="pk-streak-tally-main" data-done={stats.doneToday || undefined} onClick={() => toggle(todayKey)}>
        {stats.doneToday ? <RotateCcw size={15} /> : <CalendarCheck size={15} />}
        {stats.doneToday ? "Heute zurücknehmen" : "Heute erledigt"}
      </button>
      <div className="pk-streak-tally-foot">
        <p className="nova-w-foot">Tippe einen Tag an, um ihn nachzutragen oder zu streichen. Eine Serie lebt, bis ein ganzer Tag ohne Haken vergeht.</p>
        {days.size > 0 && (
          <button
            type="button"
            className="pk-streak-tally-reset"
            data-armed={armed || undefined}
            onClick={() => {
              if (preview) return;
              if (!armed) {
                setArmed(true);
                return;
              }
              setArmed(false);
              setConfig({ days: [] });
            }}
          >
            <Trash2 size={12} /> {armed ? "Sicher? Nochmal" : "Zurücksetzen"}
          </button>
        )}
      </div>
    </div>
  );
}

export const streakWidget = defineWidget<StreakConfig>({
  kind: "streak",
  name: "Serien-Zähler",
  description: "Zählt, an wie vielen Tagen am Stück du eine Gewohnheit durchziehst – ein Haken pro Tag.",
  category: "well",
  icon: Flame,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { habit: "Gewohnheit", days: [] },
  keywords: "serie streak gewohnheit habit tage am stück routine tracker flamme haken täglich ziel motivation challenge",
  cardWidth: 300,
  Tile: StreakTile,
  Card: StreakCard,
});

// ---------------------------------------------------------------------------
// Strichliste
// ---------------------------------------------------------------------------

interface Counter {
  id: string;
  name: string;
  n: number;
}

interface TallyConfig {
  counters: Counter[];
  main: string;
}

const MAX_COUNTERS = 8;
const MAX_COUNT = 99_999;

function countersOf(config: TallyConfig): Counter[] {
  const list: Counter[] = [];
  if (Array.isArray(config.counters)) {
    for (const item of config.counters as unknown[]) {
      if (typeof item !== "object" || item === null) continue;
      const { id, name, n } = item as Partial<Counter>;
      if (typeof id !== "string" || list.some((c) => c.id === id)) continue;
      const count = typeof n === "number" && Number.isFinite(n) ? Math.min(MAX_COUNT, Math.max(0, Math.round(n))) : 0;
      list.push({ id, name: typeof name === "string" && name.trim() ? name.trim().slice(0, 30) : "Zähler", n: count });
    }
  }
  return list.slice(0, MAX_COUNTERS);
}

const SAMPLE_COUNTERS: Counter[] = [
  { id: "a", name: "Kaffee", n: 3 },
  { id: "b", name: "Liegestütze", n: 40 },
  { id: "c", name: "Wasser", n: 5 },
];

function useTally({ config, setConfig, preview }: Pick<DockWidgetProps<TallyConfig>, "config" | "setConfig" | "preview">) {
  const counters = preview ? SAMPLE_COUNTERS : countersOf(config);
  const main = counters.find((c) => c.id === config.main) ?? counters[0] ?? null;
  const save = (next: Counter[]) => {
    if (!preview) setConfig({ counters: next });
  };
  const bump = (id: string, by: number) => save(counters.map((c) => (c.id === id ? { ...c, n: Math.min(MAX_COUNT, Math.max(0, c.n + by)) } : c)));
  return { counters, main, save, bump };
}

function countText(n: number): string {
  return n >= 10_000 ? `${Math.floor(n / 1000)}k` : String(n);
}

function TallyTile({ config, setConfig, size, vertical, preview }: DockWidgetProps<TallyConfig>) {
  const { counters, main, bump } = useTally({ config, setConfig, preview });
  if (!main) {
    return (
      <TileBox tone="idle">
        <Tally5 size={20} strokeWidth={2.1} style={{ color: "var(--dock-muted)" }} aria-hidden />
        {!vertical && size !== "s" && <span className="nova-w-small">Zähler anlegen</span>}
      </TileBox>
    );
  }
  if (vertical || size === "s") {
    return (
      <TileBox tone="on">
        <span className="pk-streak-tally-center" title={`${main.name}: ${main.n}`}>
          <b className="nova-w-num">{countText(main.n)}</b>
          {!vertical && <i className="pk-streak-tally-tag">{main.name}</i>}
        </span>
      </TileBox>
    );
  }
  const total = counters.reduce((sum, c) => sum + c.n, 0);
  return (
    <TileBox tone="on">
      <TileButton preview={preview} label={`${main.name} weniger`} className="pk-streak-tally-round" onClick={() => bump(main.id, -1)}>
        <Minus size={15} strokeWidth={2.6} />
      </TileButton>
      <span className="nova-w-stack pk-streak-tally-mid" title={`${main.name}: ${main.n}`}>
        <span className="nova-w-big">{countText(main.n)}</span>
        <span className="nova-w-small">{size === "l" && counters.length > 1 ? `${main.name} · ∑ ${countText(total)}` : main.name}</span>
      </span>
      <TileButton preview={preview} label={`${main.name} mehr`} className="pk-streak-tally-round pk-streak-tally-plus" onClick={() => bump(main.id, 1)}>
        <Plus size={15} strokeWidth={2.6} />
      </TileButton>
    </TileBox>
  );
}

function TallyRow({ counter, pinned, preview, onBump, onPin, onRename, onRemove, keyboard }: { counter: Counter; pinned: boolean; preview: boolean; onBump: (by: number) => void; onPin: () => void; onRename: (name: string) => void; onRemove: () => void; keyboard: (on: boolean) => void }) {
  const [name, setName] = useState(counter.name);
  const [armed, setArmed] = useState(false);
  const last = useRef(counter.name);
  useEffect(() => {
    if (counter.name !== last.current) {
      last.current = counter.name;
      setName(counter.name);
    }
  }, [counter.name]);
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(false), 3500);
    return () => clearTimeout(timer);
  }, [armed]);
  return (
    <li className="pk-streak-tally-row" data-pinned={pinned || undefined}>
      <button type="button" className="pk-streak-tally-pin" aria-label={pinned ? "Auf der Kachel" : "Auf die Kachel"} title={pinned ? "Auf der Kachel" : "Auf die Kachel"} aria-pressed={pinned} onClick={onPin}>
        <Pin size={12} />
      </button>
      <input
        className="pk-streak-tally-rename"
        value={name}
        maxLength={30}
        aria-label="Name"
        readOnly={preview}
        onPointerDown={() => keyboard(true)}
        onFocus={() => keyboard(true)}
        onChange={(event) => setName(event.target.value)}
        onBlur={() => {
          keyboard(false);
          if (name.trim()) onRename(name.trim());
          else setName(counter.name);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
      />
      <button type="button" className="pk-streak-tally-step" aria-label={`${counter.name} weniger`} disabled={counter.n <= 0} onClick={() => onBump(-1)}>
        <Minus size={14} strokeWidth={2.6} />
      </button>
      <b className="pk-streak-tally-n">{counter.n}</b>
      <button type="button" className="pk-streak-tally-step pk-streak-tally-step-plus" aria-label={`${counter.name} mehr`} onClick={() => onBump(1)}>
        <Plus size={14} strokeWidth={2.6} />
      </button>
      <button type="button" className="pk-streak-tally-del" data-armed={armed || undefined} aria-label={armed ? "Wirklich löschen" : "Zähler löschen"} title={armed ? "Nochmal klicken zum Löschen" : "Zähler löschen"} onClick={() => (armed ? onRemove() : setArmed(true))}>
        <Trash2 size={12} />
      </button>
    </li>
  );
}

function TallyCard({ config, setConfig, preview, keyboard }: DockWidgetProps<TallyConfig>) {
  const { counters, main, save, bump } = useTally({ config, setConfig, preview });
  const [text, setText] = useState("");
  const [armed, setArmed] = useState(false);
  useEffect(() => () => keyboard(false), [keyboard]);
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(false), 4000);
    return () => clearTimeout(timer);
  }, [armed]);
  const add = () => {
    const name = text.trim();
    if (!name || preview || counters.length >= MAX_COUNTERS) return;
    const id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
    save([...counters, { id, name: name.slice(0, 30), n: 0 }]);
    if (counters.length === 0) setConfig({ main: id });
    setText("");
  };
  const total = counters.reduce((sum, c) => sum + c.n, 0);
  const anyCounted = total > 0;
  return (
    <div className="nova-w-card pk-streak-tally-card" style={{ "--w-color": "#60a5fa" } as CSSProperties}>
      <CardHead icon={Tally5} title="Strichliste">
        {counters.length > 1 && <span className="pk-streak-tally-best" title="Alle Zähler zusammen">∑ {total}</span>}
      </CardHead>
      {counters.length === 0 ? (
        <p className="nova-w-empty">Noch kein Zähler. Leg unten einen an, zum Beispiel „Kaffee“ oder „Liegestütze“.</p>
      ) : (
        <ul className="pk-streak-tally-list">
          {counters.map((counter) => (
            <TallyRow
              key={counter.id}
              counter={counter}
              pinned={main?.id === counter.id}
              preview={preview}
              keyboard={keyboard}
              onBump={(by) => bump(counter.id, by)}
              onPin={() => !preview && setConfig({ main: counter.id })}
              onRename={(name) => save(counters.map((c) => (c.id === counter.id ? { ...c, name } : c)))}
              onRemove={() => save(counters.filter((c) => c.id !== counter.id))}
            />
          ))}
        </ul>
      )}
      {counters.length < MAX_COUNTERS && (
        <form
          className="nova-w-add"
          onSubmit={(event) => {
            event.preventDefault();
            add();
          }}
        >
          <input value={text} maxLength={30} placeholder="Neuer Zähler" aria-label="Neuer Zähler" readOnly={preview} onPointerDown={() => keyboard(true)} onFocus={() => keyboard(true)} onBlur={() => keyboard(false)} onChange={(event) => setText(event.target.value)} />
          <button type="submit" aria-label="Zähler hinzufügen" disabled={!text.trim()}>
            <Plus size={15} />
          </button>
        </form>
      )}
      {anyCounted && (
        <button
          type="button"
          className="pk-streak-tally-reset"
          data-armed={armed || undefined}
          onClick={() => {
            if (preview) return;
            if (!armed) {
              setArmed(true);
              return;
            }
            setArmed(false);
            save(counters.map((c) => ({ ...c, n: 0 })));
          }}
        >
          <RotateCcw size={12} /> {armed ? "Sicher? Nochmal" : "Alle auf 0"}
        </button>
      )}
      <p className="nova-w-foot">Der Pin legt fest, welcher Zähler auf der Kachel steht.</p>
    </div>
  );
}

export const tallyWidget = defineWidget<TallyConfig>({
  kind: "tally",
  name: "Strichliste",
  description: "Zählen mit Plus und Minus – mehrere Zähler, einer davon direkt auf der Kachel.",
  category: "work",
  icon: Tally5,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { counters: [{ id: "first", name: "Striche", n: 0 }], main: "first" },
  keywords: "strichliste zähler zählen counter striche plus minus klicker tally punkte kaffee wasser getränke",
  cardWidth: 320,
  Tile: TallyTile,
  Card: TallyCard,
});
