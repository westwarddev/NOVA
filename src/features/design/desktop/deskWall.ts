import { useQuery } from "@tanstack/react-query";
import { useLayoutEffect, useState } from "react";
import type { WallpaperInfo } from "@/design/wallpaper";
import { placed } from "@/features/desktop/wallpaper";
import { callNative, isDesktop } from "@/lib/native";
import type { DeskScreen } from "./icons";

/** The wallpaper as large as the screen: the preview shows a piece of it in its real size. */
async function drawWall(width: number, height: number): Promise<Blob> {
  const bytes = await callNative<ArrayBuffer>("wallpaper_image");
  const picture = await createImageBitmap(new Blob([bytes]));
  try {
    const canvas = new OffscreenCanvas(width, height);
    const pen = canvas.getContext("2d");
    if (!pen) throw new Error("Canvas is unavailable");
    pen.imageSmoothingQuality = "high";
    const whole = { w: width, h: height };
    // "Ausfüllen", as Windows comes; the preview is about the icons on it.
    const at = placed("fill", { w: picture.width, h: picture.height }, whole, { x: 0, y: 0, ...whole });
    pen.drawImage(picture, at.x, at.y, at.w, at.h);
    return await canvas.convertToBlob({ type: "image/jpeg", quality: 0.9 });
  } finally {
    picture.close();
  }
}

/** Address of the wallpaper at the screen's size, or null while there is none. */
export function useDeskWall(screen: DeskScreen | undefined): string | null {
  const info = useQuery({ queryKey: ["wallpaper", "info"], queryFn: () => callNative<WallpaperInfo | null>("wallpaper_info"), enabled: isDesktop(), refetchOnWindowFocus: true, staleTime: 15_000 });
  // Nobody sees more than this on a preview, and a picture of 8K would cost 130 MB on the way.
  const width = Math.min(screen?.width ?? 0, 3840);
  const height = screen ? Math.round((screen.height * width) / screen.width) : 0;
  const image = useQuery({
    queryKey: ["wallpaper", "desk", info.data?.fileName, info.data?.modifiedMs, info.data?.sizeBytes, width, height],
    queryFn: () => drawWall(width, height),
    enabled: Boolean(info.data) && width > 0,
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 30_000,
    retry: false,
  });
  const [url, setUrl] = useState<string | null>(null);
  useLayoutEffect(() => {
    if (!image.data) return;
    const created = URL.createObjectURL(image.data);
    setUrl(created);
    return () => {
      URL.revokeObjectURL(created);
      setUrl(null);
    };
  }, [image.data]);
  return url;
}
