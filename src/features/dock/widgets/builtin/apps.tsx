import { useQuery } from "@tanstack/react-query";
import { Asterisk, ExternalLink, Gamepad2, Hash, MessageCircle, MessagesSquare, Play, Plus, Send, ShoppingBag, Store, Users, X, Zap } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode } from "react";
import { GaugeIcon } from "@/components/icons";
import { callNative, isDesktop } from "@/lib/native";
import { Btn, CardHead, Chips, Ring, TileBox } from "../kit";
import { useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./apps.css";

// Widgets that talk to apps on this PC: Claude Code's usage, WhatsApp chats, the Steam library,
// Discord. Rust does the talking (dock/claude_usage.rs, dock/steam.rs); a picture (`preview`)
// shows sample data and calls nothing.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const de = (value: number, digits = 0) => value.toLocaleString("de-DE", { maximumFractionDigits: digits, minimumFractionDigits: 0 });

/** "950", "12k", "1,2M", "105M", "1,4Mrd": a number of tokens for a tile. */
export function shortTokens(count: number): string {
  const value = Math.max(0, Number.isFinite(count) ? count : 0);
  if (value < 999.5) return String(Math.round(value));
  for (const [size, unit] of [
    [1e3, "k"],
    [1e6, "M"],
    [1e9, "Mrd"],
  ] as const) {
    const scaled = value / size;
    if (scaled < 9.95) return `${de(scaled, 1)}${unit}`;
    if (scaled < 999.5 || unit === "Mrd") return `${de(Math.round(scaled))}${unit}`;
  }
  return String(Math.round(value));
}

/** "12.400", "450 Tsd.", "104,9 Mio.", "1,24 Mrd.": a number of tokens in a card. */
export function longTokens(count: number): string {
  const value = Math.max(0, Number.isFinite(count) ? count : 0);
  if (value < 100_000) return de(Math.round(value));
  if (value < 1e6) return `${de(value / 1e3)} Tsd.`;
  if (value < 1e9) return `${de(value / 1e6, value < 1e7 ? 2 : 1)} Mio.`;
  return `${de(value / 1e9, 2)} Mrd.`;
}

/** "2:13" (hours:minutes, rounded up: a minute left is "0:01"). */
export function hoursMinutes(ms: number): string {
  const minutes = Math.max(0, Math.ceil(ms / MINUTE));
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
}

/** "2 Std. 13 Min.", "47 Min.", "unter 1 Min.". */
export function spanWords(ms: number): string {
  const minutes = Math.max(0, Math.ceil(ms / MINUTE));
  if (minutes < 1) return "unter 1 Min.";
  const hours = Math.floor(minutes / 60);
  if (hours === 0) return `${minutes} Min.`;
  return minutes % 60 ? `${hours} Std. ${minutes % 60} Min.` : `${hours} Std.`;
}

const clock = (at: number) => new Date(at).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });

/** The local midnights of the last `count` days, oldest first (today last). */
export function dayStarts(now: number, count = 7): number[] {
  const today = new Date(now);
  return Array.from({ length: count }, (_, i) => new Date(today.getFullYear(), today.getMonth(), today.getDate() - (count - 1 - i)).getTime());
}

/** A button inside a tile: it doesn't open the card. In a picture (inside the drawer's own button) only its look. */
function TileButton({ preview, label, onClick, className, style, children }: { preview: boolean; label: string; onClick: () => void; className?: string; style?: CSSProperties; children: ReactNode }) {
  if (preview) {
    return (
      <span className={className} style={style}>
        {children}
      </span>
    );
  }
  return (
    <button
      type="button"
      className={className}
      style={style}
      aria-label={label}
      title={label}
      onClick={(event: MouseEvent) => {
        event.stopPropagation();
        onClick();
      }}
    >
      {children}
    </button>
  );
}

/** Opens a Start-menu app by its exact name (not from a picture). */
function openApp(name: string, preview: boolean): Promise<boolean> {
  if (preview || !isDesktop()) return Promise.resolve(false);
  return callNative("dock_app_open", { name }).then(
    () => true,
    () => false,
  );
}

interface AppHit {
  name: string;
  icon: string | null;
}

/** Whether these Start-menu apps are installed, with their icons. */
function useApps(names: readonly string[], enabled: boolean) {
  return useQuery({
    queryKey: ["dock", "app-lookup", names.join("|")],
    queryFn: () => callNative<(AppHit | null)[]>("dock_app_lookup", { names }),
    enabled: enabled && isDesktop(),
    staleTime: 10 * MINUTE,
    refetchInterval: 10 * MINUTE,
    retry: false,
  });
}

const initials = (name: string) =>
  name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((part) => [...part][0]!.toUpperCase())
    .join("") || "?";
const hueOf = (name: string) => [...name].reduce((h, ch) => (h * 31 + ch.charCodeAt(0)) % 360, 17);

// ===========================================================================
// Claude-Nutzung: Claude Code's own logs, counted in Claude's 5-hour windows
// ===========================================================================

const CLAUDE = "#d97757";
const WINDOW = 5 * HOUR;

export interface ModelUse {
  model: string;
  tokens: number;
  output: number;
  messages: number;
}
export interface UsageWindow {
  start: number;
  end: number;
  tokens: { input: number; output: number; cacheWrite: number; cacheRead: number };
  total: number;
  messages: number;
  models: ModelUse[];
  projected: number;
}
export interface ClaudeUsage {
  found: boolean;
  catchingUp: boolean;
  now: number;
  window: UsageWindow | null;
  lastEnd: number | null;
  lastAt: number | null;
  burnPerMinute: number;
  peakWindow: number;
  days: { start: number; total: number; models: ModelUse[] }[];
  projects: { name: string; total: number; messages: number }[];
}

const MODEL_COLORS: Record<string, string> = { Opus: CLAUDE, Sonnet: "#7aa2f7", Haiku: "#5eead4", Fable: "#c4a7ff", Mythos: "#fbbf24" };
export const modelColor = (model: string) => MODEL_COLORS[model] ?? "#94a3b8";

