import { useQuery } from "@tanstack/react-query";
import { Camera, Check, FolderOpen, Image as ImageIcon, ImageOff, ScanLine } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import type { WallpaperInfo } from "@/design/wallpaper";
import { callNative, isDesktop } from "@/lib/native";
import { CardHead, TileBox } from "../../kit";
import { useNow } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import { agoWords, DAY, TileButton } from "../extra";
import { fileSize, sampleShots, type Shots } from "../extra-more";
import "./shotbtn-wallinfo.css";

// Screenshot-Knopf: one click opens Windows' snipping bar, the newest screenshot shows on it.
// Hintergrundbild: the current desktop wallpaper, small, with what NOVA knows about the file.
// Rust: dock/extras.rs (dock_extras_shot, dock_extras_shots) and wallpaper.rs.

// ===========================================================================
// Screenshot-Knopf
// ===========================================================================

type ShotState = "idle" | "done" | "failed";

function Hit({ preview, label, state, wide, onClick, children }: { preview: boolean; label: string; state: ShotState; wide?: boolean; onClick: () => void; children: ReactNode }) {
  const common = { className: "pk-shotbtn-wallinfo-hit", "data-state": state === "idle" ? undefined : state, "data-wide": wide || undefined };
  // In a picture (the drawer's own button around it) only the look.
  if (preview) return <span {...common}>{children}</span>;
  return (
    <button type="button" {...common} aria-label={label} title={label} onClick={onClick}>
      {children}
    </button>
  );
}

function ShotBtnTile({ preview, size }: DockWidgetProps) {
  const live = !preview && isDesktop();
  const query = useQuery({ queryKey: ["dock", "shots", 1], queryFn: () => callNative<Shots>("dock_extras_shots", { most: 1 }), enabled: live, refetchInterval: 20_000, retry: false });
  const shots = preview ? sampleShots(Date.now()) : query.data;
  const newest = shots?.shots[0] ?? null;
  const now = useNow(60_000, live && size !== "s");
  const [state, setState] = useState<ShotState>("idle");
  // The answer ("Los!") stays for a moment; the timer goes with the tile.
  useEffect(() => {
    if (state === "idle") return;
    const timer = setTimeout(() => setState("idle"), 1800);
    return () => clearTimeout(timer);
  }, [state]);
  const take = () => {
    if (!live) return;
    callNative<void>("dock_extras_shot", { action: "take", id: null }).then(
      () => setState("done"),
      () => setState("failed"),
    );
  };
  const folder = () => {
    if (!live) return;
    callNative<void>("dock_extras_shot", { action: "folder", id: null }).catch(() => setState("failed"));
  };
  const wide = size === "l";
  const word = state === "done" ? "Los!" : state === "failed" ? "Ging nicht" : "Screenshot";
  const sub = state === "done" ? "Bereich aufziehen" : state === "failed" ? "Nochmal?" : newest ? agoWords(newest.at, now) : "Ein Klick";
  return (
    <TileBox className="pk-shotbtn-wallinfo-tile">
      <Hit preview={preview} label="Screenshot aufnehmen" state={state} wide={wide} onClick={take}>
        <span className="pk-shotbtn-wallinfo-pic" aria-hidden>
          {newest?.thumb ? <img src={newest.thumb} alt="" draggable={false} /> : <ScanLine size="1.3em" />}
          {newest?.thumb && <span className="pk-shotbtn-wallinfo-badge">{state === "done" ? <Check size="0.95em" strokeWidth={3} /> : <Camera size="0.95em" strokeWidth={2.4} />}</span>}
        </span>
        {size !== "s" && (
          <span className="nova-w-stack">
            <b className="nova-w-mid">{word}</b>
            <span className="nova-w-small">{sub}</span>
          </span>
        )}
      </Hit>
      {wide && (
        <TileButton preview={preview} label="Screenshot-Ordner öffnen" className="pk-shotbtn-wallinfo-folder pk-shotbtn-wallinfo-wide" onClick={folder}>
          <FolderOpen size="1em" />
        </TileButton>
      )}
    </TileBox>
  );
}

