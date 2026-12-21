import { AppWindow, Archive, ChevronLeft, ChevronRight, Code2, ExternalLink, File, FileText, FolderOpen, Globe, Image, Lock, Moon, Music, Pin, PinOff, RotateCcw, Search, Sheet, User, Video, X } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { NovaMark } from "@/components/brand/NovaMark";
import { PowerIcon, SettingsIcon } from "@/components/icons";
import { callNative } from "@/lib/native";
import "./dock-find.css";

/** One result of the dock's search; mirrors `Found` in dock/find.rs. */
export interface DockFound {
  /** "pin": a dock app the Start menu doesn't have. */
  kind: "app" | "pin" | "place" | "file";
  id: string;
  name: string;
  detail: string;
  tag: string;
  icon: string | null;
  /** An app on the dock. */
  pinned?: boolean;
  /** When it was opened last (ms since 1970): recent files and apps. */
  at?: number;
}

/** Mirrors `Findings` in dock/find.rs. */
export interface DockFindings {
  apps: DockFound[];
  places: DockFound[];
  files: DockFound[];
  recent: boolean;
  /** Whose first result fits best. */
  best?: "app" | "place" | "file" | null;
}

/** The start view; mirrors `Home` in dock/find.rs. */
export interface DockFindHome {
  /** The name the user gave NOVA. */
  name: string | null;
  /** The tiles: the dock's apps, then the ones used most. */
  pinned: DockFound[];
  /** Files and apps opened last, the newest first. */
  recent: DockFound[];
  /** Every app from A to Z (icons through `icons`). */
  all: DockFound[];
  /** A shutdown or restart NOVA has planned. */
  power: DockPlanned | null;
}

export interface DockPlanned {
  at: number;
  action: "shutdown" | "restart";
}

export type DockPowerAction = "lock" | "sleep" | "restart" | "shutdown" | "cancel";

/** What the start panel needs besides the search (dock/find.rs). Without it the panel shows the
 * files opened last and the search only. */
export interface DockFindMore {
  home: () => Promise<DockFindHome>;
  /** Icons by app id (at most 60 at a time). */
  icons: (ids: string[]) => Promise<Record<string, string | null>>;
  /** "An Dock anheften" / "Vom Dock lösen"; without it, neither is offered. */
  pin?: (kind: "app" | "pin", id: string, pinned: boolean) => Promise<void>;
  /** The power button; without it, there is none. Returns when a shutdown or restart happens. */
  power?: (action: DockPowerAction) => Promise<number | null>;
}

/** The dock window's way to the panel's Rust commands. */
export const NATIVE_DOCK_FIND: DockFindMore = {
  home: () => callNative<DockFindHome>("dock_find_home"),
  icons: (ids) => callNative<Record<string, string | null>>("dock_find_icons", { ids }),
  pin: (kind, id, pinned) => callNative<void>("dock_find_pin", { kind, id, pinned }),
  power: (action) => callNative<number | null>("dock_find_power", { action }),
};

type WebRow = { kind: "web"; id: string; name: string; detail: string; tag: ""; icon: null; pinned?: undefined; at?: undefined };
type Row = DockFound | WebRow;
type View = "home" | "all" | "recent";
type Act = "open" | "folder" | "pin" | "unpin";

const NONE: DockFindings = { apps: [], places: [], files: [], recent: false };
/** Tiles: six a row, three rows a page. */
const COLUMNS = 6;
const PAGE = 18;
/** Recent things on the start view (two rows of two). */
const HOME_RECENT = 4;
const MOST_ICONS = 60;
const LETTERS = ["#", ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
const LETTER_COLUMNS = 7;
/** One collator for every comparison (localeCompare with a locale makes one each time: slow for 1000 apps). */
const COLLATOR = new Intl.Collator("de", { sensitivity: "base" });
/** "Wirklich neu starten?" waits this long for the second click, then asks again from the start. */
const ARMED_MS = 6000;

// ---------------------------------------------------------------------------
// What the panel knows between openings (the dock window lives long): the start view and the icons
// ---------------------------------------------------------------------------

const store = { home: null as DockFindHome | null, icons: new Map<string, string | null>(), version: 0 };
const listeners = new Set<() => void>();
const asking = new Set<string>();
let homeLoading: Promise<DockFindHome | null> | null = null;
/** Something changed while the start view was on its way (a pin): it is asked for once more. */
let homeAgain = false;

function changed() {
  store.version++;
  for (const listener of listeners) listener();
}
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}
const readVersion = () => store.version;

/**
 * Asks for the start view again (one call at a time); the panel shows what it had meanwhile.
 * `again`: something changed just now (a pin), so a call already on its way is too old and
 * another one follows it.
 */
export function refreshDockFindHome(more: DockFindMore, again = false): Promise<DockFindHome | null> {
  if (homeLoading) {
    if (again) homeAgain = true;
    return homeLoading;
  }
  const load = async () => {
    for (;;) {
      homeAgain = false;
      try {
        store.home = await more.home();
        changed();
      } catch {
        // What it had stays.
      }
      if (!homeAgain) return store.home;
    }
  };
  const loading = load().finally(() => {
    if (homeLoading === loading) homeLoading = null;
  });
  homeLoading = loading;
  return loading;
}

/**
 * The icons of these apps that aren't known yet, 60 a call, one call after the other. What is
 * left is looked at before each call: two of these at once (the dock's prefetch, the open panel)
 * share the work instead of both asking for every icon.
 */