/** A believable week for the gallery: a window running for a bit over two hours. */
export function sampleUsage(now: number): ClaudeUsage {
  const start = now - (now % HOUR) - 2 * HOUR;
  const model = (name: string, tokens: number, messages: number): ModelUse => ({ model: name, tokens, output: Math.round(tokens * 0.012), messages });
  const week = [38, 0, 61, 92, 44, 117, 68];
  const days = dayStarts(now).map((day, i) => {
    const total = week[i]! * 1e6;
    const models = total ? [model("Opus", total * 0.74, Math.round(total / 4e5)), model("Sonnet", total * 0.21, Math.round(total / 9e5)), model("Haiku", total * 0.05, Math.round(total / 3e6))] : [];
    return { start: day, total, models };
  });
  const models = [model("Opus", 36.1e6, 96), model("Sonnet", 10.4e6, 41), model("Haiku", 1.7e6, 12)];
  const total = models.reduce((sum, m) => sum + m.tokens, 0);
  return {
    found: true,
    catchingUp: false,
    now,
    window: { start, end: start + WINDOW, tokens: { input: 0.04e6, output: 0.58e6, cacheWrite: 2.9e6, cacheRead: total - 3.52e6 }, total, messages: 149, models, projected: total + 310_000 * ((start + WINDOW - now) / MINUTE) },
    lastEnd: null,
    lastAt: now - 4 * MINUTE,
    burnPerMinute: 310_000,
    peakWindow: 96e6,
    days,
    projects: [
      { name: "NOVA", total: 212e6, messages: 640 },
      { name: "Website", total: 96e6, messages: 288 },
      { name: "Notizen", total: 41e6, messages: 130 },
      { name: "Skripte", total: 23e6, messages: 61 },
    ],
  };
}

/** The usage (a picture: the sample), again every minute, every 20 s while the card is open,
 * at once again while the first reading of big logs is still going on. */
function useClaudeUsage(preview: boolean, open: boolean): ClaudeUsage | undefined {
  const query = useQuery({
    queryKey: ["dock", "claude-usage"],
    queryFn: () => callNative<ClaudeUsage>("dock_claude_usage", { dayStarts: dayStarts(Date.now()) }),
    enabled: !preview && isDesktop(),
    refetchInterval: (q) => (q.state.data?.catchingUp ? 1500 : open ? 20_000 : 60_000),
    retry: false,
  });
  return preview ? sampleUsage(Date.now()) : query.data;
}

/** The window still running at `now` (the data may be a minute old). */
const runningWindow = (usage: ClaudeUsage | undefined, now: number) => (usage?.window && usage.window.end > now ? usage.window : null);

function ClaudeTile({ preview, size }: DockWidgetProps) {
  const usage = useClaudeUsage(preview, false);
  const now = useNow(30_000);
  const current = runningWindow(usage, now);
  const elapsed = current ? (now - current.start) / WINDOW : 0;
  return (
    <TileBox className="nova-w-claude" tone={current ? undefined : "idle"}>
      <Ring value={elapsed} color={CLAUDE} size={size === "s" ? 3.05 : 2.9} width={3.2}>
        {current ? (
          <b className="nova-w-num nova-w-claude-num" data-long={shortTokens(current.total).length > 4 || undefined}>
            {shortTokens(current.total)}
          </b>
        ) : <Asterisk size="1.35em" strokeWidth={2.6} className="nova-w-claude-spark" />}
      </Ring>
      {size === "m" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{current ? hoursMinutes(current.end - now) : "Bereit"}</b>
          <span className="nova-w-small">{current ? "bis Reset" : "kein Fenster"}</span>
        </span>
      )}
      {size === "l" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{current ? `Reset in ${hoursMinutes(current.end - now)}` : "Kein Fenster offen"}</b>
          <span className="nova-w-small">{current ? `${shortTokens(current.total)} Tokens · ${current.messages} Nachr.` : usage?.found === false ? "Claude Code fehlt" : "startet mit der nächsten"}</span>
        </span>
      )}
    </TileBox>
  );
}

const TOKEN_PARTS = [
  { key: "output", label: "Ausgabe", color: CLAUDE },
  { key: "input", label: "Eingabe", color: "#fbbf24" },
  { key: "cacheWrite", label: "Cache neu", color: "#7aa2f7" },
  { key: "cacheRead", label: "Cache gelesen", color: "rgb(255 255 255 / 0.3)" },
] as const;

const WEEKDAYS = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"];
type ClaudeTab = "window" | "today" | "week" | "projects";

function ModelBars({ models }: { models: readonly ModelUse[] }) {
  const top = Math.max(1, ...models.map((m) => m.tokens));
  return (
    <ul className="nova-w-claude-bars">
      {models.map((m) => (
        <li key={m.model} style={{ "--c": modelColor(m.model) } as CSSProperties}>
          <span className="nova-w-claude-bar-name">
            <i aria-hidden />
            {m.model}
          </span>
          <span className="nova-w-claude-bar">
            <span style={{ width: `${Math.max(2, (m.tokens / top) * 100)}%` }} />
          </span>
          <b>{shortTokens(m.tokens)}</b>
          <small>{m.messages}×</small>
        </li>
      ))}
    </ul>
  );
}

