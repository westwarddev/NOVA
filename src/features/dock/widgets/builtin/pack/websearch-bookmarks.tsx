import { Bookmark, Pencil, Plus, Search, X } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { Btn, CardHead, Chips, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./websearch-bookmarks.css";

// Websuche (a search field that opens the search in the browser) and Lesezeichen (own links as
// tiles). Both only call open_url, and only outside a picture (`preview`).

function openUrl(url: string, preview: boolean) {
  if (!preview && isDesktop()) void callNative("open_url", { url }).catch(() => {});
}

// ---------------------------------------------------------------------------
// Websuche
// ---------------------------------------------------------------------------

const ENGINES: readonly { value: string; label: string; url: string }[] = [
  { value: "google", label: "Google", url: "https://www.google.com/search?q=" },
  { value: "ddg", label: "DuckDuckGo", url: "https://duckduckgo.com/?q=" },
  { value: "bing", label: "Bing", url: "https://www.bing.com/search?q=" },
  { value: "ecosia", label: "Ecosia", url: "https://www.ecosia.org/search?q=" },
  { value: "brave", label: "Brave", url: "https://search.brave.com/search?q=" },
  { value: "startpage", label: "Startpage", url: "https://www.startpage.com/do/search?q=" },
  { value: "youtube", label: "YouTube", url: "https://www.youtube.com/results?search_query=" },
  { value: "wikipedia", label: "Wikipedia", url: "https://de.wikipedia.org/w/index.php?search=" },
];

interface SearchConfig {
  engine: string;
  recent: string[];
}

const MAX_RECENT = 6;
const SAMPLE_RECENT = ["Wetter morgen", "tauri 2 dokumentation", "beste Tastatur 2026"];

function engineOf(id: unknown) {
  return ENGINES.find((e) => e.value === id) ?? ENGINES[0]!;
}

function recentOf(config: SearchConfig): string[] {
  return Array.isArray(config.recent) ? config.recent.filter((r): r is string => typeof r === "string").slice(0, MAX_RECENT) : [];
}

/** What a typed line opens: a web address as it is, anything else as a search. */
function searchTarget(text: string, engineUrl: string): string {
  const query = text.trim();
  if (/^https?:\/\/\S+$/i.test(query)) return query;
  if (/^(www\.)?[a-z0-9-]+(\.[a-z0-9-]+)*\.[a-z]{2,}(\/\S*)?$/i.test(query)) return `https://${query}`;
  return engineUrl + encodeURIComponent(query);
}

function SearchTile({ config, size }: DockWidgetProps<SearchConfig>) {
  const engine = engineOf(config.engine);
  return (
    <TileBox>
      {size === "s" ? (
        <Search size="1.5em" strokeWidth={2.2} />
      ) : (
        <span className="pk-websearch-bookmarks-fake">
          <Search size="1.1em" strokeWidth={2.4} />
          <span>{size === "l" ? `Suchen mit ${engine.label} …` : "Suchen …"}</span>
        </span>
      )}
    </TileBox>
  );
}

function SearchCard({ config, setConfig, preview, keyboard, closeCard }: DockWidgetProps<SearchConfig>) {
  const engine = engineOf(config.engine);
  const recent = preview ? SAMPLE_RECENT : recentOf(config);
  const [text, setText] = useState("");
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!preview) field.current?.focus();
    return () => keyboard(false);
  }, [keyboard, preview]);

  const go = (value: string) => {
    const query = value.trim();
    if (!query) return;
    openUrl(searchTarget(query, engine.url), preview);
    if (!preview) setConfig({ recent: [query, ...recentOf(config).filter((r) => r !== query)].slice(0, MAX_RECENT) });
    setText("");
    closeCard();
  };

  return (
    <div className="nova-w-card pk-websearch-bookmarks-card" onPointerDown={() => keyboard(true)}>
      <CardHead icon={Search} title="Websuche" />
      <form
        className="pk-websearch-bookmarks-bar"
        onSubmit={(event) => {
          event.preventDefault();
          go(text);
        }}
      >
        <Search size={15} aria-hidden />
        <input ref={field} value={text} maxLength={300} placeholder={`Mit ${engine.label} suchen …`} aria-label="Suchbegriff" spellCheck={false} onFocus={() => keyboard(true)} onChange={(event) => setText(event.target.value)} />
        <button type="submit" className="pk-websearch-bookmarks-go" aria-label="Suchen" disabled={!text.trim()}>
          <Search size={14} strokeWidth={2.6} />
        </button>
      </form>
      <Chips label="Suchmaschine" value={engine.value} options={ENGINES} onChange={(value) => setConfig({ engine: value })} />
      {recent.length > 0 && (
        <>
          <p className="pk-websearch-bookmarks-label">Zuletzt gesucht</p>
          <div className="pk-websearch-bookmarks-recent">
            {recent.map((entry) => (
              <button key={entry} type="button" title={entry} onClick={() => go(entry)}>
                {entry}
              </button>
            ))}
          </div>
        </>
      )}
      {recent.length > 0 && !preview && (
        <p className="nova-w-foot">
          <button type="button" className="nova-w-link" onClick={() => setConfig({ recent: [] })}>
            Verlauf leeren
          </button>
        </p>
      )}
      <p className="nova-w-foot">Eine Adresse wie nova.app öffnet direkt die Seite.</p>
    </div>
  );
}