export async function loadDockFindIcons(more: DockFindMore, ids: readonly string[]): Promise<void> {
  const wanted = [...new Set(ids)];
  // Asked here already (Rust leaves unknown ids out, a call may fail): not again in this round.
  const tried = new Set<string>();
  for (;;) {
    const part = wanted.filter((id) => !store.icons.has(id) && !asking.has(id) && !tried.has(id)).slice(0, MOST_ICONS);
    if (!part.length) return;
    for (const id of part) {
      asking.add(id);
      tried.add(id);
    }
    try {
      const icons = await more.icons(part);
      for (const id of part) if (id in icons) store.icons.set(id, icons[id] ?? null);
      changed();
    } catch {
      // Monograms then; asked again next time.
    } finally {
      for (const id of part) asking.delete(id);
    }
  }
}

const isApp = (row: Row) => row.kind === "app" || row.kind === "pin";
const appIds = (rows: readonly Row[]) => rows.filter(isApp).map((row) => row.id);

/** For tests: the panel forgets what it knew. */
export function forgetDockFind() {
  store.home = null;
  store.icons.clear();
  asking.clear();
  homeLoading = null;
  homeAgain = false;
  changed();
}

/**
 * Has the start panel ready before it is opened: the start view, then the tiles' icons, then
 * every app's (in the background, a call at a time). For the dock window, once it is up.
 */