export const shotbtnWidget = defineWidget<Record<string, unknown>>({
  kind: "shotbtn",
  name: "Screenshot-Knopf",
  description: "Ein Klick und Windows' Ausschneiden-Leiste ist da – mit deinem letzten Screenshot darauf.",
  category: "work",
  icon: Camera,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "screenshot bildschirmfoto knopf ausschneiden snipping aufnehmen foto bildschirm capture schnappschuss",
  Tile: ShotBtnTile,
});

// ===========================================================================
// Hintergrundbild
// ===========================================================================

interface WallThumb {
  url: string;
  /** The wallpaper's own size. */
  width: number;
  height: number;
}

function toDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => (typeof reader.result === "string" ? resolve(reader.result) : reject(new Error("Kein Bild")));
    reader.onerror = () => reject(new Error("Kein Bild"));
    reader.readAsDataURL(blob);
  });
}

/** The wallpaper as a small picture (once per file; the bytes are read, decoded and dropped). */
async function wallThumb(): Promise<WallThumb> {
  const bytes = await callNative<ArrayBuffer>("wallpaper_image");
  const picture = await createImageBitmap(new Blob([bytes]));
  try {
    const width = 480;
    const height = 270;
    const canvas = new OffscreenCanvas(width, height);
    const pen = canvas.getContext("2d");
    if (!pen) throw new Error("Canvas is unavailable");
    pen.imageSmoothingQuality = "high";
    const scale = Math.max(width / picture.width, height / picture.height);
    const w = picture.width * scale;
    const h = picture.height * scale;
    pen.drawImage(picture, (width - w) / 2, (height - h) / 2, w, h);
    const blob = await canvas.convertToBlob({ type: "image/jpeg", quality: 0.82 });
    return { url: await toDataUrl(blob), width: picture.width, height: picture.height };
  } finally {
    picture.close();
  }
}

/** A made-up wallpaper for the gallery. */
function sampleWall(): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 90"><defs><linearGradient id="s" x1="0" y1="0" x2="0.8" y2="1"><stop offset="0" stop-color="#1e3a8a"/><stop offset="0.55" stop-color="#7c3aed"/><stop offset="1" stop-color="#fb923c"/></linearGradient></defs><rect width="160" height="90" fill="url(#s)"/><circle cx="118" cy="30" r="9" fill="#fde68a" opacity="0.9"/><path d="M0 90 L0 64 L26 42 L44 58 L70 34 L100 62 L124 48 L160 70 L160 90 Z" fill="#0f172a" opacity="0.85"/><path d="M0 90 L0 76 L30 64 L58 78 L92 66 L130 80 L160 72 L160 90 Z" fill="#020617" opacity="0.9"/></svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

type Wall = { state: "loading" } | { state: "none" } | { state: "ready"; info: WallpaperInfo; thumb: WallThumb | null };

function useWall(preview: boolean): Wall {
  const live = !preview && isDesktop();
  const info = useQuery({ queryKey: ["wallpaper", "info"], queryFn: () => callNative<WallpaperInfo | null>("wallpaper_info"), enabled: live, refetchOnWindowFocus: true, staleTime: 15_000, refetchInterval: 60_000, retry: false });
  const thumb = useQuery({
    queryKey: ["dock", "wallthumb", info.data?.fileName, info.data?.modifiedMs, info.data?.sizeBytes],
    queryFn: wallThumb,
    enabled: live && Boolean(info.data),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 60_000,
    retry: false,
  });
  if (preview) return { state: "ready", info: { fileName: "Bergsee.jpg", modifiedMs: Date.now() - 3 * DAY, sizeBytes: 2_516_582 }, thumb: { url: sampleWall(), width: 3840, height: 2160 } };
  if (info.data === null || (info.isError && !info.data)) return { state: "none" };
  if (!info.data) return { state: "loading" };
  return { state: "ready", info: info.data, thumb: thumb.data ?? null };
}