export const websearchWidget = defineWidget<SearchConfig>({
  kind: "websearch",
  name: "Websuche",
  description: "Ein Suchfeld im Dock: tippen, Enter, und die Suche öffnet sich im Browser – mit der Suchmaschine deiner Wahl.",
  category: "work",
  icon: Search,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: { engine: "google", recent: [] },
  keywords: "suche suchen google duckduckgo bing ecosia brave startpage youtube wikipedia browser internet web recherche finden suchmaschine",
  cardWidth: 330,
  Tile: SearchTile,
  Card: SearchCard,
});

// ---------------------------------------------------------------------------
// Lesezeichen
// ---------------------------------------------------------------------------

interface Mark {
  id: string;
  title: string;
  url: string;
}
interface MarksConfig {
  items: Mark[];
}

const MAX_MARKS = 24;
const SAMPLE_MARKS: readonly Mark[] = [
  { id: "s1", title: "GitHub", url: "https://github.com" },
  { id: "s2", title: "YouTube", url: "https://www.youtube.com" },
  { id: "s3", title: "Wikipedia", url: "https://de.wikipedia.org" },
  { id: "s4", title: "Reddit", url: "https://www.reddit.com" },
  { id: "s5", title: "Maps", url: "https://maps.google.com" },
  { id: "s6", title: "Mail", url: "https://mail.google.com" },
];

function marksOf(config: MarksConfig, preview: boolean): readonly Mark[] {
  if (preview) return SAMPLE_MARKS;
  if (!Array.isArray(config.items)) return [];
  return config.items.filter((m): m is Mark => typeof m === "object" && m !== null && typeof m.id === "string" && typeof m.url === "string" && typeof m.title === "string");
}

/** A typed address as an http(s) link, or null when it is none. */
function normalizeLink(text: string): string | null {
  const raw = text.trim();
  if (!raw || /\s/.test(raw)) return null;
  try {
    const url = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(raw) ? raw : `https://${raw}`);
    if (url.protocol !== "https:" && url.protocol !== "http:") return null;
    if (!url.hostname.includes(".")) return null;
    return url.toString();
  } catch {
    return null;
  }
}

function hostOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}

function hueOf(text: string): number {
  let hash = 0;
  for (const ch of text) hash = (hash * 31 + ch.codePointAt(0)!) % 360;
  return hash;
}

function letterOf(mark: Mark): string {
  return (mark.title.trim() || hostOf(mark.url)).charAt(0).toUpperCase() || "?";
}

function MarksTile({ config, size, preview }: DockWidgetProps<MarksConfig>) {
  const items = marksOf(config, preview);
  const shown = items.slice(0, size === "l" ? 5 : 3);
  return (
    <TileBox>
      {size === "s" || shown.length === 0 ? (
        <Bookmark size="1.5em" strokeWidth={2.2} />
      ) : (
        <span className="pk-websearch-bookmarks-minis">
          {shown.map((mark) => (
            <span key={mark.id} className="pk-websearch-bookmarks-mini" style={{ "--h": hueOf(hostOf(mark.url)) } as CSSProperties}>
              {letterOf(mark)}
            </span>
          ))}
        </span>
      )}
    </TileBox>
  );
}

