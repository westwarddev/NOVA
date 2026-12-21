import { Check, Copy, Crown, Eraser, Plus, Shuffle, Signpost, Sparkles, Swords, Users, X } from "lucide-react";
import { type CSSProperties, useEffect, useMemo, useRef, useState } from "react";
import { prefersReducedMotion } from "@/design/themeDom";
import { Btn, CardHead, Chips, Stepper, TileBox } from "../../kit";
import { useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./decide-teams.css";

// ---------------------------------------------------------------------------
// Shared
// ---------------------------------------------------------------------------

type Rand = () => number;

function shuffled<T>(list: readonly T[], rand: Rand = Math.random): T[] {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1));
    const a = out[i] as T;
    out[i] = out[j] as T;
    out[j] = a;
  }
  return out;
}

const COLORS = ["#ff6b6b", "#4dabf7", "#8ce99a", "#ffd43b", "#b197fc", "#ffa94d", "#66d9e8", "#f783ac"] as const;
const colorAt = (index: number) => COLORS[index % COLORS.length] ?? "#4dabf7";

// ---------------------------------------------------------------------------
// Entscheidungshilfe: write the options down, NOVA picks
// ---------------------------------------------------------------------------

const DECIDE_MAX = 12;
const DECIDE_LABEL = 28;
const DECIDE_SAMPLE = ["Pizza", "Sushi", "Pasta", "Burger"];

interface DecideOption {
  t: string;
  /** Left out of the draw for now. */
  off: boolean;
}
type DecideMode = "random" | "duel";
interface DecideData {
  options: DecideOption[];
  last: string | null;
  mode: DecideMode;
  picks: number;
}
const DECIDE_DATA: DecideData = {
  options: DECIDE_SAMPLE.map((t) => ({ t, off: false })),
  last: null,
  mode: "random",
  picks: 0,
};

function cleanDecide(raw: unknown): DecideData {
  const source = raw && typeof raw === "object" ? (raw as Partial<Record<keyof DecideData, unknown>>) : {};
  const options: DecideOption[] = [];
  const seen = new Set<string>();
  if (Array.isArray(source.options)) {
    for (const item of source.options as unknown[]) {
      const text = typeof item === "string" ? item : item && typeof item === "object" && typeof (item as { t?: unknown }).t === "string" ? (item as { t: string }).t : "";
      const t = text.trim().slice(0, DECIDE_LABEL);
      if (!t || seen.has(t.toLowerCase())) continue;
      seen.add(t.toLowerCase());
      options.push({ t, off: typeof item === "object" && item !== null && (item as { off?: unknown }).off === true });
      if (options.length === DECIDE_MAX) break;
    }
  } else return DECIDE_DATA;
  return {
    options,
    last: typeof source.last === "string" ? source.last : null,
    mode: source.mode === "duel" ? "duel" : "random",
    picks: typeof source.picks === "number" && Number.isFinite(source.picks) ? Math.max(0, Math.floor(source.picks)) : 0,
  };
}

function useDecide(id: string, preview: boolean) {
  const [raw, setRaw] = useWidgetData<unknown>(id, DECIDE_DATA, !preview);
  const data = useMemo(() => cleanDecide(raw), [raw]);
  const setData = (change: (now: DecideData) => DecideData) => setRaw((now: unknown) => change(cleanDecide(now)));
  return [data, setData] as const;
}

interface DecideFrame {
  flash: number | null;
  gone: readonly number[];
}
interface DecideRun {
  frames: readonly DecideFrame[];
  delays: readonly number[];
  at: number;
  winner: number;
}