function ClaudeCard({ preview }: DockWidgetProps) {
  const usage = useClaudeUsage(preview, true);
  const now = useNow(15_000);
  const current = runningWindow(usage, now);
  const [picked, setTab] = useState<ClaudeTab | null>(null);
  // The window's details while one runs, else today.
  const tab: ClaudeTab = picked === "window" && !current ? "today" : (picked ?? (current ? "window" : "today"));
  const head = (
    <CardHead icon={GaugeIcon} title="Claude-Nutzung">
      {usage?.catchingUp && <span className="nova-w-claude-reading" title="Ich lese noch Claude Codes Protokolle …" aria-label="liest Protokolle" />}
      <button type="button" className="nova-w-link nova-w-apps-link" onClick={() => void openApp("Claude", preview)}>
        Claude öffnen <ExternalLink size={11} />
      </button>
    </CardHead>
  );
  if (!usage) {
    return (
      <div className="nova-w-card nova-w-claude-card">
        {head}
        <p className="nova-w-empty">Ich lese Claude Codes Protokolle …</p>
      </div>
    );
  }
  if (!usage.found) {
    return (
      <div className="nova-w-card nova-w-claude-card">
        {head}
        <p className="nova-w-empty">Claude Code wurde auf diesem PC noch nicht benutzt. Sobald du es nutzt, siehst du hier dein 5-Stunden-Fenster, deine Modelle und Projekte.</p>
      </div>
    );
  }
  const today = usage.days.at(-1);
  const weekModels = new Map<string, ModelUse>();
  for (const day of usage.days)
    for (const m of day.models) {
      const sum = weekModels.get(m.model) ?? { model: m.model, tokens: 0, output: 0, messages: 0 };
      weekModels.set(m.model, { ...sum, tokens: sum.tokens + m.tokens, output: sum.output + m.output, messages: sum.messages + m.messages });
    }
  const week = [...weekModels.values()].sort((a, b) => b.tokens - a.tokens);
  const peakDay = Math.max(1, ...usage.days.map((d) => d.total));
  const topProject = Math.max(1, ...usage.projects.map((p) => p.total));
  const partsTotal = current ? TOKEN_PARTS.reduce((sum, p) => sum + current.tokens[p.key], 0) || 1 : 1;
  return (
    <div className="nova-w-card nova-w-claude-card">
      {head}
      <div className="nova-w-claude-hero">
        <Ring value={current ? (now - current.start) / WINDOW : 0} color={CLAUDE} size={7.4} width={2.6} className="nova-w-claude-ring">
          <span className="nova-w-stack nova-w-center-text">
            <b className="nova-w-claude-hero-num">{current ? shortTokens(current.total) : "–"}</b>
            <span className="nova-w-small">{current ? "Tokens" : "frei"}</span>
          </span>
        </Ring>
        <div className="nova-w-claude-facts">
          <span className="nova-w-claude-label">5-Stunden-Fenster</span>
          {current ? (
            <>
              <b className="nova-w-claude-reset">Reset in {hoursMinutes(current.end - now)}</b>
              <span className="nova-w-claude-line">
                um {clock(current.end)} · seit {clock(current.start)} · {current.messages} Nachr.
              </span>
              <span className="nova-w-claude-pace" title="Tokens pro Minute in der letzten halben Stunde">
                <Zap size={12} /> {usage.burnPerMinute > 0 ? `${shortTokens(usage.burnPerMinute)}/Min.` : "gerade Pause"}
              </span>
              {usage.burnPerMinute > 0 && <span className="nova-w-claude-line">bei dem Tempo ≈ {longTokens(current.projected)} bis zum Reset</span>}
            </>
          ) : (
            <>
              <b className="nova-w-claude-reset">Kein Fenster offen</b>
              <span className="nova-w-claude-line">Deine nächste Nachricht startet ein neues{usage.lastEnd ? ` – das letzte endete um ${clock(usage.lastEnd)}` : ""}.</span>
            </>
          )}
        </div>
      </div>
      <Chips
        label="Ansicht"
        value={tab}
        options={[
          ...(current ? [{ value: "window" as const, label: "Fenster" }] : []),
          { value: "today", label: "Heute" },
          { value: "week", label: "7 Tage" },
          { value: "projects", label: "Projekte" },
        ]}
        onChange={setTab}
      />
      <div className="nova-w-claude-panel">
        {tab === "window" && current && (
          <>
            <ModelBars models={current.models} />
            <div className="nova-w-claude-split">
              <div className="nova-w-claude-split-bar" aria-hidden>
                {TOKEN_PARTS.map((p) => (current.tokens[p.key] > 0 ? <span key={p.key} style={{ flexGrow: current.tokens[p.key], background: p.color }} /> : null))}
              </div>
              <div className="nova-w-claude-legend">
                {TOKEN_PARTS.map((p) => (
                  <span key={p.key} title={`${p.label}: ${longTokens(current.tokens[p.key])}`}>
                    <i style={{ background: p.color }} />
                    {p.label} {de((current.tokens[p.key] / partsTotal) * 100, current.tokens[p.key] / partsTotal < 0.1 ? 1 : 0)} %
                  </span>
                ))}
              </div>
            </div>
          </>
        )}
        {tab === "today" &&
          (today && today.models.length ? (
            <>
              <ModelBars models={today.models} />
              <span className="nova-w-claude-line">
                Heute {longTokens(today.total)} Tokens in {today.models.reduce((s, m) => s + m.messages, 0)} Antworten
              </span>
            </>
          ) : (
            <p className="nova-w-empty">Heute noch nichts – Claude wartet.</p>
          ))}
        {tab === "week" && (
          <>
            <div className="nova-w-claude-week" role="img" aria-label="Tokens der letzten sieben Tage">
              {usage.days.map((day, i) => (
                <span key={day.start} className="nova-w-claude-day" data-today={i === usage.days.length - 1 || undefined} title={`${new Date(day.start).toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "numeric" })}: ${longTokens(day.total)}`}>
                  <span className="nova-w-claude-box">
                    <span className="nova-w-claude-col" style={{ height: `${Math.max(day.total ? 4 : 0, (day.total / peakDay) * 100)}%` }}>
                      {day.models.map((m) => (
                        <i key={m.model} style={{ flexGrow: m.tokens, background: modelColor(m.model) }} />
                      ))}
                    </span>
                  </span>
                  <small>{WEEKDAYS[new Date(day.start).getDay()]}</small>
                </span>
              ))}
            </div>
            {week.length ? (
              <div className="nova-w-claude-legend nova-w-claude-week-legend">
                {week.map((m) => (
                  <span key={m.model} title={`${m.model}: ${longTokens(m.tokens)} in ${m.messages} Antworten`}>
                    <i style={{ background: modelColor(m.model) }} />
                    {m.model} <b>{shortTokens(m.tokens)}</b>
                  </span>
                ))}
              </div>
            ) : (
              <p className="nova-w-empty">Diese Woche noch nichts.</p>
            )}
            {usage.peakWindow > 0 && <span className="nova-w-claude-line">Größtes 5-Stunden-Fenster der Woche: {longTokens(usage.peakWindow)}</span>}
          </>
        )}
        {tab === "projects" &&
          (usage.projects.length ? (
            <ul className="nova-w-claude-bars nova-w-claude-projects">
              {usage.projects.map((p, i) => (
                <li key={p.name} style={{ "--c": `hsl(${hueOf(p.name)} 70% 68%)` } as CSSProperties}>
                  <span className="nova-w-claude-bar-name" title={p.name}>
                    <i aria-hidden />
                    {p.name}
                  </span>
                  <span className="nova-w-claude-bar">
                    <span style={{ width: `${Math.max(2, (p.total / topProject) * 100)}%`, opacity: 1 - i * 0.12 }} />
                  </span>
                  <b>{shortTokens(p.total)}</b>
                  <small>{p.messages}×</small>
                </li>
              ))}
            </ul>
          ) : (
            <p className="nova-w-empty">In den letzten sieben Tagen kein Projekt.</p>
          ))}
      </div>
      <p className="nova-w-foot">
        Aus den lokalen Claude-Code-Protokollen; die echten Limits zeigt <code>/usage</code> in Claude Code.
      </p>
    </div>
  );
}

