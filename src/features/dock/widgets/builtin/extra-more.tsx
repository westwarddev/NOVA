import { useQuery } from "@tanstack/react-query";
import { AlarmClock, AlarmClockOff, BellRing, Check, ClipboardPaste, Copy, Eye, EyeOff, Folder, FolderOpen, FolderPlus, Gamepad2, Images, Link, MessagesSquare, Pencil, Plus, QrCode, ScanLine, Wifi, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { useDockSystem } from "../context";
import { Btn, CardHead, Chips, Ring, Stepper, TileBox } from "../kit";
import { alertWidget, chime, clearWidgetAlert, useNow, useWidgetData } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import { agoWords, DAY, HOUR, MINUTE, TileButton } from "./extra";
import "./extra.css";

// The fifth wave, part two: everyday helpers. Screenshots (the newest, copied with a click),
// Ordner (favourite folders), QR-Code (a link or the WLAN for the phone), Spielzeit (what NOVA
// saw you play) and Wecker (alarms with snooze while NOVA runs). Rust: dock/extras.rs.

const errorText = (error: unknown, fallback: string) => (error instanceof Error && error.message ? error.message : typeof error === "string" && error ? error : fallback);
const hueOf = (name: string) => [...name].reduce((h, ch) => (h * 31 + ch.charCodeAt(0)) % 360, 17);
const clockText = (at: number) => new Date(at).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });

// ===========================================================================
// Screenshots: the newest from Windows' screenshots folder
// ===========================================================================

export interface Shot {
  id: string;
  name: string;
  at: number;
  bytes: number;
  width: number | null;
  height: number | null;
  thumb: string | null;
  copyable: boolean;
}
export interface Shots {
  found: boolean;
  shots: Shot[];
}
interface ShotsData {
  /** The newest screenshot's time when the card was last open (newer ones get a dot). */
  seen: number;
}