/** The whole draw ahead of time: which frame shows what, how long each one stays. */
function planDecide(active: readonly number[], mode: DecideMode, calm: boolean, rand: Rand = Math.random): DecideRun | null {
  const total = active.length;
  if (total < 2) return null;
  const winnerPos = Math.floor(rand() * total);
  const winner = active[winnerPos] as number;
  if (mode === "duel") {
    const order = shuffled(
      active.filter((i) => i !== winner),
      rand,
    );
    const frames: DecideFrame[] = [{ flash: null, gone: [] }];
    for (let k = 1; k <= order.length; k++) frames.push({ flash: null, gone: order.slice(0, k) });
    frames.push({ flash: winner, gone: order });
    return { frames, delays: frames.map(() => (calm ? 160 : 620)), at: 0, winner };
  }
  if (calm) {
    return { frames: [{ flash: active[(winnerPos + 1) % total] as number, gone: [] }, { flash: winner, gone: [] }], delays: [260, 0], at: 0, winner };
  }
  const steps = 16;
  const frames: DecideFrame[] = [];
  const delays: number[] = [];
  for (let k = 0; k < steps; k++) {
    frames.push({ flash: active[(((winnerPos - (steps - 1 - k)) % total) + total) % total] as number, gone: [] });
    delays.push(Math.round(55 + 230 * Math.pow(k / (steps - 1), 2.2)));
  }
  return { frames, delays, at: 0, winner };
}

function DecideTile({ widget, size, preview }: DockWidgetProps) {
  const [data] = useDecide(widget.id, preview);
  const active = data.options.filter((o) => !o.off).length;
  const last = preview ? "Sushi" : data.last;
  return (
    <TileBox className="pk-decide-teams-tile">
      <span className="pk-decide-teams-glyph" aria-hidden>
        <Signpost size="2.3em" strokeWidth={2} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{last ?? "Entscheide"}</b>
          <span className="nova-w-small">{last ? "zuletzt gewählt" : `${active} Optionen`}</span>
        </span>
      )}
    </TileBox>
  );
}

function DecideCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useDecide(widget.id, preview);
  const [draft, setDraft] = useState("");
  const [hint, setHint] = useState<string | null>(null);
  const [run, setRun] = useState<DecideRun | null>(null);
  const [won, setWon] = useState<string | null>(preview ? "Sushi" : null);
  const options = data.options;
  const active = useMemo(() => options.flatMap((o, i) => (o.off ? [] : [i])), [options]);
  const grab = () => {
    if (!preview) keyboard(true);
  };
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );

  // The draw runs frame by frame; it only exists while this card is open.
  useEffect(() => {
    if (!run || preview) return;
    const timer = setTimeout(() => {
      const next = run.at + 1;
      if (next < run.frames.length - 1) return setRun({ ...run, at: next });
      const label = options[run.winner]?.t ?? null;
      setRun(null);
      setWon(label);
      if (label) setData((d) => ({ ...d, last: label, picks: d.picks + 1 }));
    }, run.delays[run.at] ?? 200);
    return () => clearTimeout(timer);
    // The options are as they were when it began (nothing can be edited meanwhile).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [run, preview]);

  const go = () => {
    if (run || preview) return;
    const plan = planDecide(active, data.mode, prefersReducedMotion());
    if (!plan) return;
    setWon(null);
    setHint(null);
    setRun(plan);
  };
  const add = () => {
    const text = draft.trim().slice(0, DECIDE_LABEL);
    if (!text || options.length >= DECIDE_MAX || run) return;
    if (options.some((o) => o.t.toLowerCase() === text.toLowerCase())) return setHint(`„${text}“ steht schon da.`);
    setData((d) => ({ ...d, options: [...d.options, { t: text, off: false }] }));
    setDraft("");
    setHint(null);
    setWon(null);
  };
  const toggle = (index: number) => {
    if (run) return;
    setData((d) => ({ ...d, options: d.options.map((o, i) => (i === index ? { ...o, off: !o.off } : o)) }));
    setWon(null);
  };
  const remove = (index: number) => {
    if (run) return;
    setData((d) => ({ ...d, options: d.options.filter((_, i) => i !== index) }));
    setWon(null);
  };

  const frame = run?.frames[run.at];
  const winnerIndex = won === null ? -1 : options.findIndex((o) => o.t === won);
  const banner = run ? (data.mode === "duel" ? "Einer nach dem anderen fliegt raus …" : "NOVA überlegt …") : won ?? (active.length < 2 ? "Mindestens zwei Optionen, bitte." : data.last ? `Zuletzt: ${data.last}` : "Trag ein, was zur Wahl steht.");

  return (
    <div className="nova-w-card pk-decide-teams-card pk-decide-teams-decide">
      <CardHead icon={Signpost} title="Entscheidungshilfe">
        {data.picks > 0 && <span>{data.picks}× entschieden</span>}
      </CardHead>
      <div className="pk-decide-teams-banner" data-win={(won !== null && !run) || undefined} data-run={run ? "" : undefined} aria-live="polite">
        {won !== null && !run && <Sparkles size={16} strokeWidth={2.2} aria-hidden />}
        <span key={run ? "run" : (won ?? "idle")}>{banner}</span>
      </div>
      <ul className="pk-decide-teams-list" aria-label="Optionen">
        {options.map((option, i) => {
          const state = run ? (run.frames[run.at]?.gone.includes(i) ? "gone" : frame?.flash === i ? "flash" : option.off ? "off" : "idle") : i === winnerIndex && !option.off ? "win" : option.off ? "off" : "idle";
          return (
            <li key={option.t} className="pk-decide-teams-opt" data-state={state} style={{ "--c": colorAt(i) } as CSSProperties}>
              <button type="button" className="pk-decide-teams-opt-toggle" aria-pressed={!option.off} aria-label={option.off ? `${option.t} wieder dabei` : `${option.t} aussetzen`} title={option.off ? "Wieder dabei" : "Diesmal aussetzen"} disabled={Boolean(run)} onClick={() => toggle(i)}>
                <Check size={12} strokeWidth={3} />
              </button>
              <span>{option.t}</span>
              <button type="button" className="pk-decide-teams-opt-x" aria-label={`${option.t} entfernen`} disabled={Boolean(run)} onClick={() => remove(i)}>
                <X size={12} strokeWidth={2.6} />
              </button>
            </li>
          );
        })}
        {options.length === 0 && <li className="nova-w-empty">Noch nichts da. Schreib unten die Möglichkeiten auf.</li>}
      </ul>
      <form
        className="pk-decide-teams-add"
        onSubmit={(event) => {
          event.preventDefault();
          add();
        }}
      >
        <input value={draft} maxLength={DECIDE_LABEL} placeholder={options.length >= DECIDE_MAX ? "Die Liste ist voll" : "Neue Option …"} aria-label="Neue Option" disabled={options.length >= DECIDE_MAX || Boolean(run)} onPointerDown={grab} onFocus={grab} onChange={(event) => {
          setDraft(event.target.value);
          setHint(null);
        }} />
        <Btn tone="primary" round label="Hinzufügen" disabled={!draft.trim() || options.length >= DECIDE_MAX || Boolean(run)} onClick={add}>
          <Plus size={16} strokeWidth={2.6} />
        </Btn>
      </form>
      <div className="nova-w-row pk-decide-teams-foot">
        <Chips
          label="Art der Auswahl"
          value={data.mode}
          options={[
            { value: "random", label: "Zufall" },
            { value: "duel", label: "Ausscheiden" },
          ]}
          onChange={(mode) => !run && setData((d) => ({ ...d, mode }))}
        />
        <Btn tone="primary" disabled={Boolean(run) || active.length < 2} onClick={go}>
          {data.mode === "duel" ? <Swords size={15} /> : <Sparkles size={15} />} NOVA wählt
        </Btn>
      </div>
      <p className="nova-w-foot">{hint ?? `${active.length} von ${options.length} dabei · Haken weg heißt: diesmal nicht.`}</p>
    </div>
  );
}

export const decideWidget = defineWidget<Record<string, unknown>>({
  kind: "decide",
  name: "Entscheidungshilfe",
  description: "Trag deine Optionen ein, NOVA wählt – per Zufall oder als Ausscheidung.",
  category: "work",
  icon: Signpost,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "entscheidung entscheiden wählen auswahl zufall optionen los würfeln essen kino was tun unentschlossen duell ausscheidung",
  cardWidth: 300,
  Tile: DecideTile,
  Card: DecideCard,
});

// ---------------------------------------------------------------------------
// Team-Auslosung: names in, teams out
// ---------------------------------------------------------------------------

const NAMES_MAX = 48;
const NAME_LEN = 24;
const TEAMS_MAX = 6;
const TEAM_NAMES = ["Rot", "Blau", "Grün", "Gelb", "Lila", "Orange"] as const;
const SAMPLE_NAMES = "Anna\nBen\nCem\nDana\nEmil\nFiona\nGreta\nHannes";

interface TeamsData {
  text: string;
  teams: number;
  captains: boolean;
  result: string[][];
}
const TEAMS_DATA: TeamsData = { text: "", teams: 2, captains: false, result: [] };

/** The names written down: one per line, or split by comma or semicolon. */
function parseNames(text: string): string[] {
  return text
    .split(/[\n,;]+/)
    .map((name) => name.trim().slice(0, NAME_LEN))
    .filter(Boolean)
    .slice(0, NAMES_MAX);
}

/** Dealt round the table, so team sizes differ by one at most; which team gets the extra one is drawn too. */
function dealTeams(names: readonly string[], count: number, rand: Rand = Math.random): string[][] {
  const n = Math.max(1, Math.min(count, names.length));
  const teams: string[][] = Array.from({ length: n }, () => []);
  shuffled(names, rand).forEach((name, i) => teams[i % n]?.push(name));
  return shuffled(teams, rand);
}

function cleanTeams(raw: unknown): TeamsData {
  const source = raw && typeof raw === "object" ? (raw as Partial<Record<keyof TeamsData, unknown>>) : {};
  const result: string[][] = [];
  if (Array.isArray(source.result)) {
    for (const team of (source.result as unknown[]).slice(0, TEAMS_MAX)) {
      if (Array.isArray(team)) result.push((team as unknown[]).filter((m): m is string => typeof m === "string").slice(0, NAMES_MAX));
    }
  }
  const teams = typeof source.teams === "number" && Number.isFinite(source.teams) ? Math.min(TEAMS_MAX, Math.max(2, Math.round(source.teams))) : 2;
  return { text: typeof source.text === "string" ? source.text.slice(0, 2000) : "", teams, captains: source.captains === true, result };
}

function useTeams(id: string, preview: boolean) {
  const [raw, setRaw] = useWidgetData<unknown>(id, TEAMS_DATA, !preview, 400);
  const data = useMemo(() => cleanTeams(raw), [raw]);
  const setData = (change: (now: TeamsData) => TeamsData) => setRaw((now: unknown) => change(cleanTeams(now)));
  return [data, setData] as const;
}

const SAMPLE_RESULT: string[][] = [
  ["Anna", "Cem", "Fiona", "Hannes"],
  ["Ben", "Dana", "Emil", "Greta"],
];

function teamsText(teams: readonly (readonly string[])[], captains: boolean): string {
  return teams.map((team, i) => `Team ${TEAM_NAMES[i % TEAM_NAMES.length]}: ${team.map((name, j) => (captains && j === 0 ? `${name} (Kapitän)` : name)).join(", ")}`).join("\n");
}

function TeamsTile({ widget, size, preview }: DockWidgetProps) {
  const [data] = useTeams(widget.id, preview);
  const result = preview && data.result.length === 0 ? SAMPLE_RESULT : data.result;
  const names = preview && !data.text ? SAMPLE_NAMES.split("\n").length : parseNames(data.text).length;
  return (
    <TileBox className="pk-decide-teams-tile">
      <span className="pk-decide-teams-glyph" aria-hidden>
        <Users size="2.3em" strokeWidth={2} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{result.length > 0 ? `${result.length} Teams` : "Teams losen"}</b>
          <span className="nova-w-small">{names > 0 ? `${names} Namen` : "Namen eintragen"}</span>
        </span>
      )}
    </TileBox>
  );
}

function TeamsCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useTeams(widget.id, preview);
  const [round, setRound] = useState(0);
  const [copied, setCopied] = useState(false);
  const [sure, setSure] = useState(false);
  const copyTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const grab = () => {
    if (!preview) keyboard(true);
  };
  useEffect(
    () => () => {
      clearTimeout(copyTimer.current);
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );
  useEffect(() => {
    if (!sure) return;
    const timer = setTimeout(() => setSure(false), 3000);
    return () => clearTimeout(timer);
  }, [sure]);

  const text = preview && !data.text ? SAMPLE_NAMES : data.text;
  const names = useMemo(() => parseNames(text), [text]);
  const result = preview && data.result.length === 0 ? SAMPLE_RESULT : data.result;
  const teamCount = Math.min(data.teams, Math.max(2, names.length));
  const ready = names.length >= 2;

  const draw = () => {
    if (preview || !ready) return;
    setData((d) => ({ ...d, result: dealTeams(parseNames(d.text), d.teams) }));
    setRound((n) => n + 1);
  };
  const copy = () => {
    if (preview || result.length === 0) return;
    navigator.clipboard.writeText(teamsText(result, data.captains)).then(
      () => {
        setCopied(true);
        clearTimeout(copyTimer.current);
        copyTimer.current = setTimeout(() => setCopied(false), 1600);
      },
      () => {},
    );
  };
  const clear = () => {
    if (preview) return;
    if (!sure) return setSure(true);
    setSure(false);
    setData((d) => ({ ...d, text: "", result: [] }));
  };

  return (
    <div className="nova-w-card pk-decide-teams-card pk-decide-teams-teams">
      <CardHead icon={Users} title="Team-Auslosung">
        <span>{names.length} {names.length === 1 ? "Name" : "Namen"}</span>
      </CardHead>
      <textarea
        className="pk-decide-teams-names"
        value={text}
        rows={4}
        placeholder={"Ein Name pro Zeile\noder mit Komma getrennt …"}
        aria-label="Namen"
        readOnly={preview}
        onPointerDown={grab}
        onFocus={grab}
        onChange={(event) => setData((d) => ({ ...d, text: event.target.value.slice(0, 2000) }))}
      />
      <div className="pk-decide-teams-opts">
        <Stepper label="Teams" value={teamCount} min={2} max={Math.min(TEAMS_MAX, Math.max(2, names.length))} onChange={(teams) => setData((d) => ({ ...d, teams }))} />
        <Chips
          label="Kapitäne"
          value={data.captains ? "yes" : "no"}
          options={[
            { value: "no", label: "Ohne Kapitän" },
            { value: "yes", label: "Mit Kapitän" },
          ]}
          onChange={(value) => setData((d) => ({ ...d, captains: value === "yes" }))}
        />
      </div>
      <div className="nova-w-row">
        <Btn tone="primary" wide disabled={!ready} onClick={draw}>
          <Shuffle size={15} /> {result.length > 0 ? "Neu auslosen" : "Auslosen"}
        </Btn>
        <Btn tone={sure ? "danger" : "ghost"} label={sure ? "Wirklich alle Namen löschen?" : "Namen und Teams löschen"} disabled={!data.text && data.result.length === 0} onClick={clear}>
          <Eraser size={14} /> {sure ? "Sicher?" : "Leeren"}
        </Btn>
      </div>
      {result.length > 0 ? (
        <>
          <div className="pk-decide-teams-grid" key={round} data-many={result.length > 3 || undefined}>
            {result.map((team, i) => (
              <section key={i} className="pk-decide-teams-team" style={{ "--c": colorAt(i), "--i": i } as CSSProperties}>
                <h4>
                  <i aria-hidden />
                  Team {TEAM_NAMES[i % TEAM_NAMES.length]}
                  <small>{team.length}</small>
                </h4>
                <ul>
                  {team.map((name, j) => (
                    <li key={`${j}-${name}`}>
                      {data.captains && j === 0 ? <Crown size={11} strokeWidth={2.4} aria-label="Kapitän" /> : null}
                      <span>{name}</span>
                    </li>
                  ))}
                </ul>
              </section>
            ))}
          </div>
          <div className="nova-w-row pk-decide-teams-foot">
            <span className="nova-w-foot">Gleichmäßig verteilt, per Zufall.</span>
            <button type="button" className="nova-w-link" onClick={copy}>
              {copied ? <Check size={12} /> : <Copy size={12} />} {copied ? "Kopiert" : "Kopieren"}
            </button>
          </div>
        </>
      ) : (
        <p className="nova-w-foot">{ready ? "Bereit. Drück auf Auslosen." : "Mindestens zwei Namen, dann kann gelost werden."}</p>
      )}
    </div>
  );
}

export const teamsWidget = defineWidget<Record<string, unknown>>({
  kind: "teams",
  name: "Team-Auslosung",
  description: "Namen eintragen, Teams auslosen: gleichmäßig verteilt, auf Wunsch mit Kapitän.",
  category: "work",
  icon: Users,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "teams gruppen auslosen losen mannschaft aufteilen team bilden zufall kapitän namen schüler spiel turnier",
  cardWidth: 320,
  Tile: TeamsTile,
  Card: TeamsCard,
});
