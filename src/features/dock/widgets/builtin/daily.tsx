import { useQuery } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { Check, ClipboardList, ExternalLink, Hourglass, Image as ImageIcon, Newspaper, Pin, PinOff, Search, X } from "lucide-react";
import { type CSSProperties, useEffect, useRef, useState } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { useDockApps } from "../context";
import { CardHead, Chips, Ring, Stepper, TileBox } from "../kit";
import { alertWidget, todayKey, useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./daily.css";

const ago = (at: number, now: number) => {
  const minutes = Math.max(0, Math.round((now - at) / 60_000));
  if (minutes < 1) return "gerade eben";
  if (minutes < 60) return `vor ${minutes} Min.`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `vor ${hours} Std.`;
  return `vor ${Math.round(hours / 24)} T.`;
};

// ---------------------------------------------------------------------------
// Zwischenablage: what was copied, texts and pictures, newest first (see dock/clipboard.rs:
// in memory only, but pinned texts when "Angeheftete behalten" is on)
// ---------------------------------------------------------------------------

export interface ClipImage {
  /** A small PNG (data URL). */
  thumb: string;
  width: number;
  height: number;
  /** The whole picture is still kept: it can go back onto the clipboard. */
  full: boolean;
}

export interface Clip {
  id: number;
  text: string;
  at: number;
  pinned: boolean;
  cut: boolean;
  image?: ClipImage;
}

export interface ClipState {
  clips: Clip[];
  /** Pinned texts outlive NOVA. */
  keep: boolean;
}

/** What Rust sent, whatever it was (an old list, nothing). */
export function clipState(raw: unknown): ClipState {
  if (Array.isArray(raw)) return { clips: raw as Clip[], keep: false };
  const state = raw as Partial<ClipState> | null | undefined;
  return { clips: Array.isArray(state?.clips) ? state.clips : [], keep: state?.keep === true };
}

/** The clips a search leaves: every word in the text; a picture by "bild", "foto", "screenshot" or its size. */
export function findClips(clips: readonly Clip[], query: string): Clip[] {
  const words = query.trim().toLocaleLowerCase("de").split(/\s+/).filter(Boolean);
  if (!words.length) return [...clips];
  return clips.filter((clip) => {
    const text = clip.image ? `bild foto grafik screenshot ${clip.image.width}×${clip.image.height} ${clip.image.width}x${clip.image.height}` : clip.text.toLocaleLowerCase("de");
    return words.every((word) => text.includes(word));
  });
}

const pictureSize = (image: ClipImage) => `${image.width} × ${image.height}`;

/** A sample picture for the gallery: a small evening landscape. */
const SAMPLE_PICTURE = `data:image/svg+xml;utf8,${encodeURIComponent(
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 80"><defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#6d5dfc"/><stop offset="1" stop-color="#f0abfc"/></linearGradient></defs><rect width="120" height="80" fill="url(#s)"/><circle cx="84" cy="30" r="11" fill="#fde68a"/><path d="M0 62 L30 40 L52 58 L76 36 L120 66 V80 H0Z" fill="#312e81"/><path d="M0 70 L40 56 L70 70 L120 60 V80 H0Z" fill="#1e1b4b"/></svg>`,
)}`;

const SAMPLE_CLIPS: Clip[] = [
  { id: 1, text: "Treffen am Freitag um 15 Uhr im Café am Markt", at: Date.now() - 4 * 60_000, pinned: true, cut: false },
  { id: 4, text: "", at: Date.now() - 7 * 60_000, pinned: false, cut: false, image: { thumb: SAMPLE_PICTURE, width: 1920, height: 1280, full: true } },
  { id: 2, text: "https://example.com/rezept/kaesespaetzle", at: Date.now() - 12 * 60_000, pinned: false, cut: false },
  { id: 3, text: "Einkaufsliste: Milch, Eier, Brot, Zimtsterne", at: Date.now() - 50 * 60_000, pinned: false, cut: false },
];

function useClips(preview: boolean) {
  const query = useQuery({ queryKey: ["dock", "clipboard"], queryFn: async () => clipState(await callNative<unknown>("dock_clipboard")), enabled: !preview && isDesktop(), retry: false });
  const [live, setLive] = useState<ClipState | null>(null);
  useEffect(() => {
    if (preview || !isDesktop()) return;
    const stop = listen<unknown>("dock://clipboard", ({ payload }) => setLive(clipState(payload)));
    return () => void stop.then((unlisten) => unlisten());
  }, [preview]);
  if (preview) return { clips: SAMPLE_CLIPS, keep: false, set: setLive };
  const state = live ?? query.data;
  return { clips: state?.clips ?? [], keep: state?.keep ?? false, set: setLive };
}

function ClipboardTile({ preview, size }: DockWidgetProps) {
  const { clips } = useClips(preview);
  const newest = clips.find((c) => !c.pinned) ?? clips[0];
  const picture = size !== "s" ? newest?.image : undefined;
  return (
    <TileBox className="nova-w-clip">
      {picture ? (
        <span className="nova-w-clip-thumb">
          <img src={picture.thumb} alt="" />
          <i>{clips.length}</i>
        </span>
      ) : (
        <span className="nova-w-clip-glyph">
          <ClipboardList size="1.25em" />
          {clips.length > 0 && <i>{clips.length}</i>}
        </span>
      )}
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{newest ? (newest.image ? `Bild · ${pictureSize(newest.image)}` : newest.text.replace(/\s+/g, " ")) : "Noch nichts kopiert"}</b>
          <span className="nova-w-small">{newest ? "zuletzt kopiert" : "Strg+C füllt die Liste"}</span>
        </span>
      )}
    </TileBox>
  );
}

type ClipAction = "use" | "pin" | "unpin" | "remove" | "clear" | "keep-on" | "keep-off";

function ClipboardCard({ preview, keyboard }: DockWidgetProps) {
  const { clips, keep, set } = useClips(preview);
  const now = useNow(30_000);
  const [used, setUsed] = useState<number | null>(null);
  const [search, setSearch] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [keyboard, preview],
  );
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const act = (action: ClipAction, id?: number) => {
    if (preview) return;
    callNative<unknown>("dock_clipboard_act", { action, id: id ?? null }).then(
      (next) => {
        set(clipState(next));
        setProblem(null);
        if (action === "use" && id !== undefined) {
          setUsed(id);
          setTimeout(() => setUsed(null), 1300);
        }
      },
      (error: unknown) => setProblem(error instanceof Error ? error.message : String(error)),
    );
  };
  const shown = findClips(clips, search);
  return (
    <div className="nova-w-card nova-w-clip-card">
      <CardHead icon={ClipboardList} title="Zwischenablage">
        {clips.some((c) => !c.pinned) && (
          <button type="button" className="nova-w-link" onClick={() => act("clear")}>
            Leeren
          </button>
        )}
      </CardHead>
      {clips.length > 0 && (
        <label className="nova-w-clip-search">
          <Search size={13} aria-hidden />
          <input
            type="text"
            value={search}
            maxLength={80}
            placeholder="Suchen …"
            aria-label="In der Zwischenablage suchen"
            onPointerDown={takeKeys}
            onFocus={takeKeys}
            onChange={(event) => setSearch(event.target.value)}
            onKeyDown={(event) => {
              // Enter takes the first one found; Escape empties the search.
              if (event.key === "Enter" && shown[0] && (!shown[0].image || shown[0].image.full)) act("use", shown[0].id);
              if (event.key === "Escape" && search) {
                event.stopPropagation();
                setSearch("");
              }
            }}
          />
          {search && (
            <button type="button" aria-label="Suche leeren" onClick={() => setSearch("")}>
              <X size={11} />
            </button>
          )}
        </label>
      )}
      {clips.length === 0 ? (
        <p className="nova-w-empty">Kopier etwas mit Strg+C – Texte und Bilder sammeln sich hier. Ein Klick legt es wieder in die Zwischenablage.</p>
      ) : shown.length === 0 ? (
        <p className="nova-w-empty">Nichts gefunden für „{search.trim()}“.</p>
      ) : (
        <ul className="nova-w-clip-list">
          {shown.map((clip) => {
            const image = clip.image;
            const usable = !image || image.full;
            return (
              <li key={clip.id} data-pinned={clip.pinned || undefined} data-picture={image ? true : undefined}>
                <button
                  type="button"
                  className="nova-w-clip-text"
                  title={usable ? "Wieder kopieren" : "Von diesem Bild ist nur die Vorschau geblieben"}
                  disabled={!usable}
                  onClick={() => act("use", clip.id)}
                >
                  {image ? (
                    <span className="nova-w-clip-pic">
                      <img src={image.thumb} alt="" />
                      <span className="nova-w-stack">
                        <b>
                          <ImageIcon size={11} aria-hidden /> Bild
                        </b>
                        <em>{pictureSize(image)}</em>
                      </span>
                    </span>
                  ) : (
                    <span className="nova-w-clip-words">{clip.text}</span>
                  )}
                  <small>
                    {used === clip.id ? (
                      <>
                        <Check size={11} /> kopiert
                      </>
                    ) : (
                      <>
                        {ago(clip.at, now)}
                        {clip.cut ? " · gekürzt" : ""}
                        {image && !image.full ? " · nur Vorschau" : ""}
                      </>
                    )}
                  </small>
                </button>
                <span className="nova-w-clip-actions">
                  <button type="button" aria-label={clip.pinned ? "Lösen" : "Anheften"} title={clip.pinned ? "Lösen" : image && keep ? "Anheften (Bilder nur bis NOVA endet)" : "Anheften"} onClick={() => act(clip.pinned ? "unpin" : "pin", clip.id)}>
                    {clip.pinned ? <PinOff size={12} /> : <Pin size={12} />}
                  </button>
                  <button type="button" aria-label="Entfernen" title="Entfernen" onClick={() => act("remove", clip.id)}>
                    <X size={12} />
                  </button>
                </span>
              </li>
            );
          })}
        </ul>
      )}
      {problem && <p className="nova-w-foot nova-w-clip-problem">{problem}</p>}
      <div className="nova-w-clip-keep">
        <button type="button" className="nova-w-check" aria-pressed={keep} aria-label="Angeheftete behalten" onClick={() => act(keep ? "keep-off" : "keep-on")}>
          <Check size={13} strokeWidth={3.2} />
        </button>
        <span className="nova-w-stack">
          <b>Angeheftete behalten</b>
          <small>{keep ? "Angeheftete Texte bleiben nach einem Neustart – nur auf deinem PC." : "Aus: Alles ist weg, wenn NOVA endet."}</small>
        </span>
      </div>
      <p className="nova-w-foot">Passwörter aus Passwort-Managern bleiben draußen.</p>
    </div>
  );
}

export const clipboardWidget = defineWidget<Record<string, unknown>>({
  kind: "clipboard",
  name: "Zwischenablage",
  description: "Alles, was du kopierst – Texte und Bilder – griffbereit und durchsuchbar. Passwörter bleiben draußen.",
  category: "work",
  icon: ClipboardList,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "kopieren einfügen verlauf clipboard strg c bilder screenshot suchen",
  cardWidth: 310,
  Tile: ClipboardTile,
  Card: ClipboardCard,
});

// ---------------------------------------------------------------------------
// Bildschirmzeit: which app was in front, minute by minute (counted by the dock), by category,
// with a daily goal
// ---------------------------------------------------------------------------

export type ScreenCategory = "games" | "work" | "web" | "social" | "media" | "other";

export const SCREEN_CATEGORIES: Record<ScreenCategory, { label: string; color: string }> = {
  games: { label: "Spiele", color: "#f472b6" },
  work: { label: "Arbeit", color: "#60a5fa" },
  web: { label: "Surfen", color: "#34d399" },
  social: { label: "Kommunikation", color: "#fbbf24" },
  media: { label: "Medien", color: "#a78bfa" },
  other: { label: "Sonstiges", color: "#94a3b8" },
};
export const CATEGORY_ORDER: readonly ScreenCategory[] = ["games", "work", "web", "social", "media", "other"];

/** Which app is what, by words in its name (the first that fits; ids are hashed, names are not). */
const CATEGORY_RULES: readonly (readonly [ScreenCategory, RegExp])[] = [
  ["social", /\b(discord|whats ?app|telegram|signal|teams|slack|zoom|skype|outlook|thunderbird|e-?mail|mail|messenger|threema|webex|teamspeak|mumble|viber|wechat|chat|nachrichten)\b/],
  ["web", /\b(edge|chrome|chromium|opera|firefox|brave|vivaldi|browser|safari|tor browser|librewolf|waterfox|internet explorer|duckduckgo)\b/],
  ["media", /\b(spotify|vlc|netflix|youtube|prime video|disney|apple music|apple tv|itunes|musik|music|media ?player|medienwiedergabe|filme|movies|fotos|photos|foobar|winamp|plex|kodi|twitch|deezer|tidal|soundcloud|audible|podcasts?|crunchyroll|mpv|potplayer|obs)\b/],
  [
    "games",
    /\b(roblox|minecraft|steam|epic games|battle\.?net|riot client|valorant|league of legends|fortnite|counter-?strike|cs2|dota|gta|grand theft auto|rocket league|among us|apex|overwatch|call of duty|warzone|sims|fifa|ea sports|ea app|ubisoft|gog galaxy|xbox|genshin|elden ring|cyberpunk|witcher|baldur|stardew|terraria|pubg|destiny|warcraft|hearthstone|diablo|starcraft|rainbow six|fall guys|palworld|helldivers|satisfactory|factorio|cities|euro truck|forza|halo|osu|lethal company|phasmophobia|geometry dash|brawlhalla|warframe|war thunder|world of tanks|path of exile|sea of thieves|dead by daylight|solitaire|solitär|game|games|spiel|spiele)\b/,
  ],
  [
    "work",
    /\b(code|visual studio|word|excel|powerpoint|onenote|office|microsoft 365|editor|notepad|notepad\+\+|libreoffice|intellij|pycharm|webstorm|rider|clion|android studio|cursor|sublime|terminal|powershell|eingabeaufforderung|cmd|git|github|figma|photoshop|illustrator|premiere|after effects|lightroom|indesign|blender|davinci|obsidian|notion|todoist|acrobat|pdf|claude|chatgpt|zed|vim|neovim|unity|unreal|godot|postman|docker|kalender|calendar|trello|jira|miro|canva|affinity|gimp|krita|inkscape|audacity|ableton|fl studio)\b/,
  ],
];

const isCategory = (value: unknown): value is ScreenCategory => typeof value === "string" && value in SCREEN_CATEGORIES;

/** An app's category: what the user chose for it, else by its name (Roblox and Steam games: Spiele;
 * Edge, Chrome, Opera: Surfen; Discord, WhatsApp: Kommunikation; Code, Office: Arbeit; Spotify: Medien). */
export function categoryOf(app: { id: string; name: string }, chosen?: Record<string, ScreenCategory>): ScreenCategory {
  const own = chosen?.[app.id];
  if (isCategory(own)) return own;
  const name = app.name.toLocaleLowerCase("de");
  return CATEGORY_RULES.find(([, words]) => words.test(name))?.[0] ?? "other";
}

interface ScreenData {
  /** Per day (YYYY-MM-DD), per app id: its name and minutes in front. */
  days: Record<string, Record<string, { name: string; minutes: number }>>;
  /** Categories the user chose for apps (by app id). */
  cats?: Record<string, ScreenCategory>;
  /** The day the goal's alert was given. */
  alerted?: string;
}

interface ScreenConfig {
  /** Minutes a day (0: no goal). */
  goal: number;
}

/** One more minute for the app in front today; only the last eight days are kept. */
export function countMinute<T extends ScreenData>(data: T, day: string, app: { id: string; name: string }): T {
  const today = { ...(data.days[day] ?? {}) };
  const now = today[app.id];
  today[app.id] = { name: app.name, minutes: (now?.minutes ?? 0) + 1 };
  const days = { ...data.days, [day]: today };
  const kept = Object.keys(days).sort().slice(-8);
  return { ...data, days: Object.fromEntries(kept.map((key) => [key, days[key]!])) };
}

/** A day's minutes per category. */
export function categoryMinutes(day: ScreenData["days"][string] | undefined, chosen?: Record<string, ScreenCategory>): Record<ScreenCategory, number> {
  const out: Record<ScreenCategory, number> = { games: 0, work: 0, web: 0, social: 0, media: 0, other: 0 };
  for (const [id, app] of Object.entries(day ?? {})) out[categoryOf({ id, name: app.name }, chosen)] += app.minutes;
  return out;
}

/** Whether the goal's alert is due: a goal, reached today, and not said yet today. */
export function goalDue(total: number, goal: number, alerted: string | undefined, day: string): boolean {
  return goal > 0 && total >= goal && alerted !== day;
}

const totalOf = (day: Record<string, { minutes: number }> | undefined) => Object.values(day ?? {}).reduce((sum, app) => sum + app.minutes, 0);
const hm = (minutes: number) => (minutes >= 60 ? `${Math.floor(minutes / 60)} Std.${minutes % 60 ? ` ${minutes % 60} Min.` : ""}` : `${minutes} Min.`);
const shortHm = (minutes: number) => (minutes >= 60 ? `${Math.floor(minutes / 60)}h${minutes % 60 ? String(minutes % 60).padStart(2, "0") : ""}` : `${minutes}m`);
const goalText = (minutes: number) => (minutes === 0 ? "aus" : hm(minutes));
/** The week chart: its bars' full height and the room under them for the day (px). */
const WEEK_BAR = 44;
const WEEK_LABEL = 15;

/** A week of samples for the gallery. */
function sampleScreen(): ScreenData {
  const days: ScreenData["days"] = {};
  const base = new Date();
  const mix = [
    [96, 74, 58, 21, 18],
    [60, 120, 40, 30, 10],
    [110, 30, 75, 25, 35],
    [80, 95, 50, 40, 20],
    [70, 140, 35, 15, 25],
    [130, 20, 90, 45, 30],
    [96, 74, 58, 21, 18],
  ];
  mix.forEach(([web, game, code, chat, music], i) => {
    const at = new Date(base.getFullYear(), base.getMonth(), base.getDate() - (mix.length - 1 - i));
    days[todayKey(at)] = { a: { name: "Microsoft Edge", minutes: web! }, b: { name: "Roblox", minutes: game! }, c: { name: "Visual Studio Code", minutes: code! }, d: { name: "Discord", minutes: chat! }, e: { name: "Spotify", minutes: music! } };
  });
  return { days };
}
const SAMPLE_SCREEN = sampleScreen();

function useScreen({ widget, preview }: DockWidgetProps<ScreenConfig>) {
  const [data, setData] = useWidgetData<ScreenData>(widget.id, { days: {} }, !preview);
  const safe: ScreenData = data && typeof data.days === "object" && data.days ? data : { days: {} };
  return { data: preview && !Object.keys(safe.days).length ? SAMPLE_SCREEN : safe, setData };
}

const goalOf = (config: ScreenConfig) => (typeof config.goal === "number" && Number.isFinite(config.goal) ? Math.min(720, Math.max(0, Math.round(config.goal))) : 0);

function ScreenTile(props: DockWidgetProps<ScreenConfig>) {
  const { widget, preview, config } = props;
  const { data, setData } = useScreen(props);
  const apps = useDockApps();
  const front = useRef(apps.find((a) => a.active) ?? null);
  front.current = apps.find((a) => a.active) ?? null;
  // A minute counts for the app that is in front when it ends (only in the dock itself).
  useEffect(() => {
    if (preview) return;
    const timer = setInterval(() => {
      const app = front.current;
      if (!app) return;
      // Only while someone is there (not away from a running PC, not locked).
      callNative<boolean>("dock_present").then(
        (present) => present && setData((now) => countMinute(now, todayKey(), { id: app.id, name: app.name })),
        () => {},
      );
    }, 60_000);
    return () => clearInterval(timer);
  }, [preview, setData]);
  const now = useNow(60_000);
  const key = todayKey(new Date(now));
  const total = totalOf(data.days[key]);
  const goal = goalOf(config);
  // Past the goal: one gentle word, once a day.
  useEffect(() => {
    if (preview || !goalDue(total, goal, data.alerted, key)) return;
    alertWidget(widget.id, { badge: true, title: "Bildschirmzeit", message: `Dein Tagesziel von ${hm(goal)} ist erreicht. Vielleicht eine kleine Pause? 🌿` });
    setData((was) => ({ ...was, alerted: key }));
  }, [preview, total, goal, data.alerted, key, widget.id, setData]);
  const over = goal > 0 && total >= goal;
  return (
    <TileBox className="nova-w-screen">
      <Ring value={Math.min(1, total / (goal || 8 * 60))} color={over ? "#fb923c" : "#a78bfa"} size={props.size === "s" ? 3 : 2.9}>
        <b className="nova-w-num nova-w-num-small">{shortHm(total)}</b>
      </Ring>
      {props.size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{hm(total)}</b>
          <span className="nova-w-small">{goal ? (over ? "Ziel erreicht" : `von ${hm(goal)}`) : "am Bildschirm heute"}</span>
        </span>
      )}
    </TileBox>
  );
}

/** Today's categories as a ring of arcs, the total in its middle. */
function CategoryDonut({ minutes, total }: { minutes: Record<ScreenCategory, number>; total: number }) {
  let start = 0;
  return (
    <span className="nova-w-screen-donut" role="img" aria-label={`Heute ${hm(total)}`}>
      <svg viewBox="0 0 42 42" aria-hidden>
        <circle cx="21" cy="21" r="15.9155" className="nova-w-screen-donut-track" />
        {total > 0 &&
          CATEGORY_ORDER.filter((c) => minutes[c] > 0).map((category) => {
            const share = (minutes[category] / total) * 100;
            // A hair of space between arcs (where there is more than one).
            const gap = share < 100 ? Math.min(1.2, share / 3) : 0;
            const arc = (
              <circle
                key={category}
                cx="21"
                cy="21"
                r="15.9155"
                className="nova-w-screen-donut-arc"
                stroke={SCREEN_CATEGORIES[category].color}
                strokeDasharray={`${Math.max(0.01, share - gap)} ${100 - share + gap}`}
                strokeDashoffset={25 - start}
              />
            );
            start += share;
            return arc;
          })}
      </svg>
      <span className="nova-w-screen-donut-mid">
        <b>{shortHm(total)}</b>
        <small>heute</small>
      </span>
    </span>
  );
}

function ScreenCard(props: DockWidgetProps<ScreenConfig>) {
  const { config, setConfig, preview } = props;
  const { data, setData } = useScreen(props);
  const apps = useDockApps();
  useNow(60_000);
  const key = todayKey();
  const chosen = data.cats;
  const today = Object.entries(data.days[key] ?? {}).sort((a, b) => b[1].minutes - a[1].minutes);
  const total = totalOf(data.days[key]);
  const minutes = categoryMinutes(data.days[key], chosen);
  const ranked = CATEGORY_ORDER.filter((c) => minutes[c] > 0).sort((a, b) => minutes[b] - minutes[a]);
  const goal = goalOf(config);
  const week = Object.keys(data.days)
    .sort()
    .slice(-7)
    .map((day) => ({ day, total: totalOf(data.days[day]), parts: categoryMinutes(data.days[day], chosen) }));
  const peak = Math.max(60, goal, ...week.map((d) => d.total));
  const others = week.filter((d) => d.day !== key);
  const average = others.length ? Math.round(others.reduce((s, d) => s + d.total, 0) / others.length) : null;
  const compare = average === null ? null : total > average ? `${hm(total - average)} mehr als sonst` : `${hm(average - total)} weniger als sonst`;
  const goalLine = !goal ? null : total >= goal ? `Tagesziel ${hm(goal)} erreicht` : `noch ${hm(goal - total)} bis zum Ziel`;
  // A tap on an app's category moves it to the next one (kept for that app).
  const recategorize = (id: string, name: string) => {
    const next = CATEGORY_ORDER[(CATEGORY_ORDER.indexOf(categoryOf({ id, name }, chosen)) + 1) % CATEGORY_ORDER.length]!;
    if (!preview) setData((was) => ({ ...was, cats: { ...(was.cats ?? {}), [id]: next } }));
  };
  return (
    <div className="nova-w-card nova-w-screen-card">
      <CardHead icon={Hourglass} title="Bildschirmzeit">
        {goal > 0 && (
          <span className="nova-w-screen-goal" data-over={total >= goal || undefined}>
            Ziel {shortHm(goal)}
          </span>
        )}
      </CardHead>
      <div className="nova-w-screen-hero">
        <CategoryDonut minutes={minutes} total={total} />
        <div className="nova-w-screen-summary">
          <b>{hm(total)}</b>
          {(goalLine || compare) && <span className="nova-w-screen-compare">{goalLine ?? compare}</span>}
          {ranked.length > 0 ? (
            <ul className="nova-w-screen-legend">
              {ranked.slice(0, 4).map((category) => (
                <li key={category} style={{ "--cat": SCREEN_CATEGORIES[category].color } as CSSProperties}>
                  <i />
                  <span>{SCREEN_CATEGORIES[category].label}</span>
                  <em>{shortHm(minutes[category])}</em>
                </li>
              ))}
            </ul>
          ) : (
            <span className="nova-w-screen-compare">Zählt ab jetzt mit: jede Minute für die App, die vorne ist.</span>
          )}
        </div>
      </div>
      {today.length > 0 && (
        <ul className="nova-w-screen-apps">
          {today.slice(0, 3).map(([id, app]) => {
            const icon = apps.find((a) => a.id === id)?.icon;
            const category = categoryOf({ id, name: app.name }, chosen);
            const look = SCREEN_CATEGORIES[category];
            return (
              <li key={id} style={{ "--cat": look.color } as CSSProperties}>
                <span className="nova-w-screen-icon">{typeof icon === "string" && icon ? <img src={icon} alt="" /> : app.name.charAt(0)}</span>
                <span className="nova-w-stack">
                  <span className="nova-w-screen-name">
                    <b>{app.name}</b>
                    <span>{hm(app.minutes)}</span>
                  </span>
                  <span className="nova-w-bar">
                    <i style={{ width: `${(app.minutes / (today[0]?.[1].minutes || 1)) * 100}%` }} />
                  </span>
                </span>
                <button type="button" className="nova-w-screen-cat" title="Kategorie ändern" aria-label={`${app.name}: ${look.label} – Kategorie ändern`} onClick={() => recategorize(id, app.name)}>
                  {look.label}
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {week.length > 1 && (
        <div className="nova-w-screen-week" aria-label="Die letzten Tage nach Kategorien">
          {goal > 0 && goal <= peak && <i className="nova-w-screen-goalline" style={{ bottom: `${WEEK_LABEL + (goal / peak) * WEEK_BAR}px` }} aria-hidden />}
          {week.map((d) => (
            <span
              key={d.day}
              className="nova-w-screen-day"
              data-today={d.day === key || undefined}
              title={`${new Date(`${d.day}T12:00:00`).toLocaleDateString("de-DE", { weekday: "long" })}: ${hm(d.total)}${CATEGORY_ORDER.filter((c) => d.parts[c] > 0)
                .map((c) => `\n${SCREEN_CATEGORIES[c].label}: ${hm(d.parts[c])}`)
                .join("")}`}
            >
              <span className="nova-w-screen-stack" style={{ height: `${Math.max(3, (d.total / peak) * WEEK_BAR)}px` }}>
                {CATEGORY_ORDER.filter((c) => d.parts[c] > 0).map((c) => (
                  <i key={c} style={{ flex: `${d.parts[c]} 1 0px`, background: SCREEN_CATEGORIES[c].color }} />
                ))}
              </span>
              <small>{new Date(`${d.day}T12:00:00`).toLocaleDateString("de-DE", { weekday: "narrow" })}</small>
            </span>
          ))}
        </div>
      )}
      <Stepper label="Tagesziel" value={goal} min={0} max={720} step={30} format={goalText} onChange={(next) => setConfig({ goal: next })} />
    </div>
  );
}

export const screenTimeWidget = defineWidget<ScreenConfig>({
  kind: "screentime",
  name: "Bildschirmzeit",
  description: "Wie lange du heute am PC warst – nach Apps und Kategorien, mit Tagesziel und Wochenblick. Bleibt auf deinem PC.",
  category: "well",
  icon: Hourglass,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: { goal: 0 },
  keywords: "screen time nutzung apps zeit statistik gaming ziel limit kategorien",
  cardWidth: 310,
  Tile: ScreenTile,
  Card: ScreenCard,
});

// ---------------------------------------------------------------------------
// Schlagzeilen: a news feed (fetched by NOVA, opened in the browser)
// ---------------------------------------------------------------------------

export const NEWS_SOURCES = {
  tagesschau: { name: "tagesschau", url: "https://www.tagesschau.de/xml/rss2" },
  heise: { name: "heise online", url: "https://www.heise.de/rss/heise-atom.xml" },
  spiegel: { name: "SPIEGEL", url: "https://www.spiegel.de/schlagzeilen/index.rss" },
  zeit: { name: "ZEIT ONLINE", url: "https://newsfeed.zeit.de/index" },
} as const;
type NewsSource = keyof typeof NEWS_SOURCES;

interface Feed {
  title: string;
  items: { title: string; link: string | null; published: string | null }[];
}

const SAMPLE_FEED: Feed = {
  title: "Beispiel",
  items: [
    { title: "Wintereinbruch: Erster Schnee in den Mittelgebirgen erwartet", link: null, published: null },
    { title: "Neue Studie: Kurze Pausen steigern die Konzentration deutlich", link: null, published: null },
    { title: "Raumfahrt: Sonde liefert Bilder vom Rand des Sonnensystems", link: null, published: null },
  ],
};

function useNews(source: NewsSource, preview: boolean) {
  return useQuery({
    queryKey: ["dock", "news", source],
    queryFn: () => callNative<Feed>("news_fetch", { url: NEWS_SOURCES[source]?.url ?? NEWS_SOURCES.tagesschau.url }),
    enabled: !preview && isDesktop(),
    staleTime: 15 * 60_000,
    refetchInterval: 30 * 60_000,
    retry: false,
  });
}

interface NewsConfig {
  source: NewsSource;
}

function NewsTile({ config, preview, size }: DockWidgetProps<NewsConfig>) {
  const news = useNews(config.source, preview);
  const items = (preview ? SAMPLE_FEED : news.data)?.items ?? [];
  // The top headlines in turn, one every twelve seconds.
  const now = useNow(12_000, size !== "s" && items.length > 1);
  const item = items.length ? items[Math.floor(now / 12_000) % Math.min(5, items.length)] : null;
  return (
    <TileBox className="nova-w-news">
      <Newspaper size="1.25em" className="nova-w-news-glyph" />
      {size !== "s" && (
        <span className="nova-w-news-line" key={item?.title}>
          {item?.title ?? (news.isError ? "Gerade keine Schlagzeilen" : "Schlagzeilen …")}
        </span>
      )}
    </TileBox>
  );
}

function NewsCard({ config, setConfig, preview }: DockWidgetProps<NewsConfig>) {
  const news = useNews(config.source, preview);
  const feed = preview ? SAMPLE_FEED : news.data;
  const open = (link: string | null) => {
    if (!preview && link) void callNative("open_url", { url: link }).catch(() => {});
  };
  return (
    <div className="nova-w-card">
      <CardHead icon={Newspaper} title="Schlagzeilen" />
      <Chips label="Quelle" value={config.source} options={(Object.keys(NEWS_SOURCES) as NewsSource[]).map((value) => ({ value, label: NEWS_SOURCES[value].name }))} onChange={(source) => setConfig({ source })} />
      {feed && feed.items.length > 0 ? (
        <ul className="nova-w-news-list">
          {feed.items.slice(0, 8).map((item) => (
            <li key={`${item.title}-${item.link}`}>
              <button type="button" onClick={() => open(item.link)} disabled={!item.link}>
                <span>{item.title}</span>
                {item.link && <ExternalLink size={11} aria-hidden />}
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="nova-w-empty">{news.isError ? "Die Schlagzeilen sind gerade nicht zu bekommen." : "Einen Moment …"}</p>
      )}
      <p className="nova-w-foot">Von {NEWS_SOURCES[config.source]?.name ?? "der Quelle"}, alle 30 Minuten neu. Ein Klick öffnet den Artikel im Browser.</p>
    </div>
  );
}

export const newsWidget = defineWidget<NewsConfig>({
  kind: "news",
  name: "Schlagzeilen",
  description: "Die neuesten Schlagzeilen von tagesschau, heise, SPIEGEL oder ZEIT – durchlaufend im Dock.",
  category: "info",
  icon: Newspaper,
  sizes: ["s", "m", "l"],
  defaultSize: "l",
  defaults: { source: "tagesschau" },
  keywords: "nachrichten news aktuell rss tagesschau heise",
  cardWidth: 310,
  network: true,
  Tile: NewsTile,
  Card: NewsCard,
});