/** A made-up screenshot for the gallery: a wallpaper and a window or two. */
function sampleThumb(hue: number, layout: number): string {
  const window = layout % 2 ? `<rect x="22" y="13" width="116" height="62" rx="5" fill="#10131a" opacity="0.9"/><rect x="22" y="13" width="116" height="9" rx="4" fill="#fff" opacity="0.16"/><rect x="30" y="30" width="44" height="5" rx="2" fill="#fff" opacity="0.6"/><rect x="30" y="40" width="70" height="4" rx="2" fill="#fff" opacity="0.25"/><rect x="30" y="48" width="58" height="4" rx="2" fill="#fff" opacity="0.25"/><rect x="104" y="30" width="26" height="36" rx="3" fill="hsl(${hue} 80% 65%)" opacity="0.85"/>` : `<rect x="12" y="10" width="86" height="56" rx="5" fill="#10131a" opacity="0.9"/><rect x="12" y="10" width="86" height="9" rx="4" fill="#fff" opacity="0.16"/><circle cx="55" cy="42" r="13" fill="hsl(${(hue + 40) % 360} 85% 62%)" opacity="0.9"/><rect x="88" y="34" width="60" height="44" rx="5" fill="#f4f6fb" opacity="0.92"/><rect x="95" y="43" width="34" height="4" rx="2" fill="#10131a" opacity="0.5"/><rect x="95" y="51" width="44" height="4" rx="2" fill="#10131a" opacity="0.25"/>`;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 90"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue} 70% 52%)"/><stop offset="1" stop-color="hsl(${(hue + 70) % 360} 60% 28%)"/></linearGradient></defs><rect width="160" height="90" fill="url(#g)"/>${window}</svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

export function sampleShots(now: number): Shots {
  const made = [3, 47, 180, 26 * 60, 27 * 60, 50 * 60, 3 * 24 * 60, 4 * 24 * 60];
  return {
    found: true,
    shots: made.map((minutes, i) => {
      const at = now - minutes * MINUTE;
      const stamp = new Date(at);
      const name = `Screenshot ${stamp.getFullYear()}-${String(stamp.getMonth() + 1).padStart(2, "0")}-${String(stamp.getDate()).padStart(2, "0")} ${String(stamp.getHours()).padStart(2, "0")}${String(stamp.getMinutes()).padStart(2, "0")}${String(10 + i).padStart(2, "0")}.png`;
      return { id: `sample-${i}`, name, at, bytes: (180 + i * 97) * 1024, width: 2560, height: 1440, thumb: sampleThumb([220, 280, 150, 20, 330, 190, 40, 260][i]!, i), copyable: true };
    }),
  };
}

/** "182 KB", "1,4 MB". */
export function fileSize(bytes: number): string {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / 1024 / 1024).toLocaleString("de-DE", { maximumFractionDigits: 1 })} MB`;
}

const SHOTS_KEY = ["dock", "shots"];

/** The newest screenshots; the tile asks only for the few it shows (every thumbnail is some 15 KB). */
function useShots(preview: boolean, open: boolean, most?: number): Shots | undefined {
  const query = useQuery({ queryKey: most ? [...SHOTS_KEY, most] : SHOTS_KEY, queryFn: () => callNative<Shots>("dock_extras_shots", most ? { most } : {}), enabled: !preview && isDesktop(), refetchInterval: open ? 6000 : 45_000, retry: false });
  return preview ? sampleShots(Date.now()) : query.data;
}

function shotAction(action: "open" | "reveal" | "copy" | "folder" | "take", id?: string): Promise<void> {
  return callNative<void>("dock_extras_shot", { action, id: id ?? null });
}

/** The picture opens in NOVA's Discord tab, to look at, black out and send from there. */
const shotToDiscord = (id: string): Promise<void> => callNative<void>("dock_discord_shot", { id });

function ShotsTile({ widget, preview, size }: DockWidgetProps) {
  const shots = useShots(preview, false, size === "l" ? 3 : 1);
  const [data] = useWidgetData<ShotsData>(widget.id, { seen: 0 }, !preview);
  const now = useNow(60_000);
  const newest = shots?.shots[0] ?? null;
  const fresh = !preview && newest !== null && newest.at > (data.seen ?? 0) && data.seen > 0;
  const take = () => void shotAction("take").catch(() => {});
  return (
    <TileBox className="nova-w-shots" tone={newest ? undefined : "idle"}>
      {size === "l" && shots && shots.shots.length > 1 ? (
        <span className="nova-w-shots-fan" aria-hidden>
          {shots.shots.slice(0, 3).map((shot, i) => (
            <span key={shot.id} className="nova-w-shots-thumb" style={{ "--i": i } as CSSProperties}>
              {shot.thumb && <img src={shot.thumb} alt="" draggable={false} />}
            </span>
          ))}
        </span>
      ) : (
        <span className="nova-w-shots-thumb nova-w-shots-main">
          {newest?.thumb ? <img src={newest.thumb} alt="" draggable={false} /> : <Images size="1.2em" />}
        </span>
      )}
      {fresh && <i className="nova-w-shots-new" aria-label="neuer Screenshot" />}
      {size !== "s" && (
        <span className="nova-w-stack">
          {/* Mid-sized, beside the picture, "Screenshot" doesn't fit: the time it was taken does. */}
          <b className="nova-w-mid">{newest ? (size === "m" ? clockText(newest.at) : "Screenshot") : size === "m" ? "Keine" : "Screenshots"}</b>
          <span className="nova-w-small">{newest ? agoWords(newest.at, now) : size === "m" ? "Screenshots" : "noch keine"}</span>
        </span>
      )}
      {size === "l" && (
        <TileButton preview={preview} label="Neuer Screenshot" className="nova-w-shots-take" onClick={take}>
          <ScanLine size="1em" />
        </TileButton>
      )}
    </TileBox>
  );
}

function ShotsCard({ widget, preview, closeCard }: DockWidgetProps) {
  const shots = useShots(preview, true);
  const [, setData] = useWidgetData<ShotsData>(widget.id, { seen: 0 }, !preview);
  const now = useNow(30_000);
  const [picked, setPicked] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  // "Kopiert" for a moment (the timer goes with the card).
  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(() => setDone(null), 1600);
    return () => clearTimeout(timer);
  }, [done]);
  const list = shots?.shots ?? [];
  const shown = list.find((s) => s.id === picked) ?? list[0] ?? null;
  const newestAt = list[0]?.at ?? 0;
  // Looked at: the newest is no longer new.
  useEffect(() => {
    if (!preview && newestAt) setData({ seen: newestAt });
  }, [preview, newestAt, setData]);
  const toDiscord = (id: string) => {
    if (preview || !isDesktop()) return;
    setFailed(null);
    shotToDiscord(id).then(closeCard, (error: unknown) => setFailed(errorText(error, "Das hat nicht geklappt.")));
  };
  const act = (action: "open" | "reveal" | "copy" | "folder" | "take", id?: string) => {
    if (preview || !isDesktop()) return;
    setFailed(null);
    if (action === "take") closeCard();
    shotAction(action, id).then(
      () => {
        if (action === "copy") setDone(id ?? null);
      },
      (error: unknown) => setFailed(errorText(error, "Das hat nicht geklappt.")),
    );
  };
  return (
    <div className="nova-w-card nova-w-extra-card nova-w-shots-card">
      <CardHead icon={Images} title="Screenshots">
        <button type="button" className="nova-w-link" onClick={() => act("folder")}>
          <FolderOpen size={12} /> Ordner
        </button>
      </CardHead>
      {!shots ? (
        <p className="nova-w-empty">Ich schaue in den Screenshot-Ordner …</p>
      ) : !shown ? (
        <p className="nova-w-empty">Noch keine Screenshots. Drück Windows + Umschalt + S oder den Knopf unten – sie landen dann hier.</p>
      ) : (
        <>
          <div className="nova-w-shots-hero">
            <button type="button" className="nova-w-shots-view" onClick={() => act("open", shown.id)} title="Öffnen">
              {shown.thumb ? <img src={shown.thumb} alt={shown.name} draggable={false} /> : <Images size={28} />}
            </button>
            <div className="nova-w-shots-info">
              <span className="nova-w-stack">
                <b>{agoWords(shown.at, now)}</b>
                <small>
                  {clockText(shown.at)}
                  {shown.width && shown.height ? ` · ${shown.width}×${shown.height}` : ""} · {fileSize(shown.bytes)}
                </small>
              </span>
              <span className="nova-w-shots-actions">
                <button type="button" onClick={() => act("reveal", shown.id)} title="Im Explorer zeigen">
                  <FolderOpen size={14} />
                </button>
              </span>
            </div>
            <div className="nova-w-shots-actions nova-w-shots-ways">
              {shown.copyable && (
                <button type="button" data-done={done === shown.id || undefined} onClick={() => act("copy", shown.id)} title="Als Bild kopieren – zum Einfügen in Chats">
                  {done === shown.id ? <Check size={14} /> : <Copy size={14} />}
                  {done === shown.id ? "Kopiert" : "Kopieren"}
                </button>
              )}
              <button type="button" onClick={() => toDiscord(shown.id)} title="In NOVA öffnen: anschauen, schwärzen, schicken">
                <MessagesSquare size={14} />
                An Discord
              </button>
            </div>
          </div>
          {list.length > 1 && (
            <div className="nova-w-shots-grid" role="listbox" aria-label="Weitere Screenshots">
              {list.slice(0, 8).map((shot) => (
                <button type="button" key={shot.id} role="option" aria-selected={shot.id === shown.id} title={`${shot.name} · ${agoWords(shot.at, now)}`} onClick={() => setPicked(shot.id)} onDoubleClick={() => act("open", shot.id)}>
                  {shot.thumb ? <img src={shot.thumb} alt="" draggable={false} /> : <Images size={16} />}
                </button>
              ))}
            </div>
          )}
        </>
      )}
      {failed && <p className="nova-w-foot nova-w-extra-error">{failed}</p>}
      <Btn tone="primary" wide onClick={() => act("take")}>
        <ScanLine size={15} /> Neuer Screenshot
      </Btn>
    </div>
  );
}

export const shotsWidget = defineWidget<Record<string, unknown>>({
  kind: "shots",
  name: "Screenshots",
  description: "Deine neuesten Screenshots als Vorschau – ein Klick kopiert sie für den Chat.",
  category: "work",
  icon: Images,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "bildschirmfoto screenshot snipping ausschneiden bild kopieren zwischenablage teilen discord schicken",
  cardWidth: 310,
  Tile: ShotsTile,
  Card: ShotsCard,
});

// ===========================================================================
// Ordner: favourite folders, a click away
// ===========================================================================

const MOST_FAVOURITES = 12;

interface FolderInfo {
  path: string;
  name: string;
  exists: boolean;
  items: number | null;
  changed: number | null;
}
interface FoldersAnswer {
  folders: FolderInfo[];
  suggestions: { key: string; path: string }[];
}
interface FoldersData {
  folders: { path: string }[];
}

const SUGGESTED: Record<string, string> = { desktop: "Desktop", documents: "Dokumente", downloads: "Downloads", pictures: "Bilder", music: "Musik", videos: "Videos", screenshots: "Screenshots", home: "Persönlicher Ordner", onedrive: "OneDrive" };
const LOCAL_NAMES: Record<string, string> = { documents: "Dokumente", pictures: "Bilder", music: "Musik", desktop: "Desktop", downloads: "Downloads", videos: "Videos" };

/** "C:\Users\me\Projekte" → "Projekte"; "C:\Users\me\Documents" → "Dokumente"; "D:\" → "Laufwerk D:". */
export function folderLabel(path: string): string {
  const parts = path.replace(/[\\/]+$/, "").split(/[\\/]/).filter(Boolean);
  const last = parts.at(-1) ?? path;
  if (parts.length <= 1 && /^[a-z]:$/i.test(last)) return `Laufwerk ${last.toUpperCase()}`;
  return LOCAL_NAMES[last.toLowerCase()] ?? last;
}

/** "34 Elemente", "1 Element", "leer", "9999+ Elemente". */
export function itemsWords(items: number | null): string {
  if (items === null) return "";
  if (items === 0) return "leer";
  if (items > 9999) return "9999+ Elemente";
  return `${items.toLocaleString("de-DE")} ${items === 1 ? "Element" : "Elemente"}`;
}

/** The same folder: case and a trailing slash don't count. */
const samePath = (a: string, b: string) => a.replace(/[\\/]+$/, "").toLowerCase() === b.replace(/[\\/]+$/, "").toLowerCase();

const SAMPLE_FOLDERS = ["C:\\Users\\du\\Projekte", "C:\\Users\\du\\Downloads", "D:\\Uni\\Semester 5", "C:\\Users\\du\\Pictures\\Fotos 2026", "E:\\Clips"].map((path) => ({ path }));

function useFolders({ widget, preview }: DockWidgetProps) {
  const [data, setData] = useWidgetData<FoldersData>(widget.id, { folders: [] }, !preview);
  const own = Array.isArray(data.folders) ? data.folders.filter((f) => typeof f?.path === "string") : [];
  return { folders: preview && own.length === 0 ? SAMPLE_FOLDERS : own, setData };
}

function openFolder(path: string, preview: boolean): Promise<void> {
  if (preview || !isDesktop()) return Promise.resolve();
  return callNative<void>("dock_extras_folder_open", { path });
}

function FolderGlyph({ name, size = 18 }: { name: string; size?: number | string }) {
  return (
    <span className="nova-w-folder-glyph" style={{ "--h": hueOf(name) } as CSSProperties}>
      <Folder size={size} fill="currentColor" strokeWidth={1.6} />
    </span>
  );
}

function FoldersTile(props: DockWidgetProps) {
  const { preview, size } = props;
  const { folders } = useFolders(props);
  const room = size === "l" ? 3 : size === "m" ? 2 : 0;
  if (room === 0 || folders.length === 0) {
    return (
      <TileBox className="nova-w-folders" tone={folders.length ? undefined : "idle"}>
        <span className="nova-w-folders-stack" aria-hidden>
          {folders.length ? folders.slice(0, 3).map((f, i) => <FolderGlyph key={f.path} name={folderLabel(f.path)} size={`${1.75 - i * 0.18}em`} />) : <FolderPlus size="1.3em" />}
        </span>
        {folders.length > 0 && size === "s" && <b className="nova-w-folders-count">{folders.length}</b>}
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-mid">Ordner</b>
            <span className="nova-w-small">hinzufügen</span>
          </span>
        )}
      </TileBox>
    );
  }
  return (
    <TileBox className="nova-w-folders nova-w-folders-row">
      {folders.slice(0, room).map((folder) => {
        const name = folderLabel(folder.path);
        return (
          <TileButton key={folder.path} preview={preview} label={`${name} öffnen`} className="nova-w-folders-open" onClick={() => void openFolder(folder.path, preview).catch(() => {})}>
            <FolderGlyph name={name} size="1.7em" />
            <small>{name}</small>
          </TileButton>
        );
      })}
    </TileBox>
  );
}

function FoldersCard(props: DockWidgetProps) {
  const { preview, hold } = props;
  const { folders, setData } = useFolders(props);
  const now = useNow(60_000);
  const paths = folders.map((f) => f.path);
  const query = useQuery({ queryKey: ["dock", "folders", paths.join("|")], queryFn: () => callNative<FoldersAnswer>("dock_extras_folders", { paths }), enabled: !preview && isDesktop(), refetchInterval: 30_000, retry: false });
  const [failed, setFailed] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const info = (path: string) => query.data?.folders.find((f) => samePath(f.path, path));
  const add = (path: string) =>
    setData((now) => {
      const list = Array.isArray(now.folders) ? now.folders : [];
      if (list.some((f) => samePath(f.path, path))) return now;
      return { folders: [...list, { path }].slice(0, MOST_FAVOURITES) };
    });
  const remove = (path: string) => !preview && setData((now) => ({ folders: (Array.isArray(now.folders) ? now.folders : []).filter((f) => !samePath(f.path, path)) }));
  const pick = async () => {
    if (preview || !isDesktop() || picking) return;
    setFailed(null);
    setPicking(true);
    // Windows' dialog takes the pointer away from the dock: the card stays meanwhile.
    hold?.(true);
    try {
      const picked = await callNative<FolderInfo | null>("dock_extras_folder_pick");
      if (picked) add(picked.path);
    } catch (error) {
      setFailed(errorText(error, "Der Ordner ließ sich nicht wählen."));
    } finally {
      hold?.(false);
      setPicking(false);
    }
  };
  const open = (path: string) => {
    setFailed(null);
    openFolder(path, preview).catch((error: unknown) => setFailed(errorText(error, "Der Ordner ließ sich nicht öffnen.")));
  };
  const full = folders.length >= MOST_FAVOURITES;
  const suggestions = preview
    ? ["documents", "pictures", "desktop", "screenshots"].map((key) => ({ key, path: `C:\\Users\\du\\${key}` }))
    : (query.data?.suggestions ?? []).filter((s) => !folders.some((f) => samePath(f.path, s.path)));
  return (
    <div className="nova-w-card nova-w-extra-card nova-w-folders-card">
      <CardHead icon={FolderOpen} title="Ordner">
        <button type="button" className="nova-w-link" disabled={full || picking} onClick={() => void pick()}>
          <Plus size={12} /> Ordner
        </button>
      </CardHead>
      {folders.length === 0 ? (
        <p className="nova-w-empty">Leg deine Lieblingsordner hierher – ein Klick öffnet sie im Explorer, groß auch direkt auf der Kachel.</p>
      ) : (
        <ul className="nova-w-folders-grid">
          {folders.map((folder) => {
            const name = folderLabel(folder.path);
            const known = info(folder.path);
            const missing = known ? !known.exists : false;
            return (
              <li key={folder.path} data-missing={missing || undefined}>
                <button type="button" className="nova-w-folders-item" onClick={() => open(folder.path)} title={known?.changed ? `${folder.path}\nGeändert ${agoWords(known.changed, now)}` : folder.path} disabled={missing}>
                  <FolderGlyph name={name} size={22} />
                  <span className="nova-w-stack">
                    <b>{name}</b>
                    <small>{missing ? "nicht gefunden" : preview ? itemsWords(((name.length * 7) % 60) + 3) : known ? itemsWords(known.items) : " "}</small>
                  </span>
                </button>
                <button type="button" className="nova-w-folders-remove" aria-label={`${name} entfernen`} title="Entfernen" onClick={() => remove(folder.path)}>
                  <X size={11} />
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {suggestions.length > 0 && !full && (
        <div className="nova-w-folders-suggest">
          <span>Vorschläge</span>
          <div className="nova-w-chips">
            {suggestions.slice(0, 6).map((s) => (
              <button type="button" key={s.key} onClick={() => !preview && add(s.path)}>
                <Plus size={11} /> {SUGGESTED[s.key] ?? folderLabel(s.path)}
              </button>
            ))}
          </div>
        </div>
      )}
      {failed && <p className="nova-w-foot nova-w-extra-error">{failed}</p>}
    </div>
  );
}

export const foldersWidget = defineWidget<Record<string, unknown>>({
  kind: "folders",
  name: "Ordner",
  description: "Deine Lieblingsordner im Dock – ein Klick, und der Explorer ist da.",
  category: "work",
  icon: FolderOpen,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "ordner favoriten explorer schnellzugriff projekte downloads dokumente verzeichnis",
  cardWidth: 310,
  Tile: FoldersTile,
  Card: FoldersCard,
});

// ===========================================================================
// QR-Code: a link, a text or the WLAN for the phone
// ===========================================================================

interface QrAnswer {
  size: number;
  path: string;
  text: string;
}
interface QrData {
  last: string;
}
type QrMode = "text" | "wifi" | "clip";
export type WifiSecurity = "WPA" | "SAE" | "nopass";

/** The standard WLAN code phones join with: `WIFI:T:WPA;S:name;P:password;;`. */
export function wifiText(ssid: string, password: string, security: WifiSecurity): string {
  const escape = (value: string) => value.replace(/([\\;,:"])/g, "\\$1");
  return `WIFI:T:${security};S:${escape(ssid)};${security === "nopass" ? "" : `P:${escape(password)};`};`;
}

/** "Hallo von NOVA!" as a QR code: the gallery's sample (made by Rust's encoder). */
const SAMPLE_QR: QrAnswer = {
  size: 25,
  text: "Hallo von NOVA!",
  path: "M0 0h7v1h-7zM8 0h1v1h-1zM13 0h1v1h-1zM16 0h1v1h-1zM18 0h7v1h-7zM0 1h1v1h-1zM6 1h1v1h-1zM8 1h1v1h-1zM10 1h1v1h-1zM14 1h3v1h-3zM18 1h1v1h-1zM24 1h1v1h-1zM0 2h1v1h-1zM2 2h3v1h-3zM6 2h1v1h-1zM8 2h2v1h-2zM12 2h3v1h-3zM16 2h1v1h-1zM18 2h1v1h-1zM20 2h3v1h-3zM24 2h1v1h-1zM0 3h1v1h-1zM2 3h3v1h-3zM6 3h1v1h-1zM8 3h1v1h-1zM10 3h6v1h-6zM18 3h1v1h-1zM20 3h3v1h-3zM24 3h1v1h-1zM0 4h1v1h-1zM2 4h3v1h-3zM6 4h1v1h-1zM8 4h1v1h-1zM10 4h1v1h-1zM12 4h1v1h-1zM14 4h1v1h-1zM18 4h1v1h-1zM20 4h3v1h-3zM24 4h1v1h-1zM0 5h1v1h-1zM6 5h1v1h-1zM10 5h1v1h-1zM13 5h1v1h-1zM18 5h1v1h-1zM24 5h1v1h-1zM0 6h7v1h-7zM8 6h1v1h-1zM10 6h1v1h-1zM12 6h1v1h-1zM14 6h1v1h-1zM16 6h1v1h-1zM18 6h7v1h-7zM8 7h1v1h-1zM10 7h5v1h-5zM16 7h1v1h-1zM1 8h2v1h-2zM4 8h1v1h-1zM6 8h2v1h-2zM9 8h1v1h-1zM11 8h2v1h-2zM14 8h3v1h-3zM18 8h1v1h-1zM20 8h5v1h-5zM0 9h2v1h-2zM3 9h2v1h-2zM7 9h2v1h-2zM10 9h1v1h-1zM14 9h2v1h-2zM17 9h3v1h-3zM22 9h3v1h-3zM0 10h4v1h-4zM6 10h1v1h-1zM8 10h2v1h-2zM11 10h3v1h-3zM18 10h1v1h-1zM22 10h3v1h-3zM1 11h4v1h-4zM7 11h1v1h-1zM9 11h1v1h-1zM15 11h1v1h-1zM17 11h1v1h-1zM20 11h1v1h-1zM0 12h2v1h-2zM5 12h3v1h-3zM9 12h1v1h-1zM16 12h3v1h-3zM24 12h1v1h-1zM1 13h1v1h-1zM8 13h4v1h-4zM17 13h1v1h-1zM22 13h3v1h-3zM0 14h1v1h-1zM2 14h2v1h-2zM6 14h1v1h-1zM9 14h1v1h-1zM12 14h2v1h-2zM17 14h1v1h-1zM19 14h1v1h-1zM22 14h3v1h-3zM1 15h2v1h-2zM5 15h1v1h-1zM8 15h2v1h-2zM13 15h3v1h-3zM17 15h2v1h-2zM20 15h1v1h-1zM23 15h1v1h-1zM0 16h1v1h-1zM4 16h4v1h-4zM9 16h2v1h-2zM12 16h3v1h-3zM16 16h5v1h-5zM8 17h2v1h-2zM11 17h2v1h-2zM14 17h3v1h-3zM20 17h1v1h-1zM22 17h2v1h-2zM0 18h7v1h-7zM8 18h1v1h-1zM10 18h2v1h-2zM16 18h1v1h-1zM18 18h1v1h-1zM20 18h2v1h-2zM23 18h2v1h-2zM0 19h1v1h-1zM6 19h1v1h-1zM9 19h2v1h-2zM12 19h1v1h-1zM16 19h1v1h-1zM20 19h2v1h-2zM24 19h1v1h-1zM0 20h1v1h-1zM2 20h3v1h-3zM6 20h1v1h-1zM8 20h1v1h-1zM10 20h3v1h-3zM14 20h1v1h-1zM16 20h5v1h-5zM23 20h1v1h-1zM0 21h1v1h-1zM2 21h3v1h-3zM6 21h1v1h-1zM10 21h3v1h-3zM14 21h3v1h-3zM19 21h3v1h-3zM23 21h1v1h-1zM0 22h1v1h-1zM2 22h3v1h-3zM6 22h1v1h-1zM8 22h2v1h-2zM14 22h3v1h-3zM18 22h3v1h-3zM22 22h1v1h-1zM24 22h1v1h-1zM0 23h1v1h-1zM6 23h1v1h-1zM8 23h1v1h-1zM10 23h1v1h-1zM13 23h1v1h-1zM18 23h3v1h-3zM23 23h1v1h-1zM0 24h7v1h-7zM9 24h1v1h-1zM11 24h7v1h-7zM19 24h3v1h-3zM23 24h2v1h-2z",
};

function QrPicture({ qr, label }: { qr: QrAnswer; label: string }) {
  const side = qr.size + 8;
  return (
    <svg className="nova-w-qr-code" viewBox={`-4 -4 ${side} ${side}`} shapeRendering="crispEdges" role="img" aria-label={label}>
      <rect x={-4} y={-4} width={side} height={side} fill="#fff" />
      <path d={qr.path} fill="#0b0d12" />
    </svg>
  );
}

function QrTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useWidgetData<QrData>(widget.id, { last: "" }, !preview);
  const last = preview ? "nova.app/teilen" : (data.last ?? "");
  return (
    <TileBox className="nova-w-qr">
      <span className="nova-w-qr-glyph">
        <QrCode size="1.35em" strokeWidth={2.2} />
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">QR-Code</b>
          <span className="nova-w-small">{last ? last.replace(/^https?:\/\//, "") : "fürs Handy"}</span>
        </span>
      )}
    </TileBox>
  );
}

function QrCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useWidgetData<QrData>(widget.id, { last: "" }, !preview, 800);
  const system = useDockSystem();
  const [mode, setMode] = useState<QrMode>("text");
  const [text, setText] = useState(() => (preview ? "" : (data.last ?? "")));
  const [ssid, setSsid] = useState(() => (system?.network.kind === "wifi" ? (system.network.name ?? "") : ""));
  const [password, setPassword] = useState("");
  const [security, setSecurity] = useState<WifiSecurity>("WPA");
  const [reveal, setReveal] = useState(false);
  const [qr, setQr] = useState<QrAnswer | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => () => keyboard(false), [keyboard]);
  // What to encode now (the clipboard's text comes on a click).
  const wanted = mode === "text" ? text.trim() : mode === "wifi" ? (ssid.trim() ? wifiText(ssid.trim(), password, security) : "") : null;
  const turn = useRef(0);
  useEffect(() => {
    if (preview || wanted === null) return;
    const mine = ++turn.current;
    if (!wanted) {
      setQr(null);
      setFailed(null);
      return;
    }
    const timer = setTimeout(() => {
      callNative<QrAnswer>("dock_extras_qr", { text: wanted }).then(
        (answer) => {
          if (turn.current !== mine) return;
          setQr(answer);
          setFailed(null);
        },
        (error: unknown) => {
          if (turn.current !== mine) return;
          setQr(null);
          setFailed(errorText(error, "Daraus wird kein QR-Code."));
        },
      );
    }, 250);
    return () => clearTimeout(timer);
  }, [preview, wanted]);
  // Only a text or link is kept (a WLAN password never).
  const writeText = (value: string) => {
    setText(value);
    if (!preview) setData({ last: value.trim().slice(0, 300) });
  };
  const fromClipboard = () => {
    if (preview || !isDesktop()) return;
    ++turn.current;
    setFailed(null);
    callNative<QrAnswer>("dock_extras_qr", { clipboard: true }).then(setQr, (error: unknown) => {
      setQr(null);
      setFailed(errorText(error, "Auf der Zwischenablage liegt gerade kein Text."));
    });
  };
  const switchMode = (next: QrMode) => {
    setMode(next);
    setQr(null);
    setFailed(null);
    if (next === "clip") fromClipboard();
  };
  const takeKeys = { onPointerDown: () => keyboard(true), onFocus: () => keyboard(true) };
  const shown = preview ? SAMPLE_QR : qr;
  return (
    // Arrows only move along the choices: "Zwischenablage" reads what was copied, so it takes a click.
    <div className="nova-w-card nova-w-extra-card nova-w-qr-card" data-arrows="focus">
      <CardHead icon={QrCode} title="QR-Code" />
      <Chips
        label="Was"
        value={mode}
        options={[
          { value: "text", label: "Text & Link" },
          { value: "wifi", label: "WLAN" },
          { value: "clip", label: "Zwischenablage" },
        ]}
        onChange={switchMode}
      />
      <div className="nova-w-qr-stage" data-empty={!shown || undefined}>
        {shown ? (
          <QrPicture qr={shown} label={mode === "wifi" ? `WLAN ${ssid}` : shown.text} />
        ) : (
          <span className="nova-w-qr-hint">
            <QrCode size={30} />
            {mode === "wifi" ? "Name und Passwort eingeben" : mode === "clip" ? "Text kopieren, dann hier klicken" : "Link oder Text eingeben"}
          </span>
        )}
      </div>
      {mode === "text" && (
        <label className="nova-w-qr-field">
          <Link size={14} />
          <input value={preview ? "https://nova.app/teilen" : text} maxLength={1200} placeholder="https://… oder ein Text" readOnly={preview} spellCheck={false} {...takeKeys} onChange={(event) => writeText(event.target.value)} />
          {text && !preview && (
            <button type="button" aria-label="Leeren" onClick={() => writeText("")}>
              <X size={13} />
            </button>
          )}
        </label>
      )}
      {mode === "wifi" && (
        <div className="nova-w-qr-wifi">
          <label className="nova-w-qr-field">
            <Wifi size={14} />
            <input value={preview ? "Zuhause" : ssid} maxLength={32} placeholder="WLAN-Name" readOnly={preview} spellCheck={false} {...takeKeys} onChange={(event) => setSsid(event.target.value)} />
          </label>
          {security !== "nopass" && (
            <label className="nova-w-qr-field">
              <span className="nova-w-qr-key">***</span>
              <input type={reveal ? "text" : "password"} value={password} maxLength={63} placeholder="Passwort (wird nicht gespeichert)" readOnly={preview} autoComplete="off" spellCheck={false} {...takeKeys} onChange={(event) => setPassword(event.target.value)} />
              <button type="button" aria-label={reveal ? "Passwort verbergen" : "Passwort zeigen"} onClick={() => setReveal((on) => !on)}>
                {reveal ? <EyeOff size={13} /> : <Eye size={13} />}
              </button>
            </label>
          )}
          <Chips
            label="Verschlüsselung"
            value={security}
            options={[
              { value: "WPA", label: "WPA2" },
              { value: "SAE", label: "WPA3" },
              { value: "nopass", label: "Offen" },
            ]}
            onChange={setSecurity}
          />
        </div>
      )}
      {mode === "clip" && (
        <div className="nova-w-qr-clip">
          <span className="nova-w-qr-clip-text">{(preview ? SAMPLE_QR : qr)?.text ?? "Noch nichts gelesen."}</span>
          <Btn onClick={fromClipboard}>
            <ClipboardPaste size={14} /> Neu lesen
          </Btn>
        </div>
      )}
      {failed && <p className="nova-w-foot nova-w-extra-error">{failed}</p>}
      <p className="nova-w-foot">Mit der Handykamera scannen. Wird hier auf dem PC erzeugt – nichts geht ins Internet.</p>
    </div>
  );
}

export const qrWidget = defineWidget<Record<string, unknown>>({
  kind: "qr",
  name: "QR-Code",
  description: "Link, Text oder dein WLAN als QR-Code – mit dem Handy scannen, fertig.",
  category: "work",
  icon: QrCode,
  sizes: ["s", "m"],
  defaultSize: "s",
  defaults: {},
  keywords: "qr code handy smartphone scannen link teilen wlan wifi gast passwort",
  cardWidth: 290,
  Tile: QrTile,
  Card: QrCard,
});

// ===========================================================================
// Spielzeit: what NOVA saw you play (agent/play.rs: games in fullscreen while NOVA runs)
// ===========================================================================

interface GameNow {
  title: string;
  started: number;
  ended: number | null;
  running: boolean;
}
export interface PlaySession {
  /** The process start: one run of a game. */
  k: string;
  /** The game's name. */
  t: string;
  s: number;
  e: number;
}
export interface GameData {
  sessions: PlaySession[];
  /** Names that aren't games (a fullscreen app NOVA took for one). */
  ignored?: string[];
  /** The day the limit's word was said. */
  alerted?: string;
}
interface GameConfig {
  /** Minutes a day (0: none). */
  limit: number;
}

const KEEP_PLAY = 15 * DAY;
const MOST_SESSIONS = 400;

/** "Minecraft* 1.21.4 - Singleplayer" → "Minecraft"; "Rocket League (64-bit, DX11)" → "Rocket League". */
export function gameName(title: string): string {
  let name = title.replace(/[™®©*]/g, "").replace(/\s+/g, " ").trim();
  name = name.split(/\s[-–—|:]\s/)[0]!.trim();
  name = name.replace(/\s*\([^)]*\)\s*$/, "").trim();
  name = name.replace(/\s+v?\d+(?:\.\d+){1,3}[a-z]?$/i, "").trim();
  return name || title.trim() || "Spiel";
}

/** The game's run so far into the record (a game NOVA still sees runs until now). */
export function recordGame(data: GameData, game: GameNow | null, now: number): GameData {
  if (!game) return data;
  const end = game.running ? now : game.ended;
  if (end === null || end <= game.started) return data;
  const sessions = Array.isArray(data.sessions) ? data.sessions : [];
  const key = String(game.started);
  const at = sessions.findIndex((s) => s.k === key);
  let next: PlaySession[];
  if (at >= 0) {
    if (sessions[at]!.e >= end) return data;
    next = sessions.map((s, i) => (i === at ? { ...s, e: end } : s));
  } else {
    next = [...sessions, { k: key, t: gameName(game.title), s: game.started, e: end }];
  }
  next = next.filter((s) => s.e > now - KEEP_PLAY).slice(-MOST_SESSIONS);
  return { ...data, sessions: next };
}

/** Time played between `from` and `to` (ms), games the user hid left out. */
export function playedIn(sessions: readonly PlaySession[], from: number, to: number, ignored: readonly string[] = []): number {
  return sessions.reduce((sum, s) => (ignored.includes(s.t) ? sum : sum + Math.max(0, Math.min(s.e, to) - Math.max(s.s, from))), 0);
}

/** Per game between `from` and `to`, the most played first. */
export function gameTotals(sessions: readonly PlaySession[], from: number, to: number, ignored: readonly string[] = []): { name: string; ms: number }[] {
  const totals = new Map<string, number>();
  for (const s of sessions) {
    if (ignored.includes(s.t)) continue;
    const ms = Math.max(0, Math.min(s.e, to) - Math.max(s.s, from));
    if (ms > 0) totals.set(s.t, (totals.get(s.t) ?? 0) + ms);
  }
  return [...totals].map(([name, ms]) => ({ name, ms })).sort((a, b) => b.ms - a.ms);
}

/** "1:23" (hours:minutes). */
export const hm = (ms: number) => {
  const minutes = Math.floor(Math.max(0, ms) / MINUTE);
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
};
/** "2 Std. 5 Min.", "40 Min.". */
const hmWords = (minutes: number) => (minutes >= 60 ? `${Math.floor(minutes / 60)} Std.${minutes % 60 ? ` ${minutes % 60} Min.` : ""}` : `${minutes} Min.`);

const midnight = (at: number, add = 0) => {
  const day = new Date(at);
  return new Date(day.getFullYear(), day.getMonth(), day.getDate() + add).getTime();
};
const dayKeyOf = (at: number) => {
  const day = new Date(at);
  return `${day.getFullYear()}-${String(day.getMonth() + 1).padStart(2, "0")}-${String(day.getDate()).padStart(2, "0")}`;
};

/** Whether the limit's word is due: a limit, passed today, not said yet today. */
export function limitDue(played: number, limitMinutes: number, alerted: string | undefined, day: string): boolean {
  return limitMinutes > 0 && played >= limitMinutes * MINUTE && alerted !== day;
}

function sampleGames(now: number): GameData {
  const sessions: PlaySession[] = [];
  const week: [string, number, number][][] = [
    [["Counter-Strike 2", 19, 95]],
    [["Minecraft", 16, 70], ["Counter-Strike 2", 21, 50]],
    [],
    [["Rocket League", 18, 45], ["Stardew Valley", 20, 80]],
    [["Counter-Strike 2", 17, 120]],
    [["Minecraft", 14, 150], ["Rocket League", 20, 40]],
    [["Rocket League", Math.max(0, new Date(now).getHours() - 3), 41]],
  ];
  week.forEach((day, i) => {
    const base = midnight(now, i - 6);
    day.forEach(([t, hour, minutes], j) => {
      const s = base + hour * HOUR;
      sessions.push({ k: `sample-${i}-${j}`, t, s, e: Math.min(now, s + minutes * MINUTE) });
    });
  });
  // And the game that runs right now (as useGame's sample says).
  sessions.push({ k: "sample-now", t: "Counter-Strike 2", s: now - 42 * MINUTE, e: now });
  return { sessions };
}

/** The game NOVA sees, and when it was asked (each reading counts, even an unchanged one). */
function useGame(preview: boolean, open: boolean): { game: GameNow | null; at: number } {
  // Also while the dock steps aside for the fullscreen game itself: the time grows and the
  // limit's word comes while playing, not only once the game is over.
  const query = useQuery({ queryKey: ["dock", "game-now"], queryFn: () => callNative<GameNow | null>("dock_extras_game"), enabled: !preview && isDesktop(), refetchInterval: open ? 15_000 : 60_000, refetchIntervalInBackground: true, retry: false });
  if (preview) return { game: { title: "Counter-Strike 2", started: Date.now() - 42 * MINUTE, ended: null, running: true }, at: 0 };
  return { game: query.data ?? null, at: query.dataUpdatedAt };
}

function useGameData({ widget, preview }: DockWidgetProps<GameConfig>) {
  const [data, setData] = useWidgetData<GameData>(widget.id, { sessions: [] }, !preview);
  const safe: GameData = data && Array.isArray(data.sessions) ? data : { sessions: [] };
  return { data: preview && safe.sessions.length === 0 ? sampleGames(Date.now()) : safe, setData };
}

const limitOf = (config: GameConfig) => (typeof config.limit === "number" && Number.isFinite(config.limit) ? Math.min(720, Math.max(0, Math.round(config.limit))) : 0);
const GAME = "#a78bfa";

function GameTile(props: DockWidgetProps<GameConfig>) {
  const { widget, preview, size, config } = props;
  const { data, setData } = useGameData(props);
  const { game, at } = useGame(preview, false);
  const now = useNow(60_000);
  // Each reading goes into the record (only in the dock itself).
  useEffect(() => {
    if (preview || !game || !at) return;
    setData((current) => {
      const kept = current && Array.isArray(current.sessions) ? current : { sessions: [] };
      return recordGame(kept, game, at);
    });
  }, [preview, game, at, setData]);
  const ignored = data.ignored ?? [];
  const today = playedIn(data.sessions, midnight(now), now, ignored);
  const limit = limitOf(config);
  const key = dayKeyOf(now);
  // Past the limit: one gentle word, once a day.
  useEffect(() => {
    if (preview || !limitDue(today, limit, data.alerted, key)) return;
    setData((current) => ({ ...current, alerted: key }));
    alertWidget(widget.id, { badge: true, title: "Spielzeit", message: `Heute schon ${hmWords(Math.floor(today / MINUTE))} gezockt – Zeit für eine Pause?`, preview });
  }, [preview, today, limit, data.alerted, key, setData, widget.id]);
  const playing = game?.running && !ignored.includes(gameName(game.title)) ? game : null;
  const over = limit > 0 && today >= limit * MINUTE;
  return (
    <TileBox className="nova-w-game" tone={today || playing ? undefined : "idle"}>
      <Ring value={today / ((limit || 180) * MINUTE)} color={over ? "#f87171" : GAME} size={size === "s" ? 3.05 : 2.9} width={3.2}>
        {today >= MINUTE ? <b className="nova-w-num nova-w-num-small">{hm(today)}</b> : <Gamepad2 size="1.15em" />}
      </Ring>
      {playing && <i className="nova-w-game-live" aria-label="spielt gerade" />}
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{playing ? gameName(playing.title) : `${hm(today)} heute`}</b>
          <span className="nova-w-small">{playing ? `seit ${hm(now - playing.started)}` : size === "l" ? `Woche ${hm(playedIn(data.sessions, midnight(now, -6), now, ignored))}` : "Spielzeit"}</span>
        </span>
      )}
    </TileBox>
  );
}

const WEEKDAY = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"];

function GameCard(props: DockWidgetProps<GameConfig>) {
  const { preview, config, setConfig } = props;
  const { data, setData } = useGameData(props);
  const { game } = useGame(preview, true);
  const now = useNow(30_000);
  const ignored = data.ignored ?? [];
  const limit = limitOf(config);
  const today = playedIn(data.sessions, midnight(now), now, ignored);
  const days = Array.from({ length: 7 }, (_, i) => {
    const from = midnight(now, i - 6);
    return { from, ms: playedIn(data.sessions, from, Math.min(now, midnight(now, i - 5)), ignored) };
  });
  const week = days.reduce((sum, d) => sum + d.ms, 0);
  const top = gameTotals(data.sessions, midnight(now, -6), now, ignored).slice(0, 3);
  const peak = Math.max(limit * MINUTE, HOUR, ...days.map((d) => d.ms));
  const playing = game?.running && !ignored.includes(gameName(game.title)) ? game : null;
  const hide = (name: string) => !preview && setData((current) => ({ ...current, ignored: [...(current.ignored ?? []).filter((n) => n !== name), name].slice(-20) }));
  const unhide = () => !preview && setData((current) => ({ ...current, ignored: [] }));
  return (
    <div className="nova-w-card nova-w-extra-card nova-w-game-card">
      <CardHead icon={Gamepad2} title="Spielzeit" />
      <div className="nova-w-game-hero">
        <Ring value={today / ((limit || 180) * MINUTE)} color={limit && today >= limit * MINUTE ? "#f87171" : GAME} size={6.4} width={2.8}>
          <span className="nova-w-stack nova-w-center-text">
            <b className="nova-w-game-big">{hm(today)}</b>
            <span className="nova-w-small">heute</span>
          </span>
        </Ring>
        <div className="nova-w-game-facts">
          {playing ? (
            <span className="nova-w-game-now">
              <i aria-hidden /> <b>{gameName(playing.title)}</b>
              <small>seit {hm(now - playing.started)}</small>
            </span>
          ) : (
            <span className="nova-w-game-now" data-idle>
              <b>Gerade kein Spiel</b>
            </span>
          )}
          <span>
            Woche <b>{hm(week)}</b>
          </span>
          <span>
            Ø am Tag <b>{hm(week / 7)}</b>
          </span>
          {limit > 0 && <span>{today >= limit * MINUTE ? "Limit erreicht" : `noch ${hmWords(Math.ceil((limit * MINUTE - today) / MINUTE))}`}</span>}
        </div>
      </div>
      <div className="nova-w-game-week" role="img" aria-label="Spielzeit der letzten sieben Tage">
        {limit > 0 && <i className="nova-w-game-limit" style={{ bottom: `calc(${(limit * MINUTE * 100) / peak}% * 0.78 + 15px)` }} aria-hidden />}
        {days.map((day, i) => (
          <span key={day.from} className="nova-w-game-day" data-today={i === 6 || undefined} title={`${new Date(day.from).toLocaleDateString("de-DE", { weekday: "long" })}: ${hm(day.ms)}`}>
            <span className="nova-w-game-col">
              <i style={{ height: `${day.ms ? Math.max(4, (day.ms / peak) * 100) : 0}%` }} />
            </span>
            <small>{WEEKDAY[new Date(day.from).getDay()]}</small>
          </span>
        ))}
      </div>
      {top.length > 0 ? (
        <ul className="nova-w-game-top">
          {top.map((entry) => (
            <li key={entry.name} style={{ "--h": hueOf(entry.name) } as CSSProperties}>
              <span className="nova-w-game-name" title={entry.name}>
                {entry.name}
              </span>
              <span className="nova-w-game-bar">
                <i style={{ width: `${Math.max(4, (entry.ms / top[0]!.ms) * 100)}%` }} />
              </span>
              <b>{hm(entry.ms)}</b>
              <button type="button" className="nova-w-game-hide" aria-label={`${entry.name} nicht mehr zählen`} title="Ist kein Spiel – nicht mehr zählen" onClick={() => hide(entry.name)}>
                <X size={11} />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="nova-w-empty">Diese Woche noch nicht gezockt – oder NOVA lief da nicht.</p>
      )}
      <Stepper label="Tageslimit" value={limit} min={0} max={480} step={30} format={(v) => (v === 0 ? "aus" : hm(v * MINUTE))} onChange={(value) => setConfig({ limit: value })} />
      <p className="nova-w-foot">
        Zählt Spiele im Vollbild, solange NOVA läuft. Bleibt auf deinem PC.
        {ignored.length > 0 && (
          <>
            {" "}
            <button type="button" className="nova-w-link nova-w-game-unhide" onClick={unhide}>
              {ignored.length} ausgeblendet – zurückholen
            </button>
          </>
        )}
      </p>
    </div>
  );
}

export const gameTimeWidget = defineWidget<GameConfig>({
  kind: "gametime",
  name: "Spielzeit",
  description: "Wie lange du heute und diese Woche gezockt hast – mit Lieblingsspielen und Tageslimit.",
  category: "games",
  icon: Gamepad2,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { limit: 0 },
  keywords: "zocken gaming spielzeit spiele stunden limit pause woche statistik gamer",
  cardWidth: 300,
  Tile: GameTile,
  Card: GameCard,
});

// ===========================================================================
// Wecker: alarms at a time, once or on weekdays, with snooze (while NOVA runs)
// ===========================================================================

export interface Alarm {
  id: string;
  h: number;
  m: number;
  /** Weekdays (0 = Sunday); none: once. */
  days: number[];
  label: string;
  on: boolean;
  /** When it was set or switched on: it rings only after that. */
  since: number;
}
export interface AlarmData {
  alarms: Alarm[];
  /** Ringing now: which, for which time, and since when (an alarm found late rings its full while too). */
  ringing: { id: string; at: number; since?: number } | null;
  snooze: { id: string; until: number } | null;
  /** Per alarm the time it last rang for. */
  fired: Record<string, number>;
}
interface AlarmConfig {
  /** Minutes of snooze. */
  snooze: number;
}

const ALARM_START: AlarmData = { alarms: [], ringing: null, snooze: null, fired: {} };
const MOST_ALARMS = 8;
/** An alarm found this late (the PC slept) still rings; later it was missed. */
const LATE = 10 * MINUTE;
/** How long it rings before it stops by itself. */
const RING_FOR = 5 * MINUTE;
const DAY_ORDER = [1, 2, 3, 4, 5, 6, 0] as const;

/** The first time after `after` the alarm rings (ms). */
export function nextDue(alarm: Pick<Alarm, "h" | "m" | "days">, after: number): number {
  const base = new Date(after);
  for (let add = 0; add <= 8; add++) {
    const day = new Date(base.getFullYear(), base.getMonth(), base.getDate() + add, alarm.h, alarm.m, 0, 0);
    if (day.getTime() <= after) continue;
    if (alarm.days.length === 0 || alarm.days.includes(day.getDay())) return day.getTime();
  }
  return Number.POSITIVE_INFINITY;
}

/** When an alarm that is on rings next (not before it was set, not twice for one time). */
export function alarmDue(alarm: Alarm, fired: Record<string, number>): number {
  return nextDue(alarm, Math.max(alarm.since, fired[alarm.id] ?? 0));
}

/** The alarm that rings next and when (a snooze counts too). */
export function nextAlarm(data: AlarmData): { alarm: Alarm; at: number } | null {
  let best: { alarm: Alarm; at: number } | null = null;
  for (const alarm of data.alarms) {
    if (!alarm.on) continue;
    const at = alarmDue(alarm, data.fired);
    if (!best || at < best.at) best = { alarm, at };
  }
  if (data.snooze) {
    const alarm = data.alarms.find((a) => a.id === data.snooze!.id);
    if (alarm && (!best || data.snooze.until < best.at)) best = { alarm, at: data.snooze.until };
  }
  return best && Number.isFinite(best.at) ? best : null;
}

/** "Einmal", "Täglich", "Mo–Fr", "Sa, So", "Mo, Mi, Fr". */
export function daysWords(days: readonly number[]): string {
  const set = new Set(days);
  if (set.size === 0) return "Einmal";
  if (set.size === 7) return "Täglich";
  if (set.size === 5 && [1, 2, 3, 4, 5].every((d) => set.has(d))) return "Mo–Fr";
  if (set.size === 2 && set.has(0) && set.has(6)) return "Sa, So";
  return DAY_ORDER.filter((d) => set.has(d)).map((d) => WEEKDAY[d]).join(", ");
}

/** "in 5 Min.", "in 9 Std. 12 Min.", "in 2 Tagen". */
export function untilWords(ms: number): string {
  const minutes = Math.max(1, Math.ceil(ms / MINUTE));
  if (minutes < 60) return `in ${minutes} Min.`;
  if (minutes < 24 * 60) return `in ${Math.floor(minutes / 60)} Std.${minutes % 60 ? ` ${minutes % 60} Min.` : ""}`;
  const days = Math.round(minutes / (24 * 60));
  return `in ${days} ${days === 1 ? "Tag" : "Tagen"}`;
}

const pad = (n: number) => String(n).padStart(2, "0");
const timeOf = (alarm: Pick<Alarm, "h" | "m">) => `${pad(alarm.h)}:${pad(alarm.m)}`;

/** Due now: an alarm rings (it is remembered as rung; a one-off switches off), a missed one is
 * skipped. Another alarm's snooze stays: it still rings when its time comes. */
export function ringDue(data: AlarmData, now: number): { data: AlarmData; rings: Alarm | null; missed: Alarm | null } {
  const next = nextAlarm(data);
  if (!next || next.at > now) return { data, rings: null, missed: null };
  const { alarm, at } = next;
  const snoozed = data.snooze?.id === alarm.id && data.snooze.until === at;
  const fired = snoozed ? data.fired : { ...data.fired, [alarm.id]: at };
  const alarms = !snoozed && alarm.days.length === 0 ? data.alarms.map((a) => (a.id === alarm.id ? { ...a, on: false } : a)) : data.alarms;
  const snooze = snoozed ? null : data.snooze;
  if (now - at > LATE) return { data: { ...data, alarms, fired, snooze }, rings: null, missed: alarm };
  return { data: { ...data, alarms, fired, snooze, ringing: { id: alarm.id, at, since: now } }, rings: alarm, missed: null };
}

/** It rang its while (counted from when it started; kept from before the dock was away). */
export const ringOver = (ringing: NonNullable<AlarmData["ringing"]>, now: number) => now - (ringing.since ?? ringing.at) > RING_FOR;

function sampleAlarms(now: number): AlarmData {
  return {
    alarms: [
      { id: "s1", h: 6, m: 45, days: [1, 2, 3, 4, 5], label: "Aufstehen", on: true, since: now },
      { id: "s2", h: 9, m: 30, days: [0, 6], label: "Wochenende", on: false, since: now },
      { id: "s3", h: 17, m: 0, days: [], label: "Wäsche aufhängen", on: true, since: now },
    ],
    ringing: null,
    snooze: null,
    fired: {},
  };
}

/** Whatever was kept, in shape. */
const alarmData = (data: AlarmData | null | undefined): AlarmData => (data && Array.isArray(data.alarms) ? { ...ALARM_START, ...data, fired: data.fired ?? {} } : ALARM_START);

function useAlarms({ widget, preview }: DockWidgetProps<AlarmConfig>) {
  const [data, setData] = useWidgetData<AlarmData>(widget.id, ALARM_START, !preview);
  const safe = useMemo(() => alarmData(data), [data]);
  const sample = useMemo(() => (preview ? sampleAlarms(Date.now()) : null), [preview]);
  return { data: sample && safe.alarms.length === 0 ? sample : safe, setData };
}

const snoozeOf = (config: AlarmConfig) => ([5, 10, 15].includes(config.snooze) ? config.snooze : 5);

function AlarmTile(props: DockWidgetProps<AlarmConfig>) {
  const { widget, preview, size, config } = props;
  const { data, setData } = useAlarms(props);
  const now = useNow(60_000);
  const next = nextAlarm(data);
  const ringing = data.ringing && !ringOver(data.ringing, now) ? (data.alarms.find((a) => a.id === data.ringing!.id) ?? null) : null;
  const announced = useRef<string | null>(null);
  // The next alarm: a timer to its very minute, looking again at least every minute (a timer
  // runs late after the PC slept, and a changed clock or time zone moves the alarm).
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (preview) return;
    const result = ringDue(data, Date.now());
    const next = nextAlarm(data);
    if (result.rings || result.missed) {
      const alarm = result.rings ?? result.missed!;
      const key = `${alarm.id}@${result.data.ringing?.at ?? result.data.fired[alarm.id]}`;
      setData(result.data);
      if (result.rings && announced.current !== key) {
        announced.current = key;
        chime(3);
        alertWidget(widget.id, { badge: true, title: "Wecker", message: `${alarm.label || "Wecker"} · ${timeOf(alarm)}`, preview });
      }
      return;
    }
    if (!next) return;
    const timer = setTimeout(() => setTick((n) => n + 1), Math.min(MINUTE, Math.max(250, next.at - Date.now() + 50)));
    return () => clearTimeout(timer);
  }, [preview, data, tick, setData, widget.id]);
  // Ringing: the chime again every 20 seconds, until it is snoozed, switched off, or five minutes
  // passed (a ringing kept from before the dock was away for longer ends at once).
  useEffect(() => {
    if (preview || !data.ringing) return;
    const ringing = data.ringing;
    const end = () => setData((current) => (current?.ringing?.at === ringing.at && current.ringing.id === ringing.id ? { ...alarmData(current), ringing: null } : current));
    if (ringOver(ringing, Date.now())) {
      end();
      return;
    }
    const timer = setInterval(() => {
      if (ringOver(ringing, Date.now())) end();
      else chime(2);
    }, 20_000);
    return () => clearInterval(timer);
  }, [preview, data.ringing, setData]);
  const snooze = () => {
    setData((current) => {
      const now = alarmData(current);
      return now.ringing ? { ...now, ringing: null, snooze: { id: now.ringing.id, until: Date.now() + snoozeOf(config) * MINUTE } } : now;
    });
    clearWidgetAlert(widget.id);
  };
  const stop = () => {
    setData((current) => ({ ...alarmData(current), ringing: null, snooze: null }));
    clearWidgetAlert(widget.id);
  };
  const shown = ringing ? { alarm: ringing, at: data.ringing!.at } : next;
  const sleeping = data.snooze && !ringing;
  return (
    <TileBox className="nova-w-alarm" tone={shown ? undefined : "idle"}>
      <span className="nova-w-glow" data-on={ringing ? true : undefined} style={{ "--w-color": "#fbbf24" } as CSSProperties} aria-hidden />
      <span className="nova-w-alarm-face" data-ringing={ringing ? true : undefined}>
        {ringing ? <BellRing size="1.25em" /> : shown ? <AlarmClock size={size === "s" ? "0.95em" : "1.25em"} /> : <AlarmClockOff size="1.25em" />}
        {size === "s" && shown && !ringing && <b className="nova-w-num nova-w-num-small">{timeOf({ h: new Date(shown.at).getHours(), m: new Date(shown.at).getMinutes() })}</b>}
      </span>
      {/* Ringing, a mid-sized tile has room for the bell and both buttons only. */}
      {size !== "s" && !(ringing && size === "m") && (
        <span className="nova-w-stack">
          <b className={shown ? "nova-w-big" : "nova-w-mid"}>{shown ? timeOf({ h: new Date(shown.at).getHours(), m: new Date(shown.at).getMinutes() }) : "Kein Wecker"}</b>
          <span className="nova-w-small">{ringing ? ringing.label || "Wecker" : sleeping ? "schlummert" : shown ? [size === "l" ? shown.alarm.label : "", shown.at - now < DAY ? untilWords(shown.at - now) : WEEKDAY[new Date(shown.at).getDay()]].filter(Boolean).join(" · ") : "stellen"}</span>
        </span>
      )}
      {ringing && size !== "s" && (
        <span className="nova-w-alarm-tilebtns">
          <TileButton preview={preview} label={`Schlummern (${snoozeOf(config)} Min.)`} className="nova-w-alarm-snooze" onClick={snooze}>
            z<sup>z</sup>
          </TileButton>
          <TileButton preview={preview} label="Wecker aus" className="nova-w-alarm-stop" onClick={stop}>
            <X size="1em" />
          </TileButton>
        </span>
      )}
    </TileBox>
  );
}

interface AlarmDraft {
  id: string | null;
  time: string;
  label: string;
  days: number[];
}
const EMPTY_DRAFT: AlarmDraft = { id: null, time: "07:00", label: "", days: [1, 2, 3, 4, 5] };

/** "07:30" → [7, 30]; anything else: null. */
export function parseTime(value: string): [number, number] | null {
  const match = /^(\d{1,2}):(\d{2})$/.exec(value.trim());
  if (!match) return null;
  const h = Number(match[1]);
  const m = Number(match[2]);
  return h < 24 && m < 60 ? [h, m] : null;
}

function AlarmCard(props: DockWidgetProps<AlarmConfig>) {
  const { widget, preview, keyboard, config, setConfig } = props;
  const { data, setData } = useAlarms(props);
  const now = useNow(30_000);
  const [draft, setDraft] = useState<AlarmDraft>(EMPTY_DRAFT);
  useEffect(() => () => keyboard(false), [keyboard]);
  const next = nextAlarm(data);
  const ringing = data.ringing && !ringOver(data.ringing, now) ? data.alarms.find((a) => a.id === data.ringing!.id) : null;
  const sleeping = data.snooze ? data.alarms.find((a) => a.id === data.snooze!.id) : null;
  const change = (update: (current: AlarmData) => AlarmData) => !preview && setData((current) => update(alarmData(current)));
  /** An alarm changed, switched off or gone: its ringing and its snooze end with it. */
  const quiet = (current: AlarmData, id: string): AlarmData => ({ ...current, ringing: current.ringing?.id === id ? null : current.ringing, snooze: current.snooze?.id === id ? null : current.snooze });
  const save = () => {
    const time = parseTime(draft.time);
    if (!time || full) return;
    change((current) => {
      const alarm: Alarm = { id: draft.id ?? `a${Date.now().toString(36)}`, h: time[0], m: time[1], days: [...draft.days].sort(), label: draft.label.trim().slice(0, 40), on: true, since: Date.now() };
      const alarms = draft.id ? current.alarms.map((a) => (a.id === draft.id ? alarm : a)) : [...current.alarms, alarm].slice(-MOST_ALARMS);
      return { ...quiet(current, alarm.id), alarms: alarms.sort((a, b) => a.h * 60 + a.m - (b.h * 60 + b.m)) };
    });
    setDraft(EMPTY_DRAFT);
  };
  const toggle = (id: string) => change((current) => ({ ...quiet(current, id), alarms: current.alarms.map((a) => (a.id === id ? { ...a, on: !a.on, since: Date.now() } : a)) }));
  const remove = (id: string) => {
    change((current) => ({ ...quiet(current, id), alarms: current.alarms.filter((a) => a.id !== id), fired: Object.fromEntries(Object.entries(current.fired).filter(([key]) => key !== id)) }));
    if (draft.id === id) setDraft(EMPTY_DRAFT);
  };
  const snooze = () => {
    change((current) => (current.ringing ? { ...current, ringing: null, snooze: { id: current.ringing.id, until: Date.now() + snoozeOf(config) * MINUTE } } : current));
    clearWidgetAlert(widget.id);
  };
  const stop = () => {
    change((current) => ({ ...current, ringing: null, snooze: null }));
    clearWidgetAlert(widget.id);
  };
  const takeKeys = { onPointerDown: () => keyboard(true), onFocus: () => keyboard(true) };
  const full = !draft.id && data.alarms.length >= MOST_ALARMS;
  return (
    <div className="nova-w-card nova-w-extra-card nova-w-alarm-card">
      <CardHead icon={AlarmClock} title="Wecker">
        {next && !ringing && (
          <span className="nova-w-alarm-next">
            {WEEKDAY[new Date(next.at).getDay()]} {clockText(next.at)} · {untilWords(next.at - now)}
          </span>
        )}
      </CardHead>
      {ringing && (
        <div className="nova-w-alarm-ring">
          <BellRing size={26} className="nova-w-alarm-bell" />
          <span className="nova-w-stack">
            <b>{timeOf(ringing)}</b>
            <small>{ringing.label || "Wecker"}</small>
          </span>
          <Btn onClick={snooze}>{snoozeOf(config)} Min.</Btn>
          <Btn tone="primary" onClick={stop}>
            Aus
          </Btn>
        </div>
      )}
      {sleeping && data.snooze && !ringing && (
        <div className="nova-w-alarm-ring" data-sleeping>
          <span className="nova-w-alarm-zz">
            z<sup>z</sup>
          </span>
          <span className="nova-w-stack">
            <b>bis {clockText(data.snooze.until)}</b>
            <small>{sleeping.label || "Wecker"} schlummert</small>
          </span>
          <Btn onClick={stop}>Aus</Btn>
        </div>
      )}
      {data.alarms.length === 0 ? (
        <p className="nova-w-empty">Noch kein Wecker. Stell unten einen – er klingelt mit Gong und Nachricht.</p>
      ) : (
        <ul className="nova-w-alarm-list">
          {data.alarms.map((alarm) => (
            <li key={alarm.id} data-off={!alarm.on || undefined} data-editing={draft.id === alarm.id || undefined}>
              <button type="button" className="nova-w-alarm-item" onClick={() => setDraft({ id: alarm.id, time: timeOf(alarm), label: alarm.label, days: alarm.days })} title="Bearbeiten">
                <b>{timeOf(alarm)}</b>
                <span className="nova-w-stack">
                  <span>{alarm.label || "Wecker"}</span>
                  <small>{daysWords(alarm.days)}</small>
                </span>
                <Pencil size={11} className="nova-w-alarm-pencil" />
              </button>
              <button type="button" role="switch" aria-checked={alarm.on} aria-label={`${timeOf(alarm)} ${alarm.on ? "aus" : "an"}`} className="nova-w-alarm-switch" onClick={() => toggle(alarm.id)} />
              <button type="button" className="nova-w-alarm-remove" aria-label={`${timeOf(alarm)} löschen`} title="Löschen" onClick={() => remove(alarm.id)}>
                <X size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="nova-w-alarm-form">
        <div className="nova-w-alarm-inputs">
          <input type="time" value={draft.time} aria-label="Uhrzeit" readOnly={preview} {...takeKeys} onChange={(event) => setDraft((d) => ({ ...d, time: event.target.value }))} />
          <input value={draft.label} maxLength={40} placeholder="Name (optional)" aria-label="Name" readOnly={preview} {...takeKeys} onChange={(event) => setDraft((d) => ({ ...d, label: event.target.value }))} onKeyDown={(event) => event.key === "Enter" && !event.repeat && save()} />
        </div>
        <div className="nova-w-alarm-days" role="group" aria-label="Wochentage (keiner: einmal)">
          {DAY_ORDER.map((day) => (
            <button type="button" key={day} aria-pressed={draft.days.includes(day)} onClick={() => setDraft((d) => ({ ...d, days: d.days.includes(day) ? d.days.filter((x) => x !== day) : [...d.days, day] }))}>
              {WEEKDAY[day]}
            </button>
          ))}
          <span className="nova-w-alarm-days-word">{daysWords(draft.days)}</span>
        </div>
        <div className="nova-w-row">
          <Btn tone="primary" disabled={!parseTime(draft.time) || full} onClick={save}>
            {draft.id ? <Check size={14} /> : <Plus size={14} />} {draft.id ? "Speichern" : "Wecker stellen"}
          </Btn>
          {draft.id && <Btn onClick={() => setDraft(EMPTY_DRAFT)}>Abbrechen</Btn>}
          <span className="nova-w-alarm-snooze-pick">
            <Chips label="Schlummern" value={snoozeOf(config)} options={[5, 10, 15].map((value) => ({ value, label: `${value}′` }))} onChange={(snooze) => setConfig({ snooze })} />
          </span>
        </div>
      </div>
      <p className="nova-w-foot">Klingelt, solange NOVA läuft – nicht im Ruhezustand oder wenn der PC aus ist.</p>
    </div>
  );
}

export const alarmWidget = defineWidget<AlarmConfig>({
  kind: "alarm",
  name: "Wecker",
  description: "Wecker für Uhrzeiten – einmal oder an Wochentagen, mit Gong, Nachricht und Schlummern.",
  category: "time",
  icon: AlarmClock,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { snooze: 5 },
  keywords: "wecker alarm uhrzeit erinnerung klingeln schlummern snooze aufstehen morgens",
  cardWidth: 310,
  Tile: AlarmTile,
  Card: AlarmCard,
});
