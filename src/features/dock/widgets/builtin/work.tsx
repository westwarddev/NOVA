import { useQueryClient } from "@tanstack/react-query";
import { Calculator, ChevronDown, Copy, Delete, ExternalLink, Plus, StickyNote } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import type { Note } from "@/features/productivity/model";
import { CardHead, TileBox } from "../kit";
import { useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import { NOVA_DATA_KEY, type NovaData, newNovaNote, noteName, notesInOrder, openNovaPage, SAMPLE_NOTE, saveNovaNote, useFreshOnOpen, useNoteMove, useNovaData } from "./nova";

// ---------------------------------------------------------------------------
// Notizzettel
// ---------------------------------------------------------------------------

export const NOTE_COLORS = {
  gelb: { paper: "#fde68a", ink: "#3b2f0b", name: "Gelb" },
  rosa: { paper: "#fbcfe8", ink: "#4a1230", name: "Rosa" },
  mint: { paper: "#bbf7d0", ink: "#0f3b22", name: "Mint" },
  blau: { paper: "#bfdbfe", ink: "#0f2847", name: "Blau" },
  lila: { paper: "#ddd6fe", ink: "#2a1a59", name: "Lila" },
} as const;
type NoteColor = keyof typeof NOTE_COLORS;

interface NoteConfig {
  color: NoteColor;
  /** The note of NOVA's (Aufgaben & Notizen) this paper shows; null: none chosen yet. */
  noteId: string | null;
}

/** Typing stops this long before the note goes to NOVA. */
const NOTE_SAVE_MS = 450;

/** The note the paper shows (a picture without one: a sample). */
function useShownNote(noteId: string | null, preview: boolean) {
  const nova = useNovaData(true, !preview);
  const notes = nova.data?.notes ?? null;
  const stored = noteId && notes ? (notes.find((n) => n.id === noteId) ?? null) : null;
  return { nova, notes, stored, note: stored ?? (preview ? SAMPLE_NOTE : null) };
}

function NoteTile({ widget, config, setConfig, size, preview }: DockWidgetProps<NoteConfig>) {
  useNoteMove(widget.id, config.noteId ?? null, setConfig, preview);
  const { note } = useShownNote(config.noteId ?? null, preview);
  const paper = NOTE_COLORS[config.color] ?? NOTE_COLORS.gelb;
  const first = note && (note.title.trim() || note.body.trim()) ? noteName(note) : "";
  return (
    <TileBox className="nova-w-note" style={{ "--paper": paper.paper, "--ink": paper.ink } as CSSProperties}>
      <span className="nova-w-note-fold" aria-hidden />
      {size === "s" ? <StickyNote size="1.4em" strokeWidth={2} /> : <span className="nova-w-note-text">{first || "Notiz …"}</span>}
    </TileBox>
  );
}

function NoteCard({ widget, config, setConfig, preview, keyboard }: DockWidgetProps<NoteConfig>) {
  const client = useQueryClient();
  const noteId = config.noteId ?? null;
  useNoteMove(widget.id, noteId, setConfig, preview);
  useFreshOnOpen(preview);
  const { nova, notes, stored, note } = useShownNote(noteId, preview);
  const paper = NOTE_COLORS[config.color] ?? NOTE_COLORS.gelb;
  const field = useRef<HTMLTextAreaElement>(null);
  /** What is typed and not yet in NOVA (null: the paper shows NOVA's text). */
  const [draft, setDraft] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const [state, setState] = useState<"idle" | "saving" | "failed">("idle");
  const draftRef = useRef(draft);
  draftRef.current = draft;
  /** A note made here that NOVA's list may not show yet. */
  const made = useRef<Note | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** Saves go one after another, in the order typed. */
  const chain = useRef<Promise<unknown>>(Promise.resolve());
  const current = useRef(stored);
  current.current = stored;
  /** The note it shows, also before the dock passed a just-made one's id back down. */
  const configRef = useRef(noteId);
  configRef.current = noteId ?? configRef.current;

  /** What is typed goes into NOVA now: into the note shown, else into a new one (shown from then on). */
  const flush = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    const body = draftRef.current;
    if (body === null || preview) return;
    let base = current.current ?? (made.current && made.current.id === configRef.current ? made.current : null);
    if (!base) {
      base = newNovaNote(body);
      setConfig({ noteId: base.id });
      configRef.current = base.id;
    }
    const next: Note = { ...base, body };
    made.current = next;
    setState("saving");
    chain.current = chain.current
      .then(() => saveNovaNote(client, next))
      .then(
        (saved) => {
          if (made.current?.id === saved.id) made.current = saved;
          // NOVA's text is the typed one now: the paper shows NOVA's again.
          const inList = client.getQueryData<NovaData>(NOVA_DATA_KEY)?.notes.some((n) => n.id === saved.id && n.body === body);
          if (draftRef.current === body && inList) setDraft(null);
          setState("idle");
        },
        () => setState("failed"),
      );
  };
  const flushRef = useRef(flush);
  flushRef.current = flush;

  useEffect(() => () => keyboard(false), [keyboard]);
  // Leaving (the card closes, the page goes): what is typed is saved first.
  useEffect(() => {
    if (preview) return;
    const away = () => flushRef.current();
    window.addEventListener("pagehide", away);
    return () => {
      window.removeEventListener("pagehide", away);
      away();
    };
  }, [preview]);

  const type = (body: string) => {
    setDraft(body);
    if (preview) return;
    setState("saving");
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => flushRef.current(), NOTE_SAVE_MS);
  };
  const pick = (id: string) => {
    flush();
    setDraft(null);
    setPicking(false);
    if (preview || id === noteId) return;
    made.current = null;
    configRef.current = id;
    setConfig({ noteId: id });
  };
  /** A new, empty note in NOVA, shown here from now on. */
  const fresh = () => {
    flush();
    setDraft(null);
    setPicking(false);
    if (preview) return;
    const empty = newNovaNote("");
    made.current = empty;
    configRef.current = empty.id;
    setConfig({ noteId: empty.id });
    chain.current = chain.current.then(() => saveNovaNote(client, empty)).catch(() => setState("failed"));
    setTimeout(() => field.current?.focus(), 0);
  };

  // The note it showed was deleted in NOVA (not one just made here).
  const gone = !preview && notes !== null && noteId !== null && !stored && made.current?.id !== noteId;
  // Nothing chosen yet while NOVA has notes, or its note is gone: which one should it be?
  const choosing = picking || (!preview && notes !== null && draft === null && ((noteId === null && notes.length > 0) || gone));
  const body = draft ?? note?.body ?? (made.current?.id === noteId ? made.current.body : "");
  const status =
    state === "failed"
      ? "Nicht gespeichert – NOVA antwortet gerade nicht"
      : !preview && nova.isError && draft === null
        ? "NOVAs Notizen sind gerade nicht erreichbar"
        : body.length
          ? `${body.length} Zeichen · ${draft !== null || state === "saving" ? "speichert …" : "in NOVA gespeichert"}`
          : "Landet in NOVAs Notizen";
  return (
    <div className="nova-w-card nova-w-note-card" style={{ "--paper": paper.paper, "--ink": paper.ink } as CSSProperties}>
      <div className="nova-w-note-head">
        <StickyNote size={14} />
        <button type="button" className="nova-w-note-pick" aria-expanded={choosing} title="Welche Notiz aus NOVA" onClick={() => setPicking(!choosing)}>
          <span>{note?.title.trim() || "Notiz"}</span>
          <ChevronDown size={12} />
        </button>
        <span className="nova-w-note-colors" role="radiogroup" aria-label="Farbe">
          {(Object.keys(NOTE_COLORS) as NoteColor[]).map((color) => (
            <button key={color} type="button" role="radio" aria-checked={color === config.color} aria-label={NOTE_COLORS[color].name} style={{ background: NOTE_COLORS[color].paper }} onClick={() => setConfig({ color })} />
          ))}
        </span>
      </div>
      {choosing ? (
        <div className="nova-w-note-list" role="listbox" aria-label="Notiz aus NOVA">
          <p>{gone ? "Diese Notiz gibt es in NOVA nicht mehr. Welche soll hier liegen?" : "Welche Notiz aus NOVA soll hier liegen?"}</p>
          <button type="button" className="nova-w-note-new" onClick={fresh}>
            <Plus size={13} /> Neue Notiz
          </button>
          {notesInOrder(notes ?? []).map((n) => (
            <button key={n.id} type="button" role="option" aria-selected={n.id === noteId} onClick={() => pick(n.id)}>
              <b>{noteName(n)}</b>
              <small>{n.body.replace(/\s+/g, " ").trim().slice(0, 70) || "leer"}</small>
            </button>
          ))}
        </div>
      ) : (
        <textarea
          ref={field}
          value={body}
          maxLength={20_000}
          placeholder="Schreib etwas auf …"
          spellCheck
          onPointerDown={() => keyboard(true)}
          onFocus={() => keyboard(true)}
          onChange={(event) => type(event.target.value)}
        />
      )}
      <span className="nova-w-note-count">
        <span>{status}</span>
        <button type="button" className="nova-w-note-open" onClick={() => void openNovaPage("productivity", preview)}>
          In NOVA <ExternalLink size={10} />
        </button>
      </span>
    </div>
  );
}