export const claudeWidget = defineWidget<Record<string, unknown>>({
  kind: "claude",
  name: "Claude-Nutzung",
  description: "Dein 5-Stunden-Fenster in Claude Code: Tokens, Reset-Countdown, Modelle und Projekte.",
  category: "apps",
  icon: GaugeIcon,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "claude code ki ai tokens limit nutzung verbrauch reset fenster anthropic opus sonnet",
  cardWidth: 320,
  Tile: ClaudeTile,
  Card: ClaudeCard,
});

// ===========================================================================
// WhatsApp: favourite chats, a click opens the chat in the app
// ===========================================================================

const MOST_CONTACTS = 12;
const QUICK_TEXTS = ["Bin unterwegs!", "Komme 10 Min. später", "Ruf mich kurz an?", "Bin gleich da 🙂"];

export interface Contact {
  id: string;
  name: string;
  /** Digits with the country code, no "+". */
  phone: string;
}
interface WhatsAppData {
  contacts: Contact[];
}

const SAMPLE_CONTACTS: Contact[] = [
  { id: "s1", name: "Mama", phone: "491701234567" },
  { id: "s2", name: "Lena", phone: "491709876543" },
  { id: "s3", name: "Jonas Weber", phone: "491621112223" },
  { id: "s4", name: "Oma Gerda", phone: "4930123456" },
  { id: "s5", name: "Team Fußball", phone: "491515550100" },
];

/** "+49 170 1234567", "0049 170-123 45 67" → "491701234567"; a number without the country code
 * (a leading 0) or of the wrong length gives why not. */
export function normalizePhone(input: string): { phone: string } | { error: string } {
  const compact = input.replace(/\(\s*0\s*\)/g, "").replace(/[\s\-/().]/g, "");
  if (!compact) return { error: "Gib eine Nummer ein." };
  let digits: string;
  if (compact.startsWith("+")) digits = compact.slice(1);
  else if (compact.startsWith("00")) digits = compact.slice(2);
  else if (compact.startsWith("0")) return { error: "Mit Ländervorwahl bitte – z. B. +49 170 1234567." };
  else digits = compact;
  if (!/^\d+$/.test(digits)) return { error: "Nur Ziffern (und am Anfang ein +) bitte." };
  if (digits.startsWith("0") || digits.length < 6 || digits.length > 15) return { error: "Die Nummer hat nicht die richtige Länge." };
  return { phone: digits };
}

/** A favourite's colour, from its name. */
const contactStyle = (contact: Contact) => ({ "--h": hueOf(contact.name) }) as CSSProperties;

function useContacts({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<WhatsAppData>(widget.id, { contacts: [] }, !preview);
  const contacts = Array.isArray(data.contacts) ? data.contacts : [];
  return { contacts: preview && contacts.length === 0 ? SAMPLE_CONTACTS : contacts, setData };
}

function openChat(contact: Contact | null, text: string, preview: boolean): Promise<string | null> {
  if (preview || !isDesktop()) return Promise.resolve(null);
  return callNative("dock_whatsapp_open", { phone: contact?.phone ?? null, text: text.trim() || null }).then(
    () => null,
    (error: unknown) => (error instanceof Error ? error.message : "WhatsApp ließ sich nicht öffnen."),
  );
}

function WhatsAppGlyph() {
  return (
    <span className="nova-w-wa-glyph" aria-hidden>
      <MessageCircle size="1.45em" strokeWidth={2.3} />
    </span>
  );
}

function WhatsAppTile(props: DockWidgetProps) {
  const { size, preview } = props;
  const { contacts } = useContacts(props);
  return (
    <TileBox className="nova-w-wa">
      <WhatsAppGlyph />
      {size === "m" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">WhatsApp</b>
          <span className="nova-w-small">{contacts.length ? contacts.map((c) => c.name.split(" ")[0]).join(", ") : "Favoriten anlegen"}</span>
        </span>
      )}
      {size === "l" &&
        (contacts.length ? (
          <span className="nova-w-wa-faces">
            {contacts.slice(0, 4).map((contact) => (
              <TileButton key={contact.id} preview={preview} label={`Chat mit ${contact.name}`} className="nova-w-wa-face" style={contactStyle(contact)} onClick={() => void openChat(contact, "", preview)}>
                {initials(contact.name)}
              </TileButton>
            ))}
          </span>
        ) : (
          <span className="nova-w-stack">
            <b className="nova-w-mid">WhatsApp</b>
            <span className="nova-w-small">Favoriten anlegen</span>
          </span>
        ))}
    </TileBox>
  );
}