export function useDockFindPrefetch(more: DockFindMore | undefined, enabled = true) {
  useEffect(() => {
    if (!more || !enabled) return;
    let alive = true;
    const timer = setTimeout(() => {
      void refreshDockFindHome(more).then(async (home) => {
        if (!alive || !home) return;
        await loadDockFindIcons(more, appIds([...home.pinned, ...home.recent]));
        if (alive) await loadDockFindIcons(more, appIds(home.all));
      });
    }, 1200);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [more, enabled]);
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/** A file's symbol and colour by its kind or extension. */
function fileLook(tag: string): { glyph: typeof File; tone: string } {
  if (["image", "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "heic"].includes(tag)) return { glyph: Image, tone: "violet" };
  if (["video", "mp4", "mkv", "mov", "avi", "webm"].includes(tag)) return { glyph: Video, tone: "pink" };
  if (["audio", "mp3", "wav", "flac", "ogg", "m4a"].includes(tag)) return { glyph: Music, tone: "green" };
  if (["spreadsheet", "xlsx", "xls", "csv"].includes(tag)) return { glyph: Sheet, tone: "green" };
  if (["archive", "zip", "rar", "7z"].includes(tag)) return { glyph: Archive, tone: "amber" };
  if (["code", "rs", "ts", "tsx", "js", "py", "json", "html", "css"].includes(tag)) return { glyph: Code2, tone: "cyan" };
  if (["pdf"].includes(tag)) return { glyph: FileText, tone: "red" };
  if (["document", "docx", "doc", "txt", "md", "text", "presentation", "pptx"].includes(tag)) return { glyph: FileText, tone: "blue" };
  return { glyph: File, tone: "slate" };
}

/** The part of a name that was typed, in bold. */
function marked(name: string, query: string): ReactNode {
  const at = query ? name.toLowerCase().indexOf(query.toLowerCase()) : -1;
  if (at < 0) return name;
  return (
    <>
      {name.slice(0, at)}
      <b>{name.slice(at, at + query.length)}</b>
      {name.slice(at + query.length)}
    </>
  );
}

/** The letter an app is listed under ("Äpfel" under A, "7-Zip" under #). */
export function letterOf(name: string): string {
  // One letter also where the capital is two ("ß" → "SS", "ﬁ" → "FI"): such a name was lost.
  const first = name.trim().normalize("NFD").replace(/[̀-ͯ]/g, "").charAt(0).toUpperCase().charAt(0);
  return first >= "A" && first <= "Z" ? first : "#";
}

/** Every app under its letter, "#" first, as Windows lists them. */
export function byLetter(apps: readonly DockFound[]): { letter: string; apps: DockFound[] }[] {
  const groups = new Map<string, DockFound[]>();
  for (const app of [...apps].sort((a, b) => COLLATOR.compare(a.name, b.name))) {
    const letter = letterOf(app.name);
    const group = groups.get(letter);
    if (group) group.push(app);
    else groups.set(letter, [app]);
  }
  return LETTERS.filter((letter) => groups.has(letter)).map((letter) => ({ letter, apps: groups.get(letter)! }));
}

/**
 * The item above or below `at` in sections laid out in columns (the tiles six a row, the
 * recent things two): the same column in the next row, into the next section by its share of the
 * width. null: above the first row (back to the field) or below the last.
 */
export function gridStep(sections: readonly { count: number; columns: number }[], at: number, down: boolean): number | null {
  const starts = sections.map((_, index) => sections.slice(0, index).reduce((sum, section) => sum + section.count, 0));
  const index = sections.findIndex((section, i) => at >= starts[i]! && at < starts[i]! + section.count);
  if (index < 0) return null;
  const section = sections[index]!;
  const own = at - starts[index]!;
  const row = Math.floor(own / section.columns);
  const column = own % section.columns;
  const next = row + (down ? 1 : -1);
  if (next >= 0 && next < Math.ceil(section.count / section.columns)) return starts[index]! + Math.min(next * section.columns + column, section.count - 1);
  // Into the section before or after (skipping empty ones), at the same share of the width.
  const share = (column + 0.5) / section.columns;
  for (let other = index + (down ? 1 : -1); other >= 0 && other < sections.length; other += down ? 1 : -1) {
    const target = sections[other]!;
    if (target.count === 0) continue;
    const targetRow = down ? 0 : Math.ceil(target.count / target.columns) - 1;
    const targetColumn = Math.min(Math.floor(share * target.columns), target.columns - 1);
    return starts[other]! + Math.min(targetRow * target.columns + targetColumn, target.count - 1);
  }
  return null;
}

/** "Heute, 14:02", "Gestern, 09:15", "Montag", "12. Dez." */
export function whenText(at: number, now: Date): string {
  const then = new Date(at);
  const time = then.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
  const day = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  const days = Math.round((day(now) - day(then)) / 86_400_000);
  if (days <= 0) return `Heute, ${time}`;
  if (days === 1) return `Gestern, ${time}`;
  if (days < 7) return then.toLocaleDateString("de-DE", { weekday: "long" });
  return then.toLocaleDateString("de-DE", { day: "numeric", month: "short", ...(then.getFullYear() !== now.getFullYear() ? { year: "numeric" } : {}) });
}

/** The results as Windows shows them: the best match, then Apps, Dateien, Einstellungen, NOVA, Web. */
export function resultGroups(found: DockFindings, words: string): { title: string; rows: Row[] }[] {
  const best = found.best === "place" ? found.places[0] : found.best === "file" ? found.files[0] : found.best === "app" ? found.apps[0] : (found.apps[0] ?? found.places[0] ?? found.files[0]);
  const others = (rows: DockFound[]) => rows.filter((row) => row !== best);
  const groups: { title: string; rows: Row[] }[] = [
    { title: "Beste Übereinstimmung", rows: best ? [best] : [] },
    { title: "Apps", rows: others(found.apps) },
    { title: "Dateien", rows: others(found.files) },
    { title: "Einstellungen", rows: others(found.places.filter((place) => place.tag !== "nova")) },
    { title: "NOVA", rows: others(found.places.filter((place) => place.tag === "nova")) },
    { title: "Web", rows: words ? [{ kind: "web", id: words, name: `„${words}“ im Web suchen`, detail: "Google", tag: "", icon: null }] : [] },
  ];
  return groups.filter((group) => group.rows.length > 0);
}

function actsOf(row: Row, canPin: boolean): Act[] {
  if (row.kind === "file") return ["open", "folder"];
  // A dock app just taken off has no Start menu entry to pin again by (Rust refuses it).
  if (isApp(row) && canPin && (row.kind === "app" || row.pinned)) return ["open", row.pinned ? "unpin" : "pin"];
  return ["open"];
}

function actLabel(act: Act, row: Row): string {
  if (act === "folder") return "Speicherort öffnen";
  if (act === "pin") return "An Dock anheften";
  if (act === "unpin") return "Vom Dock lösen";
  return row.kind === "web" ? "Im Browser suchen" : "Öffnen";
}

function ActGlyph({ act }: { act: Act }) {
  const Glyph = act === "folder" ? FolderOpen : act === "pin" ? Pin : act === "unpin" ? PinOff : ExternalLink;
  return <Glyph size={15} aria-hidden />;
}

/** What a result is, in a few words. */
function kindLine(row: Row): string {
  if (row.kind === "web") return "Websuche mit Google";
  if (row.kind === "place") return row.tag === "nova" ? "Seite in NOVA" : "Windows-Einstellung";
  if (row.kind === "file") return row.tag ? `Datei · ${row.tag.toUpperCase()}` : "Datei";
  return row.pinned ? "App · im Dock" : "App";
}

const optionId = (index: number) => `nova-search-o-${index}`;

// ---------------------------------------------------------------------------
// Parts
// ---------------------------------------------------------------------------

/** A result's symbol: the app's icon (its first letter until it is there), a file's kind, a setting. */
function Glyph({ row, icon, size = "m" }: { row: Row; icon: string | null; size?: "m" | "l" }) {
  const px = size === "l" ? 30 : 17;
  if (isApp(row)) {
    return (
      <span className="nova-search-glyph" data-kind="app" data-size={size}>
        {icon ? <img src={icon} alt="" draggable={false} /> : <span className="nova-search-monogram">{row.name.trim().charAt(0).toUpperCase() || <AppWindow size={px} />}</span>}
      </span>
    );
  }
  if (row.kind === "file") {
    const { glyph: FileGlyph, tone } = fileLook(row.tag);
    return (
      <span className="nova-search-glyph" data-kind="file" data-tone={tone} data-size={size}>
        <FileGlyph size={px} aria-hidden />
      </span>
    );
  }
  return (
    <span className="nova-search-glyph" data-kind={row.kind} data-size={size}>
      {row.kind === "web" ? <Globe size={px} aria-hidden /> : row.tag === "nova" ? <NovaMark size={Math.round(px * 1.25)} /> : <SettingsIcon size={px + 1} aria-hidden />}
    </span>
  );
}

const stay = (event: MouseEvent) => event.preventDefault();

/**
 * The dock's start panel and search, like Windows 11's Start: a big field, the dock's apps and the
 * ones used most as tiles, what was opened last, every app from A to Z; typed words find apps,
 * files, Windows' settings, NOVA's pages and the web, the best match large beside the rest. Arrow
 * keys, Enter (Shift+Enter: a file's folder), the context-menu key and Escape everywhere; the mouse
 * too (a right-click on an app pins it to the dock). It takes the keyboard while open (the dock
 * otherwise never does) and lets what it opened have it afterwards. Opens only by the ids Rust gave.
 */
export function DockFind({
  onFind,
  onOpen,
  keyboard,
  onClose,
  more,
  side = "bottom",
}: {
  onFind: (query: string) => Promise<DockFindings>;
  onOpen: (kind: Row["kind"] | "folder", id: string) => void;
  keyboard: (on: boolean, back?: boolean) => void;
  onClose: () => void;
  /** The start view, icons, pinning and power (dock/find.rs); see `NATIVE_DOCK_FIND`. */
  more?: DockFindMore;
  /** The dock's edge: the panel rises from it. */
  side?: "bottom" | "left" | "right";
}) {
  useSyncExternalStore(subscribe, readVersion, readVersion);
  const home = more ? store.home : null;
  const [query, setQuery] = useState("");
  // The findings and the words they are for: Enter waits until they fit what is typed.
  const [answer, setAnswer] = useState<{ query: string; found: DockFindings }>({ query: "\u0000", found: NONE });
  const [view, setView] = useState<View>("home");
  const [selected, setSelected] = useState(-1);
  const [menu, setMenu] = useState<{ row: Row; x: number; y: number; at: number } | null>(null);
  const [letters, setLetters] = useState<number | null>(null);
  const [powerMenu, setPowerMenu] = useState<number | null>(null);
  const [arming, setArming] = useState<"restart" | "shutdown" | null>(null);
  const [plannedHere, setPlannedHere] = useState<DockPlanned | null | undefined>(undefined);
  const [notice, setNotice] = useState<string | null>(null);
  const [page, setPage] = useState(0);
  const [tick, setTick] = useState(() => Date.now());
  const root = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const tilesBox = useRef<HTMLDivElement>(null);
  const asked = useRef(0);
  // Enter came before the answer: for these words.
  const pendingEnter = useRef<string | null>(null);
  const byKeys = useRef(false);
  const words = query.trim();
  const typing = words.length > 0;

  // The keyboard: asked for at once; the field gets it as soon as the window has it.
  useEffect(() => {
    keyboard(true);
    const focus = () => field.current?.focus();
    focus();
    const again = setTimeout(focus, 120);
    window.addEventListener("focus", focus);
    return () => {
      clearTimeout(again);
      window.removeEventListener("focus", focus);
    };
  }, [keyboard]);

  // The start view, fresh each time (what it had shows meanwhile), and its icons.
  useEffect(() => {
    if (!more) return;
    let alive = true;
    void refreshDockFindHome(more).then((fresh) => {
      if (alive && fresh) void loadDockFindIcons(more, appIds([...fresh.pinned, ...fresh.recent]));
    });
    return () => {
      alive = false;
    };
  }, [more]);
  useEffect(() => {
    if (more && view === "all" && home) void loadDockFindIcons(more, appIds(home.all));
  }, [more, view, home]);

  // The search (without the start view's data: also for nothing typed, the files opened last).
  useEffect(() => {
    // Every change, also to nothing typed: an answer still on its way for older words is dropped.
    const turn = ++asked.current;
    if (!words && more) return;
    const timer = setTimeout(
      () => {
        onFind(query).then(
          (found) => {
            if (turn !== asked.current) return;
            setAnswer({ query, found });
            if (query.trim()) setSelected(0);
          },
          () => turn === asked.current && setAnswer({ query, found: NONE }),
        );
      },
      query ? 110 : 0,
    );
    return () => clearTimeout(timer);
  }, [query, words, onFind, more]);

  // A new view starts without a choice (the results with the best match).
  useEffect(() => {
    setSelected(typing ? 0 : -1);
    setMenu(null);
    setLetters(null);
  }, [typing, view]);

  // The countdown of a planned shutdown (it stops at 0: the panel isn't drawn anew every second).
  const planned = plannedHere === undefined ? (home?.power ?? null) : plannedHere;
  const left = planned ? Math.ceil((planned.at - tick) / 1000) : 0;
  const counting = left > 0;
  useEffect(() => {
    if (!counting) return;
    const timer = setInterval(() => setTick(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [counting]);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), 4500);
    return () => clearTimeout(timer);
  }, [notice]);
  // The second click counts only for a while: much later, a click asks again.
  useEffect(() => {
    if (!arming) return;
    const timer = setTimeout(() => setArming(null), ARMED_MS);
    return () => clearTimeout(timer);
  }, [arming]);

  const groups = useMemo(() => resultGroups(answer.found, words), [answer.found, words]);
  const rows = useMemo(() => groups.flatMap((group) => group.rows), [groups]);
  const allGroups = useMemo(() => byLetter(home?.all ?? []), [home?.all]);
  const allApps = useMemo(() => allGroups.flatMap((group) => group.apps), [allGroups]);
  const tiles = home?.pinned ?? [];
  const recent: Row[] = more ? (home?.recent ?? []) : answer.query.trim() === "" ? answer.found.files : [];
  const homeRecent = recent.slice(0, HOME_RECENT);
  const items: Row[] = typing ? rows : view === "all" ? allApps : view === "recent" ? recent : [...tiles, ...homeRecent];
  const sections = typing
    ? [{ count: rows.length, columns: 1 }]
    : view === "all"
      ? allGroups.map((group) => ({ count: group.apps.length, columns: 2 }))
      : view === "recent"
        ? [{ count: recent.length, columns: 2 }]
        : [
            { count: tiles.length, columns: COLUMNS },
            { count: homeRecent.length, columns: 2 },
          ];
  const now = new Date();
  const canPin = Boolean(more?.pin);
  const iconOf = (row: Row) => row.icon ?? store.icons.get(row.id) ?? null;
  const current = selected >= 0 ? items[selected] : undefined;

  // What the keys chose comes into sight (what the pointer chose is in sight).
  useLayoutEffect(() => {
    if (!byKeys.current || selected < 0) return;
    byKeys.current = false;
    root.current?.querySelector<HTMLElement>(`#${optionId(selected)}`)?.scrollIntoView?.({ block: "nearest" });
  }, [selected]);

  const choose = (index: number) => {
    byKeys.current = true;
    setSelected(index);
  };
  const hover = (index: number) => {
    if (index !== selected) setSelected(index);
  };

  const open = (row: Row, folder = false) => {
    onOpen(folder ? "folder" : row.kind, row.id);
    // What was opened takes the keyboard; the window before doesn't get it back over it.
    keyboard(false, false);
    onClose();
  };
  const togglePin = async (row: Row) => {
    if (!more?.pin || !isApp(row)) return;
    const keep = !row.pinned;
    const patch = (on: boolean) => {
      const set = (list: DockFound[]) => list.map((found) => (found.id === row.id ? { ...found, pinned: on } : found));
      if (store.home) store.home = { ...store.home, pinned: set(store.home.pinned), recent: set(store.home.recent), all: set(store.home.all) };
      setAnswer((now) => ({ ...now, found: { ...now.found, apps: set(now.found.apps) } }));
      changed();
    };
    patch(keep);
    try {
      await more.pin(row.kind as "app" | "pin", row.id, keep);
      setNotice(keep ? `${row.name} ist jetzt im Dock.` : `${row.name} ist nicht mehr im Dock.`);
      // A start view on its way now is from before the pin: another follows.
      void refreshDockFindHome(more, true);
    } catch (error) {
      patch(!keep);
      setNotice(error instanceof Error ? error.message : String(error));
    }
  };
  const closeMenus = () => {
    setMenu(null);
    setPowerMenu(null);
    setArming(null);
  };
  const act = (row: Row, what: Act) => {
    setMenu(null);
    if (what === "open") open(row);
    else if (what === "folder") open(row, true);
    else void togglePin(row);
  };
  const openMenu = (row: Row, x: number, y: number) => {
    if (actsOf(row, canPin).length < 2) return;
    const panel = root.current;
    const box = panel?.getBoundingClientRect();
    // The dock may be zoomed to fit (and the card grows in): the pointer is in screen pixels,
    // the menu is placed in the panel's own.
    const zoom = box?.width && panel?.offsetWidth ? box.width / panel.offsetWidth : 1;
    const width = panel?.offsetWidth || 640;
    const height = panel?.offsetHeight || 460;
    setPowerMenu(null);
    setMenu({ row, x: Math.max(8, Math.min((x - (box?.left ?? 0)) / zoom, width - 208)), y: Math.max(8, Math.min((y - (box?.top ?? 0)) / zoom, height - 96)), at: 0 });
  };
  const onContext = (event: MouseEvent, row: Row, index: number) => {
    event.preventDefault();
    event.stopPropagation();
    setSelected(index);
    openMenu(row, event.clientX, event.clientY);
  };
  const setPlanned = (next: DockPlanned | null) => {
    setPlannedHere(next);
    // The start view knows it too: opened again, the panel shows it at once (not the old state).
    if (store.home) {
      store.home = { ...store.home, power: next };
      changed();
    }
  };
  const runPower = async (action: Exclude<DockPowerAction, "cancel">) => {
    if (!more?.power) return;
    if ((action === "restart" || action === "shutdown") && arming !== action) {
      setArming(action);
      setPowerMenu(action === "restart" ? 2 : 3);
      return;
    }
    setPowerMenu(null);
    setArming(null);
    if (action === "lock" || action === "sleep") {
      onClose();
      void more.power(action).catch(() => {});
      return;
    }
    try {
      const at = await more.power(action);
      if (at) {
        setTick(Date.now());
        setPlanned({ at, action });
      }
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    }
  };
  const cancelPower = async () => {
    try {
      await more?.power?.("cancel");
      setPlanned(null);
      setNotice("Abgebrochen – der PC bleibt an.");
    } catch (error) {
      setNotice(error instanceof Error ? error.message : String(error));
    }
  };
  const jumpTo = (letter: string) => {
    const group = allGroups.findIndex((g) => g.letter === letter);
    // A letter without apps (Enter on it): the choice stays open.
    if (group < 0) return;
    setLetters(null);
    const first = allGroups.slice(0, group).reduce((sum, g) => sum + g.apps.length, 0);
    // To the group's top, not to its letter: a group above the view has its letter stuck at its
    // end, and the jump back would show its last apps only.
    const heading = root.current?.querySelector<HTMLElement>(`[data-letter="${letter}"]`);
    (heading?.closest<HTMLElement>(".nova-search-letter-group") ?? heading)?.scrollIntoView?.({ block: "start" });
    setSelected(first);
  };
  const showPage = (next: number) => {
    const box = tilesBox.current;
    box?.scrollTo?.({ top: next * box.clientHeight, behavior: "smooth" });
    setPage(next);
  };

  const POWER: { action: Exclude<DockPowerAction, "cancel">; label: string; glyph: typeof Lock }[] = [
    { action: "lock", label: "Sperren", glyph: Lock },
    { action: "sleep", label: "Energie sparen", glyph: Moon },
    { action: "restart", label: arming === "restart" ? "Wirklich neu starten?" : "Neu starten", glyph: RotateCcw },
    { action: "shutdown", label: arming === "shutdown" ? "Wirklich herunterfahren?" : "Herunterfahren", glyph: PowerIcon },
  ];

  const onKey = (event: KeyboardEvent<HTMLDivElement>) => {
    const key = event.key;
    const arrows = key === "ArrowDown" || key === "ArrowUp" || key === "ArrowLeft" || key === "ArrowRight";
    // An Escape the panel handles itself (a menu, the letters, back to the start) doesn't reach
    // the dock, which closes every card on Escape.
    if (key === "Escape" && (menu || powerMenu !== null || letters !== null || (!typing && view !== "home"))) event.stopPropagation();
    // What lies over the panel first: the context menu, the power menu, the letters.
    if (menu) {
      const acts = actsOf(menu.row, canPin);
      if (arrows || key === "Enter" || key === "Escape" || key === "Tab") event.preventDefault();
      if (key === "ArrowDown" || key === "ArrowUp") setMenu({ ...menu, at: (menu.at + (key === "ArrowDown" ? 1 : acts.length - 1)) % acts.length });
      else if (key === "Enter") act(menu.row, acts[menu.at]!);
      else if (key === "Escape" || key === "Tab") setMenu(null);
      return;
    }
    if (powerMenu !== null) {
      if (arrows || key === "Enter" || key === "Escape" || key === " ") event.preventDefault();
      if (key === "ArrowDown" || key === "ArrowUp") {
        setArming(null);
        setPowerMenu((powerMenu + (key === "ArrowDown" ? 1 : POWER.length - 1)) % POWER.length);
      } else if (key === "Enter" || key === " ") void runPower(POWER[powerMenu]!.action);
      else if (key === "Escape") {
        setPowerMenu(null);
        setArming(null);
        field.current?.focus();
      }
      return;
    }
    if (letters !== null) {
      if (arrows || key === "Enter" || key === "Escape") event.preventDefault();
      if (key === "ArrowLeft") setLetters(Math.max(0, letters - 1));
      else if (key === "ArrowRight") setLetters(Math.min(LETTERS.length - 1, letters + 1));
      else if (key === "ArrowDown" || key === "ArrowUp") setLetters(gridStep([{ count: LETTERS.length, columns: LETTER_COLUMNS }], letters, key === "ArrowDown") ?? letters);
      else if (key === "Enter") jumpTo(LETTERS[letters]!);
      else if (key === "Escape") setLetters(null);
      return;
    }
    if (key === "Escape") {
      event.preventDefault();
      if (!typing && view !== "home") setView("home");
      else onClose();
      return;
    }
    if (event.target !== field.current) {
      // A letter typed while a button has the focus goes into the field.
      if (key.length === 1 && !event.ctrlKey && !event.altKey && !event.metaKey && key !== " ") field.current?.focus();
      return;
    }
    if (key === "ArrowDown" || key === "ArrowUp" || ((key === "ArrowLeft" || key === "ArrowRight") && !typing && selected >= 0)) {
      event.preventDefault();
      const count = items.length;
      if (!count) return;
      if (typing) {
        if (key === "ArrowDown" || key === "ArrowUp") choose((selected + (key === "ArrowDown" ? 1 : count - 1)) % count);
        return;
      }
      if (selected < 0) {
        if (key === "ArrowDown") choose(0);
        return;
      }
      if (key === "ArrowLeft") choose(Math.max(0, selected - 1));
      else if (key === "ArrowRight") choose(Math.min(count - 1, selected + 1));
      else {
        const next = gridStep(sections, selected, key === "ArrowDown");
        if (next !== null) choose(next);
        else if (key === "ArrowUp") setSelected(-1);
      }
    } else if (key === "Enter") {
      event.preventDefault();
      if (typing && answer.query !== query) {
        pendingEnter.current = query;
        return;
      }
      if (current) open(current, event.shiftKey && current.kind === "file");
    } else if (key === "ContextMenu" || (key === "F10" && event.shiftKey)) {
      event.preventDefault();
      const node = current && root.current?.querySelector<HTMLElement>(`#${optionId(selected)}`);
      if (!current || !node) return;
      const box = node.getBoundingClientRect();
      openMenu(current, box.left + Math.min(box.width / 2, 60), box.top + box.height / 2);
    }
  };

  // Enter before the answer for the typed words was there: the first of that answer opens.
  useEffect(() => {
    const pending = pendingEnter.current;
    if (pending === null) return;
    // Typed on (or the field emptied) after Enter: that Enter is off; it never opens later words' first.
    if (pending !== query) {
      pendingEnter.current = null;
      return;
    }
    if (answer.query !== query) return;
    pendingEnter.current = null;
    const first = rows[0];
    if (first) open(first);
    // open only calls the props and closes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [answer, query, rows]);

  // ---------------- parts that need the panel's state

  const option = (row: Row, index: number, className: string, content: ReactNode, extra?: Record<string, unknown>) => (
    <div
      key={`${row.kind}-${row.id}`}
      id={optionId(index)}
      role="option"
      aria-selected={index === selected}
      data-at={index}
      className={className}
      title={row.kind === "file" ? `${row.name}\n${row.detail}` : row.name}
      onMouseDown={stay}
      onPointerMove={() => hover(index)}
      // With a menu open, a click elsewhere only closes it.
      onClick={() => (menu || powerMenu !== null ? closeMenus() : open(row))}
      onContextMenu={(event) => onContext(event, row, index)}
      {...extra}
    >
      {content}
    </div>
  );
  const itemRow = (row: Row, index: number, withDetail: boolean) =>
    option(
      row,
      index,
      "nova-search-item",
      <>
        <Glyph row={row} icon={iconOf(row)} />
        <span className="nova-search-text">
          <span className="nova-search-name">{row.name}</span>
          {withDetail && <span className="nova-search-detail">{row.at ? whenText(row.at, now) : row.kind === "file" ? row.detail : kindLine(row)}</span>}
        </span>
      </>,
    );
  const head = (title: string, button?: { label: string; onClick: () => void; back?: boolean }) => (
    <div className="nova-search-head">
      {button?.back && (
        <button type="button" className="nova-search-pill" onMouseDown={stay} onClick={button.onClick}>
          <ChevronLeft size={14} aria-hidden />
          {button.label}
        </button>
      )}
      <span className="nova-search-head-title">{title}</span>
      {button && !button.back && (
        <button type="button" className="nova-search-pill" onMouseDown={stay} onClick={button.onClick}>
          {button.label}
          <ChevronRight size={14} aria-hidden />
        </button>
      )}
    </div>
  );

  let body: ReactNode;
  let lists: string[] = [];
  if (typing) {
    lists = ["nova-search-results"];
    const shown = current ?? rows[0];
    body = (
      <div className="nova-search-found" key="found">
        {shown ? (
          <aside className="nova-search-hero" key={`${shown.kind}-${shown.id}`}>
            <span className="nova-search-caption">{shown === rows[0] && groups[0]?.title === "Beste Übereinstimmung" ? "Beste Übereinstimmung" : (groups.find((g) => g.rows.includes(shown))?.title ?? "")}</span>
            <Glyph row={shown} icon={iconOf(shown)} size="l" />
            <strong className="nova-search-hero-name">{shown.kind === "web" ? `„${shown.id}“` : shown.name}</strong>
            <span className="nova-search-hero-kind">{kindLine(shown)}</span>
            {shown.kind === "file" && shown.detail && (
              <span className="nova-search-hero-path" title={shown.detail}>
                {shown.detail}
              </span>
            )}
            <div className="nova-search-acts">
              {actsOf(shown, canPin).map((what, index) => (
                <button key={what} type="button" className="nova-search-act" data-main={index === 0 || undefined} onMouseDown={stay} onClick={() => act(shown, what)}>
                  <ActGlyph act={what} />
                  {actLabel(what, shown)}
                  {what === "folder" && <kbd>⇧ Enter</kbd>}
                </button>
              ))}
            </div>
          </aside>
        ) : (
          <aside className="nova-search-hero" data-empty>
            <Search size={26} aria-hidden />
            <span className="nova-search-hero-kind">Suche läuft …</span>
          </aside>
        )}
        <div className="nova-search-list" id="nova-search-results" role="listbox" aria-label="Ergebnisse">
          {groups.map((group) => (
            <div className="nova-search-group" key={group.title} role="group" aria-label={group.title}>
              <span className="nova-search-group-title">{group.title}</span>
              {group.rows.map((row) => {
                const index = rows.indexOf(row);
                return option(
                  row,
                  index,
                  "nova-search-row",
                  <>
                    <Glyph row={row} icon={iconOf(row)} />
                    <span className="nova-search-text">
                      <span className="nova-search-name">{row.kind === "web" ? row.name : marked(row.name, words)}</span>
                      {row.kind !== "web" && <span className="nova-search-detail">{row.kind === "file" ? row.detail : kindLine(row)}</span>}
                    </span>
                    {index === selected && <ChevronRight size={15} className="nova-search-go" aria-hidden />}
                  </>,
                );
              })}
            </div>
          ))}
        </div>
      </div>
    );
  } else if (view === "all") {
    lists = ["nova-search-all"];
    let index = 0;
    body = (
      <div className="nova-search-view" data-view="all" key="all">
        {head(`Alle Apps · ${allApps.length}`, { label: "Zurück", onClick: () => setView("home"), back: true })}
        <div className="nova-search-scroll" id="nova-search-all" role="listbox" aria-label="Alle Apps">
          {allGroups.map((group) => (
            <div className="nova-search-letter-group" key={group.letter} role="group" aria-label={group.letter}>
              <button type="button" className="nova-search-letter" data-letter={group.letter} onMouseDown={stay} onClick={() => setLetters(LETTERS.indexOf(group.letter))} title="Zu einem Buchstaben springen">
                {group.letter}
              </button>
              <div className="nova-search-pair">{group.apps.map((app) => itemRow(app, index++, false))}</div>
            </div>
          ))}
          {allApps.length === 0 && <p className="nova-search-empty">{home ? "NOVA findet im Startmenü keine Apps." : "Die Apps werden gelesen …"}</p>}
        </div>
        {letters !== null && (
          <div className="nova-search-letters" role="dialog" aria-label="Zu einem Buchstaben springen" onMouseDown={stay} onClick={(event) => event.target === event.currentTarget && setLetters(null)}>
            {LETTERS.map((letter, at) => {
              const there = allGroups.some((g) => g.letter === letter);
              return (
                <button key={letter} type="button" className="nova-search-letter-pick" data-on={at === letters || undefined} disabled={!there} onClick={() => jumpTo(letter)} onPointerMove={() => there && setLetters(at)}>
                  {letter}
                </button>
              );
            })}
          </div>
        )}
      </div>
    );
  } else if (view === "recent") {
    lists = ["nova-search-recent-all"];
    body = (
      <div className="nova-search-view" data-view="recent" key="recent">
        {head("Empfohlen", { label: "Zurück", onClick: () => setView("home"), back: true })}
        <div className="nova-search-scroll" id="nova-search-recent-all" role="listbox" aria-label="Empfohlen">
          <div className="nova-search-pair">{recent.map((row, index) => itemRow(row, index, true))}</div>
        </div>
      </div>
    );
  } else {
    const pages = Math.ceil(tiles.length / PAGE);
    lists = [...(more ? ["nova-search-tiles"] : []), "nova-search-recent"];
    body = (
      <div className="nova-search-view" data-view="home" key="home">
        {more && (
          <>
            {head("Angeheftet", home && home.all.length > 0 ? { label: "Alle Apps", onClick: () => setView("all") } : undefined)}
            <div className="nova-search-tiles-wrap">
              <div
                ref={tilesBox}
                className="nova-search-tiles"
                id="nova-search-tiles"
                role="listbox"
                aria-label="Angeheftet"
                data-paged={pages > 1 || undefined}
                onScroll={(event) => {
                  const box = event.currentTarget;
                  if (box.clientHeight) setPage(Math.round(box.scrollTop / box.clientHeight));
                }}
              >
                {home
                  ? tiles.map((row, index) =>
                      option(
                        row,
                        index,
                        "nova-search-tile",
                        <>
                          <Glyph row={row} icon={iconOf(row)} size="l" />
                          <span className="nova-search-tile-name">{row.name}</span>
                        </>,
                        { "data-page-start": index % PAGE === 0 || undefined },
                      ),
                    )
                  : Array.from({ length: 12 }, (_, index) => <span key={index} className="nova-search-tile" data-ghost aria-hidden />)}
                {/* The last page full too, so it scrolls to its start like the others. */}
                {pages > 1 && Array.from({ length: pages * PAGE - tiles.length }, (_, index) => <span key={`rest-${index}`} aria-hidden />)}
              </div>
              {pages > 1 && (
                <div className="nova-search-dots" role="tablist" aria-label="Seiten">
                  {Array.from({ length: pages }, (_, at) => (
                    <button key={at} type="button" role="tab" aria-selected={at === page} aria-label={`Seite ${at + 1}`} className="nova-search-dot" onMouseDown={stay} onClick={() => showPage(at)} />
                  ))}
                </div>
              )}
            </div>
          </>
        )}
        {head(more ? "Empfohlen" : "Zuletzt geöffnet", recent.length > HOME_RECENT ? { label: "Mehr", onClick: () => setView("recent") } : undefined)}
        <div className="nova-search-pair" id="nova-search-recent" role="listbox" aria-label="Empfohlen">
          {homeRecent.map((row, index) => itemRow(row, tiles.length + index, true))}
        </div>
        {homeRecent.length === 0 && <p className="nova-search-empty">{more ? "Was du öffnest, taucht hier auf." : "Tippe los: Apps, Dateien, Windows-Einstellungen und NOVAs Seiten – ohne Windows-Suche."}</p>}
      </div>
    );
  }

  const name = home?.name?.trim() || null;
  const footMiddle = planned && left > 0 ? (
    <span className="nova-search-planned" role="status">
      {planned.action === "restart" ? "Neustart" : "Herunterfahren"} in {Math.floor(left / 60)}:{String(left % 60).padStart(2, "0")}
      <button type="button" className="nova-search-pill" onMouseDown={stay} onClick={() => void cancelPower()}>
        Abbrechen
      </button>
    </span>
  ) : notice ? (
    <span className="nova-search-notice" role="status">
      {notice}
    </span>
  ) : typing ? (
    <span className="nova-search-keys" aria-hidden>
      <kbd>↑</kbd>
      <kbd>↓</kbd> wählen · <kbd>Enter</kbd> öffnen · <kbd>Esc</kbd> schließen
    </span>
  ) : null;

  return (
    <div ref={root} className="nova-search" data-side={side} onKeyDown={onKey} onClick={closeMenus}>
      <div className="nova-search-top">
        <label className="nova-search-field">
          <Search size={18} aria-hidden />
          <input
            ref={field}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              if (event.target.value.trim()) setView("home");
            }}
            placeholder="Apps, Dateien, Einstellungen suchen …"
            aria-label="Suchen"
            role="combobox"
            aria-expanded={items.length > 0}
            aria-controls={lists.join(" ")}
            aria-activedescendant={selected >= 0 && selected < items.length ? optionId(selected) : undefined}
            spellCheck={false}
            autoComplete="off"
          />
          {query && (
            <button type="button" className="nova-search-clear" aria-label="Leeren" onMouseDown={stay} onClick={() => setQuery("")}>
              <X size={15} aria-hidden />
            </button>
          )}
        </label>
      </div>
      <div className="nova-search-body">{body}</div>
      <footer className="nova-search-foot">
        <button type="button" className="nova-search-me" onMouseDown={stay} onClick={() => open({ kind: "place", id: "nova-settings", name: "NOVA – Einstellungen", detail: "", tag: "nova", icon: null })} title="Deinen Namen und mehr in NOVA einstellen">
          <span className="nova-search-avatar" aria-hidden>
            {name ? name.charAt(0).toUpperCase() : <User size={15} />}
          </span>
          <span className="nova-search-me-name">{name ?? "Name festlegen"}</span>
        </button>
        <span className="nova-search-foot-middle">{footMiddle}</span>
        {more?.power && (
          <button
            type="button"
            className="nova-search-power"
            aria-label="Ein/Aus"
            aria-haspopup="menu"
            aria-expanded={powerMenu !== null}
            title="Sperren, Energie sparen, Neu starten, Herunterfahren"
            onClick={(event) => {
              event.stopPropagation();
              setMenu(null);
              setArming(null);
              setPowerMenu(powerMenu === null ? 0 : null);
            }}
          >
            <PowerIcon size={18} aria-hidden />
          </button>
        )}
      </footer>
      {powerMenu !== null && (
        <div className="nova-search-menu" data-power role="menu" aria-label="Ein/Aus" onMouseDown={stay} onClick={(event) => event.stopPropagation()}>
          {POWER.map((item, at) => (
            <button
              key={item.action}
              type="button"
              role="menuitem"
              className="nova-search-menu-item"
              data-on={at === powerMenu || undefined}
              data-arming={arming === item.action || undefined}
              onPointerMove={() => at !== powerMenu && (setPowerMenu(at), arming !== item.action && setArming(null))}
              onClick={() => void runPower(item.action)}
            >
              <item.glyph size={15} aria-hidden />
              <span className="nova-search-menu-text">
                {item.label}
                {arming === item.action && <small>Nochmal klicken · offene Programme schließen in 30 s</small>}
              </span>
            </button>
          ))}
        </div>
      )}
      {menu && (
        <div className="nova-search-menu" role="menu" aria-label={menu.row.name} style={{ left: menu.x, top: menu.y } as CSSProperties} onMouseDown={stay} onClick={(event) => event.stopPropagation()}>
          {actsOf(menu.row, canPin).map((what, at) => (
            <button key={what} type="button" role="menuitem" className="nova-search-menu-item" data-on={at === menu.at || undefined} onPointerMove={() => at !== menu.at && setMenu({ ...menu, at })} onClick={() => act(menu.row, what)}>
              <ActGlyph act={what} />
              <span className="nova-search-menu-text">{actLabel(what, menu.row)}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
