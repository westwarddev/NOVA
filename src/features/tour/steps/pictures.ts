import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { useWallpaperBackdrop } from "@/design/wallpaper";
import { DOCK_APPS_KEY, dockApps } from "@/features/dock/api";
import { SAMPLE_DOCK_APPS } from "@/features/dock/sampleApps";
import type { DockApp } from "@/features/dock/types";
import { isDesktop } from "@/lib/native";

/** How many open apps that aren't pinned still find room on a small desktop. */
const ALSO_OPEN = 3;

/** The user's own wallpaper and apps for the small desktops, or examples until they are known. */
export function usePictures(): { wallpaper: string | null; apps: readonly DockApp[] } {
  const desktop = isDesktop();
  const wallpaper = useWallpaperBackdrop(desktop);
  const { data } = useQuery({ queryKey: DOCK_APPS_KEY, queryFn: dockApps, enabled: desktop, staleTime: 30_000 });
  const apps = useMemo(() => (data?.length ? [...data.filter((app) => app.pinned), ...data.filter((app) => !app.pinned).slice(0, ALSO_OPEN)] : SAMPLE_DOCK_APPS), [data]);
  return { wallpaper, apps };
}