function WhatsAppCard(props: DockWidgetProps) {
  const { preview, keyboard, closeCard } = props;
  const { contacts, setData } = useContacts(props);
  const [text, setText] = useState("");
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState("");
  const [number, setNumber] = useState("");
  const [wrong, setWrong] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  useEffect(() => () => keyboard(false), [keyboard]);
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const adding = editing || contacts.length === 0;
  /** A chat (with the prepared text), or without a contact WhatsApp itself (`withText`: it asks whom to send the text to). */
  const open = (contact: Contact | null, withText = true) => {
    if (preview) return;
    setStatus(contact ? `Öffne den Chat mit ${contact.name} …` : "Öffne WhatsApp …");
    void openChat(contact, withText ? text : "", preview).then((error) => {
      if (error) setStatus(error);
      else {
        setText("");
        closeCard();
      }
    });
  };
  const add = () => {
    const cleanName = name.trim().slice(0, 30);
    if (!cleanName) return;
    const result = normalizePhone(number);
    if ("error" in result) {
      setWrong(result.error);
      return;
    }
    setWrong(null);
    if (!preview) setData((now) => ({ contacts: [...(now.contacts ?? []), { id: `c${Date.now().toString(36)}`, name: cleanName, phone: result.phone }].slice(-MOST_CONTACTS) }));
    setName("");
    setNumber("");
  };
  const remove = (id: string) => {
    if (!preview) setData((now) => ({ contacts: (now.contacts ?? []).filter((c) => c.id !== id) }));
  };
  return (
    <div className="nova-w-card nova-w-wa-card">
      <CardHead icon={MessageCircle} title="WhatsApp">
        {contacts.length > 0 && (
          <button type="button" className="nova-w-link" onClick={() => setEditing((e) => !e)}>
            {editing ? "Fertig" : "Bearbeiten"}
          </button>
        )}
        <button type="button" className="nova-w-link nova-w-apps-link" onClick={() => open(null, false)}>
          Öffnen <ExternalLink size={11} />
        </button>
      </CardHead>
      {!editing && (
        <div className="nova-w-wa-compose">
          <textarea value={text} maxLength={1000} rows={2} placeholder="Nachricht vorbereiten (optional) – dann Kontakt antippen" aria-label="Nachricht" onPointerDown={takeKeys} onFocus={takeKeys} onChange={(event) => setText(event.target.value)} />
          <div className="nova-w-wa-quick">
            {QUICK_TEXTS.map((quick) => (
              <button key={quick} type="button" aria-pressed={text === quick} onClick={() => setText((now) => (now === quick ? "" : quick))}>
                {quick}
              </button>
            ))}
          </div>
        </div>
      )}
      {contacts.length > 0 && (
        <ul className="nova-w-wa-grid" data-editing={editing || undefined}>
          {contacts.map((contact) => (
            <li key={contact.id}>
              <button type="button" className="nova-w-wa-contact" title={editing ? contact.name : `Chat mit ${contact.name} öffnen${text.trim() ? " (Nachricht eingetippt)" : ""}`} onClick={() => (editing ? remove(contact.id) : open(contact))}>
                <span className="nova-w-wa-avatar" style={contactStyle(contact)}>
                  {initials(contact.name)}
                  {editing && (
                    <i className="nova-w-wa-remove" aria-hidden>
                      <X size={10} strokeWidth={3} />
                    </i>
                  )}
                  {!editing && text.trim() && (
                    <i className="nova-w-wa-send" aria-hidden>
                      <Send size={9} strokeWidth={2.6} />
                    </i>
                  )}
                </span>
                <span className="nova-w-wa-name">{contact.name}</span>
              </button>
            </li>
          ))}
          {!editing && contacts.length < MOST_CONTACTS && (
            <li>
              <button type="button" className="nova-w-wa-contact" title="Favorit hinzufügen" onClick={() => setEditing(true)}>
                <span className="nova-w-wa-avatar nova-w-wa-new">
                  <Plus size={16} />
                </span>
                <span className="nova-w-wa-name">Neu</span>
              </button>
            </li>
          )}
        </ul>
      )}
      {contacts.length === 0 && <p className="nova-w-empty">Leg deine wichtigsten Chats als Favoriten an – ein Klick öffnet sie dann direkt in WhatsApp.</p>}
      {adding && (
        <form
          className="nova-w-wa-add"
          onSubmit={(event) => {
            event.preventDefault();
            add();
          }}
        >
          <input value={name} maxLength={30} placeholder="Name" aria-label="Name" onPointerDown={takeKeys} onFocus={takeKeys} onChange={(event) => setName(event.target.value)} />
          <input
            value={number}
            maxLength={24}
            inputMode="tel"
            placeholder="+49 170 1234567"
            aria-label="Telefonnummer"
            aria-invalid={wrong ? true : undefined}
            onPointerDown={takeKeys}
            onFocus={takeKeys}
            onChange={(event) => {
              setNumber(event.target.value);
              setWrong(null);
            }}
          />
          <button type="submit" aria-label="Favorit hinzufügen" disabled={!name.trim() || !number.trim() || contacts.length >= MOST_CONTACTS}>
            <Plus size={15} />
          </button>
        </form>
      )}
      {wrong && adding && <p className="nova-w-foot nova-w-wa-wrong">{wrong}</p>}
      {!editing && text.trim() && (
        <Btn wide onClick={() => open(null)}>
          <Users size={14} /> Empfänger in WhatsApp wählen
        </Btn>
      )}
      <p className="nova-w-foot">{status ?? (editing ? "Antippen entfernt einen Favoriten. Nummern mit Ländervorwahl." : "Öffnet den Chat in der WhatsApp-App – gesendet wird erst, wenn du dort auf Senden drückst.")}</p>
    </div>
  );
}

export const whatsappWidget = defineWidget<Record<string, unknown>>({
  kind: "whatsapp",
  name: "WhatsApp",
  description: "Deine Lieblingschats griffbereit – ein Klick öffnet den Chat, auf Wunsch mit vorbereiteter Nachricht.",
  category: "apps",
  icon: MessageCircle,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "whatsapp chat nachricht messenger kontakt favoriten schreiben familie freunde",
  cardWidth: 300,
  Tile: WhatsAppTile,
  Card: WhatsAppCard,
});

// ===========================================================================
// Steam-Bibliothek: the games played last, a click starts one
// ===========================================================================

export interface SteamGame {
  appid: string;
  name: string;
  size: number;
  /** Unix seconds. */
  lastPlayed: number | null;
  minutes: number | null;
  ready: boolean;
  cover: string | null;
  wide: boolean;
}
interface SteamLibrary {
  found: boolean;
  games: SteamGame[];
  totalSize: number;
}

/** Made-up games for the gallery (their covers drawn, not Steam's). */
export function sampleLibrary(now: number): SteamLibrary {
  const at = (days: number) => Math.round((now - days * DAY) / 1000);
  const game = (appid: string, name: string, days: number | null, minutes: number | null, size: number): SteamGame => ({ appid, name, size: size * 1e9, lastPlayed: days === null ? null : at(days), minutes, ready: true, cover: null, wide: false });
  const games = [
    game("1", "Sternenfahrer", 0.1, 3140, 48),
    game("2", "Nebelwald", 1, 1210, 22),
    game("3", "Pixel-Rennen", 3, 486, 6),
    game("4", "Burgbauer II", 6, 2075, 31),
    game("5", "Tiefsee", 11, 342, 14),
    game("6", "Wüstensturm", 19, 95, 58),
    game("7", "Kleine Farm", 30, 1702, 3),
    game("8", "Gleisbau", 64, 61, 9),
    game("9", "Mondbasis", null, null, 12),
  ];
  return { found: true, games, totalSize: games.reduce((s, g) => s + g.size, 0) };
}