export const noteWidget = defineWidget<NoteConfig>({
  kind: "note",
  name: "Notizzettel",
  description: "Eine deiner Notizen aus NOVA als Zettel – speichert sich von selbst.",
  category: "work",
  icon: StickyNote,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { color: "gelb", noteId: null },
  keywords: "notiz zettel merken text post-it nova notizen",
  cardWidth: 290,
  Tile: NoteTile,
  Card: NoteCard,
});

// ---------------------------------------------------------------------------
// Rechner (ohne eval: ein eigener kleiner Rechenweg)
// ---------------------------------------------------------------------------

type Op = "+" | "-" | "×" | "÷";
type Token = number | Op;

/** Reads "12,5+3×4" (or with "." and "*" "/"): numbers, the four operators, "%" after a number.
 * Which numbers were percentages is kept (`percent`, by their place in `tokens`). */
export function tokenize(expression: string): { tokens: Token[]; percent: Set<number> } | null {
  const tokens: Token[] = [];
  const percent = new Set<number>();
  const text = expression.replace(/\s+/g, "").replace(/\*/g, "×").replace(/\//g, "÷").replace(/x/gi, "×").replace(/−/g, "-");
  let i = 0;
  while (i < text.length) {
    const char = text[i]!;
    const unary = char === "-" && (tokens.length === 0 || typeof tokens.at(-1) === "string");
    if (/[0-9,.]/.test(char) || unary) {
      let j = i + (unary ? 1 : 0);
      while (j < text.length && /[0-9,.]/.test(text[j]!)) j++;
      const raw = text.slice(i, j).replace(",", ".");
      if ((raw.match(/\./g) ?? []).length > 1 || raw === "-" || raw === "." || raw === "-.") return null;
      let value = Number(raw);
      if (text[j] === "%") {
        value /= 100;
        percent.add(tokens.length);
        j++;
      }
      if (!Number.isFinite(value)) return null;
      tokens.push(value);
      i = j;
    } else if (char === "+" || char === "-" || char === "×" || char === "÷") {
      if (tokens.length === 0 || typeof tokens.at(-1) === "string") return null;
      tokens.push(char);
      i++;
    } else return null;
  }
  return { tokens, percent };
}

/** The value of an expression, point before line, or null if it isn't one (or divides by zero).
 * A percentage added or taken away is a share of what comes before it, as on a calculator:
 * "200+10%" is 220, "200×10%" is 20. */
export function evaluate(expression: string): number | null {
  const read = tokenize(expression);
  if (!read) return null;
  const { tokens, percent } = read;
  if (tokens.length === 0 || typeof tokens.at(-1) === "string") return null;
  // First × and ÷ (into terms), then + and −, left to right.
  const terms: { value: number; share: boolean }[] = [];
  const signs: ("+" | "-")[] = [];
  let current = tokens[0] as number;
  let share = percent.has(0);
  for (let i = 1; i < tokens.length; i += 2) {
    const op = tokens[i] as Op;
    const next = tokens[i + 1] as number;
    if (op === "×") {
      current *= next;
      share = false;
    } else if (op === "÷") {
      if (next === 0) return null;
      current /= next;
      share = false;
    } else {
      terms.push({ value: current, share });
      signs.push(op);
      current = next;
      share = percent.has(i + 1);
    }
  }
  terms.push({ value: current, share });
  let total = terms[0]!.value;
  for (let i = 1; i < terms.length; i++) {
    const term = terms[i]!;
    const value = term.share ? total * term.value : term.value;
    total = signs[i - 1] === "+" ? total + value : total - value;
  }
  return Number.isFinite(total) ? total : null;
}

/** A result the German way, without float noise: "0,3", "1.234.567", "3,333333333". */
export function formatNumber(value: number): string {
  if (Math.abs(value) >= 1e15 || (Math.abs(value) < 1e-9 && value !== 0)) return value.toExponential(6).replace(".", ",");
  const rounded = Number(value.toPrecision(12));
  return rounded.toLocaleString("de-DE", { maximumFractionDigits: 10 });
}

interface CalcData {
  expression: string;
  history: { expression: string; result: string }[];
}
const CALC_START: CalcData = { expression: "", history: [] };

const KEYS = ["C", "⌫", "%", "÷", "7", "8", "9", "×", "4", "5", "6", "-", "1", "2", "3", "+", "±", "0", ",", "="] as const;

function CalcTile({ widget, size, preview }: DockWidgetProps) {
  const [data] = useWidgetData<CalcData>(widget.id, CALC_START, !preview);
  const last = data.history.at(-1);
  return (
    <TileBox className="nova-w-calc-tile">
      <span className="nova-w-calc-glyph" aria-hidden>
        <i />
        <i />
        <i />
        <i />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{last ? `= ${last.result}` : "Rechner"}</b>
          <span className="nova-w-small">{last ? last.expression : "rechnet sofort"}</span>
        </span>
      )}
    </TileBox>
  );
}

function CalcCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useWidgetData<CalcData>(widget.id, CALC_START, !preview);
  const [copied, setCopied] = useState(false);
  const live = evaluate(data.expression);
  const press = (key: string) =>
    setData((now) => {
      const e = now.expression;
      if (key === "C") return { ...now, expression: "" };
      if (key === "⌫") return { ...now, expression: e.slice(0, -1) };
      if (key === "=") {
        const value = evaluate(e);
        if (value === null) return now;
        const result = formatNumber(value);
        // Go on from the result (a plain number; one too big or small for that starts afresh).
        const plain = String(Number(value.toPrecision(12))).replace(".", ",");
        return { expression: /e/i.test(plain) ? "" : plain, history: [...now.history, { expression: e, result }].slice(-4) };
      }
      if (key === "±") {
        // The last number's sign: after an operator (or at the start) a "-" is its sign, never the operator.
        const match = /(^|[+\-×÷])(-?)([0-9,]+%?)$/.exec(e);
        if (!match) return now;
        const before = e.slice(0, e.length - match[0].length) + match[1];
        return { ...now, expression: before + (match[2] ? "" : "-") + match[3] };
      }
      // Operators replace one just typed; a number can't start with an operator (but "-").
      if ("+-×÷".includes(key)) {
        if ((e === "" || e === "-") && key !== "-") return now;
        return { ...now, expression: /[+\-×÷]$/.test(e) ? e.slice(0, -1) + key : e + key };
      }
      if (key === "," && /[0-9]*,[0-9]*$/.test(e.split(/[+\-×÷]/).at(-1) ?? "")) return now;
      return { ...now, expression: (e + key).slice(0, 60) };
    });
  // Typed keys, while the dock has the keyboard (a click on the card asks for it).
  useEffect(() => {
    // A picture (the gallery) takes no keys: they belong to the page around it.
    if (preview) return;
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest?.("input, textarea, [contenteditable]")) return;
      // Escape closes the card (the dock's own rule); Delete clears.
      const map: Record<string, string> = { Enter: "=", "=": "=", Backspace: "⌫", Delete: "C", "*": "×", x: "×", "/": "÷", ".": ",", ",": ",", "+": "+", "-": "-", "%": "%" };
      const key = /^[0-9]$/.test(event.key) ? event.key : map[event.key];
      if (!key) return;
      event.preventDefault();
      press(key);
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      keyboard(false);
    };
    // press only reads setData (stable).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [keyboard, preview]);
  const copy = () => {
    if (live === null) return;
    void navigator.clipboard?.writeText(formatNumber(live)).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1200);
    });
  };
  return (
    <div className="nova-w-card nova-w-calc" onPointerDown={() => keyboard(true)}>
      <CardHead icon={Calculator} title="Rechner">
        <button type="button" className="nova-w-icon-btn" aria-label="Ergebnis kopieren" disabled={live === null} onClick={copy}>
          <Copy size={13} />
        </button>
        {copied && <span className="nova-w-small">kopiert</span>}
      </CardHead>
      <div className="nova-w-calc-screen" aria-live="polite">
        <span className="nova-w-calc-history">{data.history.at(-1) ? `${data.history.at(-1)!.expression} = ${data.history.at(-1)!.result}` : " "}</span>
        <span className="nova-w-calc-expr">{data.expression.replace(/-/g, "−") || "0"}</span>
        <b className="nova-w-calc-result">{live !== null && data.expression && !/^-?[0-9,]+$/.test(data.expression) ? `= ${formatNumber(live)}` : " "}</b>
      </div>
      <div className="nova-w-keys">
        {KEYS.map((key) => (
          <button key={key} type="button" data-kind={key === "=" ? "equals" : "+-×÷%".includes(key) ? "op" : key === "C" || key === "⌫" ? "fn" : undefined} aria-label={key === "⌫" ? "Löschen" : key === "C" ? "Alles löschen" : key} onClick={() => press(key)}>
            {key === "⌫" ? <Delete size={16} /> : key === "-" ? "−" : key}
          </button>
        ))}
      </div>
    </div>
  );
}

export const calcWidget = defineWidget<Record<string, unknown>>({
  kind: "calc",
  name: "Rechner",
  description: "Rechnet beim Tippen mit, Punkt vor Strich, mit Tastatur und Kopieren.",
  category: "work",
  icon: Calculator,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "taschenrechner rechnen mathe prozent",
  cardWidth: 268,
  Tile: CalcTile,
  Card: CalcCard,
});