function MarksCard({ config, setConfig, preview, keyboard, closeCard }: DockWidgetProps<MarksConfig>) {
  const items = marksOf(config, preview);
  const [editing, setEditing] = useState(false);
  const [adding, setAdding] = useState(false);
  const [title, setTitle] = useState("");
  const [link, setLink] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => () => keyboard(false), [keyboard]);

  const add = () => {
    const url = normalizeLink(link);
    if (!url) return setError("Das ist keine gültige Webadresse.");
    if (items.length >= MAX_MARKS) return setError(`Mehr als ${MAX_MARKS} Lesezeichen gehen nicht.`);
    const name = title.trim() || hostOf(url);
    if (!preview) setConfig({ items: [...items, { id: `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`, title: name.slice(0, 40), url }] });
    setTitle("");
    setLink("");
    setError(null);
    setAdding(false);
    keyboard(false);
  };
  const remove = (id: string) => {
    if (!preview) setConfig({ items: items.filter((m) => m.id !== id) });
  };

  return (
    <div className="nova-w-card pk-websearch-bookmarks-card" onPointerDown={() => adding && keyboard(true)}>
      <CardHead icon={Bookmark} title="Lesezeichen">
        {items.length > 0 && (
          <button type="button" className="nova-w-icon-btn" aria-label={editing ? "Fertig" : "Bearbeiten"} title={editing ? "Fertig" : "Bearbeiten"} onClick={() => setEditing(!editing)}>
            {editing ? <X size={13} /> : <Pencil size={12} />}
          </button>
        )}
      </CardHead>
      {items.length === 0 && !adding && <p className="nova-w-empty">Noch keine Lesezeichen. Leg deine liebsten Seiten als Kacheln ab und öffne sie mit einem Klick.</p>}
      {items.length > 0 && (
        <div className="pk-websearch-bookmarks-grid">
          {items.map((mark) => (
            <div key={mark.id} className="pk-websearch-bookmarks-item">
              <button
                type="button"
                className="pk-websearch-bookmarks-open"
                title={`${mark.title} – ${hostOf(mark.url)}`}
                onClick={() => {
                  if (editing) return;
                  openUrl(mark.url, preview);
                  closeCard();
                }}
              >
                <span className="pk-websearch-bookmarks-letter" style={{ "--h": hueOf(hostOf(mark.url)) } as CSSProperties}>
                  {letterOf(mark)}
                </span>
                <b>{mark.title}</b>
              </button>
              {editing && (
                <button type="button" className="pk-websearch-bookmarks-del" aria-label={`${mark.title} entfernen`} onClick={() => remove(mark.id)}>
                  <X size={11} strokeWidth={3} />
                </button>
              )}
            </div>
          ))}
        </div>
      )}
      {adding ? (
        <form
          className="pk-websearch-bookmarks-form"
          onSubmit={(event) => {
            event.preventDefault();
            add();
          }}
        >
          <input value={link} maxLength={500} placeholder="Adresse, z. B. github.com" aria-label="Adresse" spellCheck={false} autoFocus onFocus={() => keyboard(true)} onChange={(event) => setLink(event.target.value)} />
          <input value={title} maxLength={40} placeholder="Name (optional)" aria-label="Name" onFocus={() => keyboard(true)} onChange={(event) => setTitle(event.target.value)} />
          {error && <p className="pk-websearch-bookmarks-error">{error}</p>}
          <div className="nova-w-row">
            <Btn tone="primary" onClick={add} disabled={!link.trim()}>
              Hinzufügen
            </Btn>
            <Btn
              tone="ghost"
              onClick={() => {
                setAdding(false);
                setError(null);
                keyboard(false);
              }}
            >
              Abbrechen
            </Btn>
          </div>
        </form>
      ) : (
        <Btn wide onClick={() => setAdding(true)} disabled={items.length >= MAX_MARKS}>
          <Plus size={14} /> Lesezeichen hinzufügen
        </Btn>
      )}
    </div>
  );
}

export const bookmarksWidget = defineWidget<MarksConfig>({
  kind: "bookmarks",
  name: "Lesezeichen",
  description: "Deine liebsten Webseiten als Kacheln im Dock – ein Klick öffnet sie im Browser.",
  category: "work",
  icon: Bookmark,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { items: [] },
  keywords: "lesezeichen bookmarks favoriten links webseiten seiten schnellzugriff url adresse browser favorit",
  cardWidth: 310,
  Tile: MarksTile,
  Card: MarksCard,
});