function useSteam(preview: boolean) {
  const query = useQuery({
    queryKey: ["dock", "steam"],
    queryFn: () => callNative<SteamLibrary>("dock_steam_library"),
    enabled: !preview && isDesktop(),
    staleTime: MINUTE,
    refetchInterval: 5 * MINUTE,
    retry: false,
  });
  return preview ? sampleLibrary(Date.now()) : query.data;
}

/** "heute", "gestern", "vor 3 Tagen", "vor 2 Wochen", "vor 4 Monaten", "noch nie". */
export function playedWhen(lastPlayed: number | null, now: number): string {
  if (!lastPlayed) return "noch nie gespielt";
  const today = new Date(now);
  const midnight = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
  const at = lastPlayed * 1000;
  if (at >= midnight) return "heute";
  const days = Math.ceil((midnight - at) / DAY);
  if (days <= 1) return "gestern";
  if (days < 14) return `vor ${days} Tagen`;
  if (days < 60) return `vor ${Math.round(days / 7)} Wochen`;
  if (days < 365) return `vor ${Math.round(days / 30.44)} Monaten`;
  return "vor über einem Jahr";
}

/** "47 Min.", "8 Std. 47 Min.", "52 Std.". */
export function playtime(minutes: number | null): string | null {
  if (minutes === null || minutes <= 0) return null;
  if (minutes < 60) return `${minutes} Min.`;
  const hours = Math.floor(minutes / 60);
  if (hours < 10 && minutes % 60) return `${hours} Std. ${minutes % 60} Min.`;
  return `${de(Math.round(minutes / 60))} Std.`;
}

/** "71,8 GB", "220 MB", "1,2 TB". */
export function diskSize(bytes: number): string {
  if (bytes >= 1e12) return `${de(bytes / 1e12, 1)} TB`;
  if (bytes >= 1e9) return `${de(bytes / 1e9, bytes >= 1e11 ? 0 : 1)} GB`;
  return `${de(Math.max(0, bytes) / 1e6)} MB`;
}

function play(game: SteamGame, preview: boolean): Promise<boolean> {
  if (preview || !isDesktop()) return Promise.resolve(false);
  return callNative("dock_steam_play", { appid: game.appid }).then(
    () => true,
    () => false,
  );
}

function openSteam(page: "library" | "store" | "downloads" | "friends", preview: boolean) {
  if (!preview && isDesktop()) void callNative("dock_steam_open", { page }).catch(() => {});
}

/** A game's cover: Steam's picture, its wide header on a blurred copy of itself, or (none cached,
 * the gallery) drawn from its name. */
function Cover({ game, className }: { game: SteamGame; className?: string }) {
  const longest = Math.max(4, ...game.name.split(/\s+/).map((word) => [...word].length));
  const style = { "--h": hueOf(game.name), "--len": longest } as CSSProperties;
  if (!game.cover) {
    return (
      <span className={["nova-w-steam-cover", "nova-w-steam-drawn", className].filter(Boolean).join(" ")} style={style}>
        <b>{game.name}</b>
      </span>
    );
  }
  return (
    <span className={["nova-w-steam-cover", className].filter(Boolean).join(" ")} data-wide={game.wide || undefined} style={style}>
      {game.wide && <img className="nova-w-steam-blur" src={game.cover} alt="" draggable={false} />}
      <img src={game.cover} alt="" draggable={false} />
    </span>
  );
}

function SteamTile({ preview, size }: DockWidgetProps) {
  const library = useSteam(preview);
  const now = useNow(60 * MINUTE);
  const last = library?.games.find((g) => g.lastPlayed) ?? library?.games[0];
  return (
    <TileBox className="nova-w-steam" tone={last ? undefined : "idle"}>
      {last ? <Cover game={last} className="nova-w-steam-tile-cover" /> : <Gamepad2 size="1.5em" className="nova-w-steam-pad" />}
      {size !== "s" && (
        <span className="nova-w-stack nova-w-steam-text">
          <b className="nova-w-mid">{last?.name ?? "Steam"}</b>
          <span className="nova-w-small">{last ? (size === "l" && playtime(last.minutes) ? `${playedWhen(last.lastPlayed, now)} · ${playtime(last.minutes)}` : playedWhen(last.lastPlayed, now)) : library?.found === false ? "nicht installiert" : "Bibliothek"}</span>
        </span>
      )}
      {size === "l" && last && (
        <TileButton preview={preview} label={`${last.name} spielen`} className="nova-w-steam-tile-play" onClick={() => void play(last, preview)}>
          <Play size="1em" fill="currentColor" />
        </TileButton>
      )}
    </TileBox>
  );
}

