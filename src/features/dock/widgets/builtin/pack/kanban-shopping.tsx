import { ArrowLeft, ArrowRight, Check, Columns3, Plus, ShoppingCart, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { CardHead, Ring, TileBox } from "../../kit";
import { useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./kanban-shopping.css";

// Two small helpers for the everyday: a three-column board (Offen, Dran, Fertig) and a shopping
// list. Both keep their data in the widget's own entry (useWidgetData); a picture (`preview`)
// shows a sample and keeps nothing. Nothing native, nothing that ticks.

const newId = () => `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

/** Two clicks for what removes several things at once: the second one has this long. */
const CONFIRM_MS = 4000;

/** A button that must be pressed twice (the second within a few seconds) before it does it. */
function useArmed(): [boolean, (run: () => void) => void] {
  const [armed, setArmed] = useState(false);
  useEffect(() => {
    if (!armed) return;
    const timer = setTimeout(() => setArmed(false), CONFIRM_MS);
    return () => clearTimeout(timer);
  }, [armed]);
  return [
    armed,
    (run) => {
      if (!armed) {
        setArmed(true);
        return;
      }
      setArmed(false);
      run();
    },
  ];
}

// ===========================================================================
// Mini-Kanban
// ===========================================================================

type Column = 0 | 1 | 2;
interface KanbanCard {
  id: string;
  text: string;
  col: Column;
}
interface KanbanData {
  cards: KanbanCard[];
}

const COLUMNS: readonly { id: Column; label: string; color: string; empty: string }[] = [
  { id: 0, label: "Offen", color: "#94a3b8", empty: "Nichts offen" },
  { id: 1, label: "Dran", color: "#fbbf24", empty: "Gerade nichts" },
  { id: 2, label: "Fertig", color: "#4ade80", empty: "Noch nichts" },
];
const MAX_CARDS = 60;

const KANBAN_START: KanbanData = { cards: [] };
const KANBAN_SAMPLE: KanbanData = {
  cards: [
    { id: "k1", text: "Steuer vorbereiten", col: 0 },
    { id: "k2", text: "Urlaub planen", col: 0 },
    { id: "k3", text: "Dock-Widgets testen", col: 1 },
    { id: "k4", text: "Wohnung aufräumen", col: 1 },
    { id: "k5", text: "Rechnung bezahlt", col: 2 },
  ],
};

/** What was kept, as safe cards (a hand-edited or older entry may be anything). */
function cardsOf(data: KanbanData): KanbanCard[] {
  if (!data || !Array.isArray(data.cards)) return [];
  return data.cards.filter((card): card is KanbanCard => Boolean(card) && typeof card.id === "string" && typeof card.text === "string" && (card.col === 0 || card.col === 1 || card.col === 2));
}

function countsOf(cards: readonly KanbanCard[]): [number, number, number] {
  return [cards.filter((c) => c.col === 0).length, cards.filter((c) => c.col === 1).length, cards.filter((c) => c.col === 2).length];
}

function KanbanTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useWidgetData<KanbanData>(widget.id, preview ? KANBAN_SAMPLE : KANBAN_START, !preview);
  const cards = cardsOf(data);
  const [open, doing, done] = countsOf(cards);
  const now = cards.find((c) => c.col === 1);
  const line = cards.length === 0 ? "Board ist leer" : `${open} offen · ${done} fertig`;
  return (
    <TileBox className="pk-kanban-shopping-ktile">
      <span className="pk-kanban-shopping-badge">
        <Columns3 size="1.3em" strokeWidth={2.2} />
        {doing > 0 && <i>{doing}</i>}
      </span>
      {size === "m" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{now ? now.text : doing === 0 && cards.length > 0 ? "Nichts dran" : "Mini-Kanban"}</b>
          <span className="nova-w-small">{line}</span>
        </span>
      )}
      {size === "l" && (
        <span className="pk-kanban-shopping-cols" aria-label={`${open} offen, ${doing} dran, ${done} fertig`}>
          {COLUMNS.map((col, index) => (
            <span key={col.id} className="pk-kanban-shopping-col-count" style={{ "--pk-col": col.color } as CSSProperties}>
              <b>{[open, doing, done][index]}</b>
              <small>{col.label}</small>
            </span>
          ))}
        </span>
      )}
    </TileBox>
  );
}

function KanbanCardView({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useWidgetData<KanbanData>(widget.id, preview ? KANBAN_SAMPLE : KANBAN_START, !preview);
  const cards = cardsOf(data);
  const [text, setText] = useState("");
  const [armed, press] = useArmed();
  useEffect(() => () => keyboard(false), [keyboard]);
  const change = (next: (list: KanbanCard[]) => KanbanCard[]) => setData((now) => ({ cards: next(cardsOf(now)) }));
  const add = () => {
    const title = text.trim().slice(0, 80);
    if (!title || cards.length >= MAX_CARDS) return;
    change((list) => [...list, { id: newId(), text: title, col: 0 }]);
    setText("");
  };
  const move = (id: string, to: number) => {
    if (to < 0 || to > 2) return;
    change((list) => list.map((card) => (card.id === id ? { ...card, col: to as Column } : card)));
  };
  const remove = (id: string) => change((list) => list.filter((card) => card.id !== id));
  const [, , done] = countsOf(cards);
  return (
    <div className="nova-w-card pk-kanban-shopping-kcard">
      <CardHead icon={Columns3} title="Mini-Kanban">
        <span className="pk-kanban-shopping-sum">{cards.length === 0 ? "leer" : `${done} von ${cards.length} fertig`}</span>
      </CardHead>
      <form
        className="nova-w-add"
        onSubmit={(event) => {
          event.preventDefault();
          add();
        }}
      >
        <input value={text} maxLength={80} placeholder="Neue Karte für „Offen“" onPointerDown={() => keyboard(true)} onFocus={() => keyboard(true)} onChange={(event) => setText(event.target.value)} />
        <button type="submit" aria-label="Karte hinzufügen" disabled={!text.trim() || cards.length >= MAX_CARDS}>
          <Plus size={15} />
        </button>
      </form>
      <div className="pk-kanban-shopping-board">
        {COLUMNS.map((col) => {
          const list = cards.filter((card) => card.col === col.id);
          return (
            <section key={col.id} className="pk-kanban-shopping-column" style={{ "--pk-col": col.color } as CSSProperties} aria-label={col.label}>
              <header>
                <i aria-hidden />
                <b>{col.label}</b>
                <span>{list.length}</span>
                {col.id === 2 && list.length > 0 && (
                  <button type="button" className="pk-kanban-shopping-clear" data-armed={armed || undefined} title="Alle fertigen Karten entfernen" onClick={() => press(() => change((all) => all.filter((card) => card.col !== 2)))}>
                    {armed ? "Sicher?" : "Leeren"}
                  </button>
                )}
              </header>
              <ul>
                {list.map((card) => (
                  <li key={card.id} data-done={col.id === 2 || undefined}>
                    <span className="pk-kanban-shopping-text">{card.text}</span>
                    <span className="pk-kanban-shopping-actions">
                      {col.id > 0 && (
                        <button type="button" aria-label={`${card.text} zurück nach ${COLUMNS[col.id - 1]?.label ?? ""}`} title="Zurück" onClick={() => move(card.id, col.id - 1)}>
                          <ArrowLeft size={12} />
                        </button>
                      )}
                      {col.id < 2 && (
                        <button type="button" aria-label={`${card.text} weiter nach ${COLUMNS[col.id + 1]?.label ?? ""}`} title="Weiter" onClick={() => move(card.id, col.id + 1)}>
                          <ArrowRight size={12} />
                        </button>
                      )}
                      <button type="button" aria-label={`${card.text} löschen`} title="Löschen" onClick={() => remove(card.id)}>
                        <X size={12} />
                      </button>
                    </span>
                  </li>
                ))}
                {list.length === 0 && <li className="pk-kanban-shopping-none">{col.empty}</li>}
              </ul>
            </section>
          );
        })}
      </div>
    </div>
  );
}

export const kanbanWidget = defineWidget<Record<string, unknown>>({
  kind: "kanban",
  name: "Mini-Kanban",
  description: "Drei Spalten: Offen, Dran, Fertig. Karten mit einem Klick weiterschieben.",
  category: "work",
  icon: Columns3,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "kanban board karten spalten offen dran fertig aufgaben projekt planen workflow trello scrum",
  cardWidth: 470,
  Tile: KanbanTile,
  Card: KanbanCardView,
});

// ===========================================================================
// Einkaufsliste
// ===========================================================================

interface ShopItem {
  id: string;
  text: string;
  done: boolean;
}
interface ShopData {
  items: ShopItem[];
}

const MAX_ITEMS = 80;
const SHOP_START: ShopData = { items: [] };
const SHOP_SAMPLE: ShopData = {
  items: [
    { id: "s1", text: "Milch", done: false },
    { id: "s2", text: "Brot", done: false },
    { id: "s3", text: "Äpfel", done: false },
    { id: "s4", text: "Kaffee", done: true },
    { id: "s5", text: "Eier", done: true },
  ],
};
const SUGGESTIONS: readonly string[] = ["Milch", "Brot", "Eier", "Butter", "Obst", "Gemüse", "Kaffee", "Nudeln"];

function itemsOf(data: ShopData): ShopItem[] {
  if (!data || !Array.isArray(data.items)) return [];
  return data.items.filter((item): item is ShopItem => Boolean(item) && typeof item.id === "string" && typeof item.text === "string" && typeof item.done === "boolean");
}

function ShoppingTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useWidgetData<ShopData>(widget.id, preview ? SHOP_SAMPLE : SHOP_START, !preview);
  const items = itemsOf(data);
  const open = items.filter((item) => !item.done);
  const first = open[0];
  const done = items.length - open.length;
  const allDone = items.length > 0 && open.length === 0;
  if (size === "s") {
    return (
      <TileBox className="pk-kanban-shopping-stile">
        <span className="pk-kanban-shopping-badge">
          {allDone ? <Check size="1.3em" strokeWidth={3} /> : <ShoppingCart size="1.3em" strokeWidth={2.2} />}
          {open.length > 0 && <i>{open.length}</i>}
        </span>
      </TileBox>
    );
  }
  return (
    <TileBox className="pk-kanban-shopping-stile">
      <Ring value={items.length ? done / items.length : 0} color="#4ade80" size={2.9} width={3.2}>
        {allDone ? <Check size="1.1em" strokeWidth={3} /> : <ShoppingCart size="1.1em" strokeWidth={2.3} />}
      </Ring>
      <span className="nova-w-stack">
        <b className="nova-w-mid">{first ? first.text : allDone ? "Alles besorgt" : "Liste leer"}</b>
        <span className="nova-w-small">{first ? (open.length > 1 ? `+ ${open.length - 1} weitere` : "noch offen") : allDone ? `${done} abgehakt` : "Einkaufsliste"}</span>
      </span>
    </TileBox>
  );
}

function ShoppingCardView({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useWidgetData<ShopData>(widget.id, preview ? SHOP_SAMPLE : SHOP_START, !preview);
  const items = itemsOf(data);
  const [text, setText] = useState("");
  const [armed, press] = useArmed();
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => () => keyboard(false), [keyboard]);
  const change = (next: (list: ShopItem[]) => ShopItem[]) => setData((now) => ({ items: next(itemsOf(now)) }));
  const addText = (value: string) => {
    const title = value.trim().slice(0, 60);
    if (!title) return false;
    change((list) => {
      if (list.length >= MAX_ITEMS) return list;
      const same = list.find((item) => item.text.toLowerCase() === title.toLowerCase());
      // Already there: it is just wanted again.
      if (same) return list.map((item) => (item.id === same.id ? { ...item, done: false } : item));
      return [{ id: newId(), text: title, done: false }, ...list];
    });
    return true;
  };
  const add = () => {
    if (addText(text)) setText("");
  };
  const open = items.filter((item) => !item.done);
  const done = items.filter((item) => item.done);
  const shown = [...open, ...done];
  const fraction = items.length ? done.length / items.length : 0;
  const suggestions = SUGGESTIONS.filter((word) => !items.some((item) => item.text.toLowerCase() === word.toLowerCase() && !item.done)).slice(0, 6);
  return (
    <div className="nova-w-card pk-kanban-shopping-scard">
      <CardHead icon={ShoppingCart} title="Einkaufsliste">
        <span className="pk-kanban-shopping-sum">{items.length === 0 ? "leer" : open.length === 0 ? "alles besorgt" : `${open.length} offen`}</span>
      </CardHead>
      <form
        className="nova-w-add"
        onSubmit={(event) => {
          event.preventDefault();
          add();
          field.current?.focus();
        }}
      >
        <input ref={field} value={text} maxLength={60} placeholder="Was fehlt?" onPointerDown={() => keyboard(true)} onFocus={() => keyboard(true)} onChange={(event) => setText(event.target.value)} />
        <button type="submit" aria-label="Hinzufügen" disabled={!text.trim()}>
          <Plus size={15} />
        </button>
      </form>
      {items.length > 0 && (
        <div className="pk-kanban-shopping-bar" role="progressbar" aria-valuemin={0} aria-valuemax={items.length} aria-valuenow={done.length} aria-label="Abgehakt">
          <i style={{ width: `${Math.round(fraction * 100)}%` }} />
        </div>
      )}
      {shown.length === 0 ? (
        <div className="pk-kanban-shopping-empty">
          <p className="nova-w-empty">Noch nichts auf der Liste. Schreib es oben auf oder tipp auf einen Vorschlag.</p>
          <div className="pk-kanban-shopping-chips">
            {suggestions.map((word) => (
              <button key={word} type="button" onClick={() => addText(word)}>
                <Plus size={11} /> {word}
              </button>
            ))}
          </div>
        </div>
      ) : (
        <ul className="pk-kanban-shopping-list">
          {shown.map((item) => (
            <li key={item.id} data-done={item.done || undefined}>
              <button type="button" className="nova-w-check" aria-pressed={item.done} aria-label={item.done ? `${item.text} wieder offen` : `${item.text} abgehakt`} onClick={() => change((list) => list.map((x) => (x.id === item.id ? { ...x, done: !x.done } : x)))}>
                <Check size={13} strokeWidth={3.2} />
              </button>
              <span className="pk-kanban-shopping-text">{item.text}</span>
              <button type="button" className="nova-w-x nova-w-x-row pk-kanban-shopping-del" aria-label={`${item.text} löschen`} onClick={() => change((list) => list.filter((x) => x.id !== item.id))}>
                <Trash2 size={11} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {done.length > 0 && (
        <button type="button" className="pk-kanban-shopping-sweep" data-armed={armed || undefined} onClick={() => press(() => change((list) => list.filter((item) => !item.done)))}>
          <Trash2 size={13} />
          {armed ? `Sicher? ${done.length} ${done.length === 1 ? "Eintrag" : "Einträge"} entfernen` : `Erledigtes leeren (${done.length})`}
        </button>
      )}
    </div>
  );
}

export const shoppingWidget = defineWidget<Record<string, unknown>>({
  kind: "shopping",
  name: "Einkaufsliste",
  description: "Aufschreiben, im Laden abhaken, Erledigtes mit einem Klick leeren.",
  category: "work",
  icon: ShoppingCart,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "einkauf einkaufen einkaufszettel liste supermarkt abhaken besorgen shopping lebensmittel zettel",
  cardWidth: 310,
  Tile: ShoppingTile,
  Card: ShoppingCardView,
});