const nameOf = (file: string) => file.replace(/\.[^.]+$/, "") || file;
const extOf = (file: string) => (/\.([^.]+)$/.exec(file)?.[1] ?? "").toUpperCase();

function WallTile({ preview, size }: DockWidgetProps) {
  const wall = useWall(preview);
  const big = size === "l";
  const thumb = wall.state === "ready" ? wall.thumb : null;
  const empty = wall.state === "none";
  const resolution = thumb ? `${thumb.width}×${thumb.height}` : null;
  return (
    <TileBox className="pk-shotbtn-wallinfo-tile" tone={empty ? "idle" : undefined}>
      <span className="pk-shotbtn-wallinfo-wall" data-big={big || undefined} aria-hidden>
        {thumb ? <img src={thumb.url} alt="" draggable={false} /> : empty ? <ImageOff size="1.3em" /> : <ImageIcon size="1.3em" />}
      </span>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-mid">{empty ? "Einfarbig" : big && wall.state === "ready" ? nameOf(wall.info.fileName) : "Hintergrund"}</b>
          <span className="nova-w-small">{empty ? "kein Bild" : wall.state !== "ready" ? "…" : big ? [resolution, fileSize(wall.info.sizeBytes)].filter(Boolean).join(" · ") : nameOf(wall.info.fileName)}</span>
        </span>
      )}
    </TileBox>
  );
}

function WallCard({ preview }: DockWidgetProps) {
  const wall = useWall(preview);
  const now = useNow(60_000, !preview && isDesktop());
  const thumb = wall.state === "ready" ? wall.thumb : null;
  return (
    <div className="nova-w-card nova-w-extra-card">
      <CardHead icon={ImageIcon} title="Hintergrundbild" />
      {wall.state === "loading" ? (
        <p className="nova-w-empty">Ich schaue nach deinem Hintergrund …</p>
      ) : wall.state === "none" ? (
        <p className="nova-w-empty">Dein Desktop hat kein Hintergrundbild – nur eine Farbe. Stell in Windows unter Personalisierung ein Bild ein, dann zeige ich es hier.</p>
      ) : (
        <>
          <div className="pk-shotbtn-wallinfo-view">{thumb ? <img src={thumb.url} alt="Dein Hintergrundbild" draggable={false} /> : <ImageIcon size={28} />}</div>
          <div className="pk-shotbtn-wallinfo-name">
            <b title={wall.info.fileName}>{nameOf(wall.info.fileName)}</b>
            <small>{extOf(wall.info.fileName) ? `${extOf(wall.info.fileName)}-Datei` : "Bilddatei"}</small>
          </div>
          <dl className="pk-shotbtn-wallinfo-facts">
            <div>
              <dt>Auflösung</dt>
              <dd>{thumb ? `${thumb.width}×${thumb.height}` : "–"}</dd>
            </div>
            <div>
              <dt>Größe</dt>
              <dd>{fileSize(wall.info.sizeBytes)}</dd>
            </div>
            <div>
              <dt>Geändert</dt>
              <dd>{wall.info.modifiedMs ? agoWords(wall.info.modifiedMs, now) : "–"}</dd>
            </div>
          </dl>
        </>
      )}
    </div>
  );
}

export const wallinfoWidget = defineWidget<Record<string, unknown>>({
  kind: "wallinfo",
  name: "Hintergrundbild",
  description: "Dein aktuelles Desktop-Hintergrundbild klein im Dock – mit Auflösung und Größe in der Karte.",
  category: "info",
  icon: ImageIcon,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "hintergrund hintergrundbild wallpaper desktop bild hintergrundbild desktopbild hintergrundfoto",
  cardWidth: 300,
  Tile: WallTile,
  Card: WallCard,
});