function SteamCard({ preview, closeCard }: DockWidgetProps) {
  const library = useSteam(preview);
  const now = useNow(10 * MINUTE);
  const [view, setView] = useState<"recent" | "all">("recent");
  const [starting, setStarting] = useState<string | null>(null);
  // The card goes a moment after the start – unless it went already (closing then would close
  // another widget's card opened meanwhile).
  const leaving = useRef<{ gone: boolean; timer?: ReturnType<typeof setTimeout> }>({ gone: false });
  useEffect(() => {
    const mine = leaving.current;
    mine.gone = false;
    return () => {
      mine.gone = true;
      clearTimeout(mine.timer);
    };
  }, []);
  const start = (game: SteamGame) => {
    if (preview) return;
    setStarting(game.appid);
    void play(game, preview).then((ok) => {
      if (ok) {
        if (!leaving.current.gone) leaving.current.timer = setTimeout(closeCard, 900);
      } else setStarting(null);
    });
  };
  const head = (
    <CardHead icon={Gamepad2} title="Steam">
      <button type="button" className="nova-w-link nova-w-apps-link" onClick={() => openSteam("library", preview)}>
        Steam öffnen <ExternalLink size={11} />
      </button>
    </CardHead>
  );
  if (!library) {
    return (
      <div className="nova-w-card nova-w-steam-card">
        {head}
        <p className="nova-w-empty">Ich schaue in deine Steam-Bibliothek …</p>
      </div>
    );
  }
  if (!library.found || library.games.length === 0) {
    return (
      <div className="nova-w-card nova-w-steam-card">
        {head}
        <p className="nova-w-empty">{library.found ? "In Steam ist noch kein Spiel installiert." : "Steam ist auf diesem PC nicht installiert."}</p>
        {library.found && (
          <Btn wide onClick={() => openSteam("store", preview)}>
            <ShoppingBag size={14} /> Zum Steam-Shop
          </Btn>
        )}
      </div>
    );
  }
  const [hero, ...rest] = library.games;
  const recent = rest.filter((g) => g.lastPlayed).slice(0, 10);
  const all = [...library.games].sort((a, b) => a.name.localeCompare(b.name, "de"));
  return (
    <div className="nova-w-card nova-w-steam-card">
      {head}
      <div className="nova-w-steam-hero">
        <button type="button" className="nova-w-steam-hero-cover" title={`${hero!.name} spielen`} onClick={() => start(hero!)} data-starting={starting === hero!.appid || undefined}>
          <Cover game={hero!} />
          <span className="nova-w-steam-play" aria-hidden>
            <Play size={16} fill="currentColor" />
          </span>
        </button>
        <div className="nova-w-steam-facts">
          <span className="nova-w-claude-label">Zuletzt gespielt</span>
          <b className="nova-w-steam-title">{hero!.name}</b>
          <span className="nova-w-steam-line">{playedWhen(hero!.lastPlayed, now)}</span>
          {playtime(hero!.minutes) && <span className="nova-w-steam-line">{playtime(hero!.minutes)} gespielt</span>}
          <span className="nova-w-steam-line">
            {diskSize(hero!.size)}
            {hero!.ready ? "" : " · Update nötig"}
          </span>
          <Btn tone="primary" onClick={() => start(hero!)}>
            <Play size={13} fill="currentColor" /> {starting === hero!.appid ? "Startet …" : "Spielen"}
          </Btn>
        </div>
      </div>
      {rest.length > 0 && (
        <div className="nova-w-steam-section">
          <span className="nova-w-claude-label">{view === "recent" ? "Davor gespielt" : `Alle ${library.games.length} Spiele`}</span>
          <button type="button" className="nova-w-link" onClick={() => setView((now) => (now === "recent" ? "all" : "recent"))}>
            {view === "recent" ? `Alle (${library.games.length})` : "Zuletzt gespielt"}
          </button>
        </div>
      )}
      {view === "recent" && recent.length > 0 && (
        <ul className="nova-w-steam-grid">
          {recent.map((game) => (
            <li key={game.appid}>
              <button type="button" className="nova-w-steam-tile" title={`${game.name} – ${playedWhen(game.lastPlayed, now)}${playtime(game.minutes) ? ` · ${playtime(game.minutes)}` : ""}`} data-starting={starting === game.appid || undefined} onClick={() => start(game)}>
                <Cover game={game} />
                <span className="nova-w-steam-play" aria-hidden>
                  <Play size={12} fill="currentColor" />
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {view === "recent" && recent.length === 0 && rest.length > 0 && <p className="nova-w-empty">Sonst noch nichts gespielt – unter „Alle“ findest du den Rest.</p>}
      {view === "all" && (
        <ul className="nova-w-steam-list">
          {all.map((game) => (
            <li key={game.appid}>
              <button type="button" onClick={() => start(game)} data-starting={starting === game.appid || undefined}>
                <span className="nova-w-steam-dot" style={{ "--h": hueOf(game.name) } as CSSProperties}>
                  {initials(game.name)}
                </span>
                <span className="nova-w-stack">
                  <b>{game.name}</b>
                  <small>
                    {[playtime(game.minutes), diskSize(game.size)].filter(Boolean).join(" · ")}
                    {game.ready ? "" : " · Update nötig"}
                  </small>
                </span>
                <Play size={12} fill="currentColor" className="nova-w-steam-list-play" />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="nova-w-steam-foot">
        <span className="nova-w-foot">
          {library.games.length} {library.games.length === 1 ? "Spiel" : "Spiele"} · {diskSize(library.totalSize)}
        </span>
        <button type="button" className="nova-w-link nova-w-apps-link" onClick={() => openSteam("store", preview)}>
          <Store size={11} /> Shop
        </button>
        <button type="button" className="nova-w-link" onClick={() => openSteam("downloads", preview)}>
          Downloads
        </button>
      </div>
    </div>
  );
}

export const steamWidget = defineWidget<Record<string, unknown>>({
  kind: "steam",
  name: "Steam-Bibliothek",
  description: "Deine zuletzt gespielten Steam-Spiele mit Cover – ein Klick, und es geht los.",
  category: "apps",
  icon: Gamepad2,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "steam spiele games bibliothek zocken starten spielen gaming valve",
  cardWidth: 316,
  Tile: SteamTile,
  Card: SteamCard,
});

// ===========================================================================
// Discord: the app, its direct messages and favourite channels
// ===========================================================================

const MOST_CHANNELS = 8;

export interface DiscordChannel {
  id: string;
  name: string;
  /** A server's id, or "@me" (direct messages). */
  server: string;
  channel: string | null;
}
interface DiscordData {
  channels: DiscordChannel[];
}

const SAMPLE_CHANNELS: DiscordChannel[] = [
  { id: "s1", name: "allgemein", server: "112233445566778899", channel: "998877665544332211" },
  { id: "s2", name: "zocken-heute", server: "112233445566778899", channel: "998877665544332212" },
  { id: "s3", name: "Lena", server: "@me", channel: "998877665544332213" },
];

/** A channel link as Discord copies it ("https://discord.com/channels/<server>/<channel>", also
 * ptb./canary., discordapp.com, a message link, or Discord's own discord://-/channels/…). */
export function parseDiscordLink(text: string): { server: string; channel: string | null } | null {
  const match = /^(?:https?:\/\/(?:(?:www|ptb|canary)\.)?discord(?:app)?\.com|discord:\/\/-?)\/channels\/(@me|\d{5,25})(?:\/(\d{5,25}))?(?:\/\d{5,25})?\/?$/i.exec(text.trim());
  if (!match) return null;
  return { server: match[1]!.toLowerCase(), channel: match[2] ?? null };
}

function useChannels({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<DiscordData>(widget.id, { channels: [] }, !preview);
  const channels = Array.isArray(data.channels) ? data.channels : [];
  return { channels: preview && channels.length === 0 ? SAMPLE_CHANNELS : channels, setData };
}

function openDiscord(target: { server: string; channel: string | null } | null, preview: boolean): Promise<string | null> {
  if (preview || !isDesktop()) return Promise.resolve(null);
  return callNative("dock_discord_open", { server: target?.server ?? null, channel: target?.channel ?? null }).then(
    () => null,
    (error: unknown) => (error instanceof Error ? error.message : "Discord ließ sich nicht öffnen."),
  );
}

function DiscordIcon({ icon }: { icon: string | null | undefined }) {
  return icon ? (
    <img className="nova-w-discord-icon" src={icon} alt="" draggable={false} />
  ) : (
    <span className="nova-w-discord-icon nova-w-discord-badge" aria-hidden>
      <MessagesSquare size="55%" strokeWidth={2.3} />
    </span>
  );
}

function DiscordTile(props: DockWidgetProps) {
  const { size, preview } = props;
  const { channels } = useChannels(props);
  const apps = useApps(["Discord"], !preview);
  const icon = apps.data?.[0]?.icon;
  return (
    <TileBox className="nova-w-discord">
      <DiscordIcon icon={icon} />
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">Discord</b>
          <span className="nova-w-small">{apps.data && !apps.data[0] ? "nicht installiert" : channels.length ? channels.map((c) => (c.server === "@me" ? `@${c.name}` : `#${c.name}`)).join(" ") : "öffnen"}</span>
        </span>
      )}
    </TileBox>
  );
}

function DiscordCard(props: DockWidgetProps) {
  const { preview, keyboard, closeCard } = props;
  const { channels, setData } = useChannels(props);
  const apps = useApps(["Discord"], !preview);
  const installed = preview || !apps.data || apps.data[0] !== null;
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState("");
  const [link, setLink] = useState("");
  const [wrong, setWrong] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  useEffect(() => () => keyboard(false), [keyboard]);
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const go = (target: { server: string; channel: string | null } | null) => {
    if (preview) return;
    void openDiscord(target, preview).then((error) => {
      if (error) setStatus(error);
      else closeCard();
    });
  };
  const add = () => {
    const parsed = parseDiscordLink(link);
    const cleanName = name.trim().replace(/^[#@]/, "").slice(0, 32);
    if (!parsed) {
      setWrong(true);
      return;
    }
    if (!cleanName) return;
    setWrong(false);
    if (!preview) setData((now) => ({ channels: [...(now.channels ?? []), { id: `d${Date.now().toString(36)}`, name: cleanName, ...parsed }].slice(-MOST_CHANNELS) }));
    setName("");
    setLink("");
  };
  const remove = (id: string) => {
    if (!preview) setData((now) => ({ channels: (now.channels ?? []).filter((c) => c.id !== id) }));
  };
  return (
    <div className="nova-w-card nova-w-discord-card">
      <CardHead icon={MessagesSquare} title="Discord">
        {channels.length > 0 && (
          <button type="button" className="nova-w-link" onClick={() => setEditing((e) => !e)}>
            {editing ? "Fertig" : "Bearbeiten"}
          </button>
        )}
      </CardHead>
      <div className="nova-w-discord-hero">
        <DiscordIcon icon={apps.data?.[0]?.icon} />
        <span className="nova-w-stack">
          <b>Discord</b>
          <span className="nova-w-small">{installed ? "Server, Freunde, Sprachkanäle" : "Auf diesem PC nicht installiert"}</span>
        </span>
        <Btn tone="primary" disabled={!installed} onClick={() => go(null)}>
          Öffnen
        </Btn>
      </div>
      <div className="nova-w-discord-actions">
        <Btn disabled={!installed} onClick={() => go({ server: "@me", channel: null })}>
          <Users size={14} /> Direktnachrichten
        </Btn>
        <Btn disabled={!installed} label="Kanal merken" onClick={() => setEditing(true)}>
          <Plus size={14} /> Kanal
        </Btn>
      </div>
      {channels.length > 0 ? (
        <ul className="nova-w-discord-list" data-editing={editing || undefined}>
          {channels.map((c) => (
            <li key={c.id}>
              <button type="button" onClick={() => (editing ? remove(c.id) : go(c))} title={editing ? `${c.name} entfernen` : `${c.name} in Discord öffnen`}>
                <span className="nova-w-discord-hash">{c.server === "@me" ? "@" : <Hash size={13} />}</span>
                <span className="nova-w-discord-name">{c.name}</span>
                <small>{c.server === "@me" ? "Direktnachricht" : "Kanal"}</small>
                {editing ? <X size={13} className="nova-w-discord-x" /> : <ExternalLink size={12} className="nova-w-discord-go" />}
              </button>
            </li>
          ))}
        </ul>
      ) : (
        !editing && <p className="nova-w-empty">Merk dir Lieblingskanäle: Rechtsklick auf einen Kanal in Discord → „Link kopieren“, dann hier einfügen.</p>
      )}
      {editing && (
        <form
          className="nova-w-wa-add nova-w-discord-add"
          onSubmit={(event) => {
            event.preventDefault();
            add();
          }}
        >
          <input value={name} maxLength={32} placeholder="Name" aria-label="Name des Kanals" onPointerDown={takeKeys} onFocus={takeKeys} onChange={(event) => setName(event.target.value)} />
          <input
            value={link}
            maxLength={200}
            placeholder="Kanal-Link einfügen"
            aria-label="Kanal-Link"
            aria-invalid={wrong || undefined}
            onPointerDown={takeKeys}
            onFocus={takeKeys}
            onChange={(event) => {
              setLink(event.target.value);
              setWrong(false);
            }}
          />
          <button type="submit" aria-label="Kanal merken" disabled={!name.trim() || !link.trim() || channels.length >= MOST_CHANNELS}>
            <Plus size={15} />
          </button>
        </form>
      )}
      {wrong && <p className="nova-w-foot nova-w-wa-wrong">Das ist kein Kanal-Link – so sieht einer aus: https://discord.com/channels/…</p>}
      <p className="nova-w-foot">{status ?? (editing ? "Antippen entfernt einen Kanal." : "Öffnet alles direkt in der Discord-App.")}</p>
    </div>
  );
}

export const discordWidget = defineWidget<Record<string, unknown>>({
  kind: "discord",
  name: "Discord",
  description: "Discord, deine Direktnachrichten und Lieblingskanäle mit einem Klick.",
  category: "apps",
  icon: MessagesSquare,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "discord chat server kanal freunde voice gaming community",
  cardWidth: 300,
  Tile: DiscordTile,
  Card: DiscordCard,
});

