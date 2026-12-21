import { useEffect, useState } from "react";
import { callNative, isDesktop } from "@/lib/native";
import { type LightMap, lightMap } from "./contrast";
import type { Rect } from "./layout";

/** How Windows lays the picture on a display; mirrors `WallFit` in desktop_layer/wall.rs. */
export type WallFit = "fill" | "fit" | "stretch" | "center" | "tile" | "span";

/** Mirrors `WallInfo` in desktop_layer/wall.rs. */
export interface WallInfo {
  /** Changes whenever the wallpaper does. */
  stamp: string;
  hasPicture: boolean;
  fit: WallFit;
  /** The colour around (or instead of) the picture. */
  color: string;
  /** The display in physical pixels, and all displays together ("span"), seen from this one. */
  display: { w: number; h: number };
  all: Rect;
}

/** A display's wallpaper, ready for glass: blurred once, small, and how bright it is where. */
export interface Wall {
  url: string;
  light: LightMap;
}

/** Width of the blurred picture: it is all fog anyway, and small ones cost nothing to keep. */
const WIDTH = 480;
const MAP = { columns: 64, rows: 36 } as const;

/** Where the picture lies on the display (physical px), as Windows draws it. "tile": one tile. */
export function placed(fit: WallFit, picture: { w: number; h: number }, display: { w: number; h: number }, all: Rect): Rect {
  const room: Rect = fit === "span" ? all : { x: 0, y: 0, w: display.w, h: display.h };
  if (fit === "tile") return { x: 0, y: 0, w: picture.w, h: picture.h };
  if (fit === "stretch") return room;
  const across = room.w / picture.w;
  const down = room.h / picture.h;
  const scale = fit === "center" ? 1 : fit === "fit" ? Math.min(across, down) : Math.max(across, down);
  const [w, h] = [picture.w * scale, picture.h * scale];
  return { x: room.x + (room.w - w) / 2, y: room.y + (room.h - h) / 2, w, h };
}

const urlOf = (canvas: OffscreenCanvas) => canvas.convertToBlob({ type: "image/jpeg", quality: 0.86 }).then((blob) => URL.createObjectURL(blob));

/** Draws a display's desktop small, blurs it once and measures it. `picture` null: a plain colour. */
export async function prepareWall(picture: ImageBitmap | null, info: Pick<WallInfo, "fit" | "color" | "display" | "all">): Promise<Wall> {
  const scale = WIDTH / info.display.w;
  const height = Math.max(1, Math.round(info.display.h * scale));
  const sharp = new OffscreenCanvas(WIDTH, height);
  const draw = sharp.getContext("2d")!;
  draw.fillStyle = info.color;
  draw.fillRect(0, 0, WIDTH, height);
  if (picture) {
    const at = placed(info.fit, { w: picture.width, h: picture.height }, info.display, info.all);
    if (info.fit === "tile") for (let y = 0; y < info.display.h; y += at.h) for (let x = 0; x < info.display.w; x += at.w) draw.drawImage(picture, x * scale, y * scale, at.w * scale, at.h * scale);
    else draw.drawImage(picture, at.x * scale, at.y * scale, at.w * scale, at.h * scale);
  }
  const small = new OffscreenCanvas(MAP.columns, MAP.rows);
  const measure = small.getContext("2d", { willReadFrequently: true })!;
  measure.imageSmoothingQuality = "high";
  measure.drawImage(sharp, 0, 0, MAP.columns, MAP.rows);
  const light = lightMap(measure.getImageData(0, 0, MAP.columns, MAP.rows).data, MAP.columns, MAP.rows);
  // A little larger than the canvas, or the blur fades to nothing along the edges.
  const fog = new OffscreenCanvas(WIDTH, height);
  const blur = fog.getContext("2d")!;
  blur.drawImage(sharp, 0, 0);
  blur.filter = "blur(13px) saturate(1.3)";
  blur.drawImage(sharp, -16, -16, WIDTH + 32, height + 32);
  return { url: await urlOf(fog), light };
}

/** The glass for one display's desktop, from its own wallpaper. Looked at again when `turn` changes (the wallpaper did). */
export function useWall(display: string | null, turn: number | string = 0): Wall | null {
  const [wall, setWall] = useState<(Wall & { stamp: string }) | null>(null);
  useEffect(() => {
    if (!isDesktop() || !display) return;
    let alive = true;
    void (async () => {
      const info = await callNative<WallInfo>("desktop_layer_wall", { display });
      if (!alive) return;
      let picture: ImageBitmap | null = null;
      if (info.hasPicture) {
        const bytes = await callNative<ArrayBuffer>("desktop_layer_wall_image", { display }).catch(() => null);
        if (bytes && alive) picture = await createImageBitmap(new Blob([bytes])).catch(() => null);
      }
      if (!alive) return picture?.close();
      const next = await prepareWall(picture, info);
      picture?.close();
      if (!alive) return URL.revokeObjectURL(next.url);
      setWall((before) => {
        if (before) URL.revokeObjectURL(before.url);
        return { ...next, stamp: info.stamp };
      });
    })().catch(() => {});
    return () => {
      alive = false;
    };
  }, [display, turn]);
  return wall;
}

/** The same from what the page shows already (the studio's stage): a picture's address, or a plain colour ("#1b2740"). */
export function useWallFrom(url: string | null): Wall | null {
  const [wall, setWall] = useState<{ from: string; wall: Wall } | null>(null);
  useEffect(() => {
    if (!url || typeof createImageBitmap !== "function" || typeof OffscreenCanvas === "undefined") return;
    let alive = true;
    void (async () => {
      const plain = /^#[0-9a-f]{6}$/i.test(url);
      let picture: ImageBitmap | null = null;
      if (!plain) {
        const image = new Image();
        image.src = url;
        await image.decode();
        picture = await createImageBitmap(image);
      }
      const display = { w: 1280, h: 720 };
      const next = await prepareWall(picture, { fit: "fill", color: plain ? url : "#000000", display, all: { x: 0, y: 0, ...display } });
      picture?.close();
      if (!alive) return URL.revokeObjectURL(next.url);
      setWall((before) => {
        if (before) URL.revokeObjectURL(before.wall.url);
        return { from: url, wall: next };
      });
    })().catch(() => {});
    return () => {
      alive = false;
    };
  }, [url]);
  return wall && wall.from === url ? wall.wall : null;
}
