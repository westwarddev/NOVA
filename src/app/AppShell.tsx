import { MotionConfig, motion } from "motion/react";
import { NAV_ITEMS, type RouteId } from "./navigation";
import { listen } from "@tauri-apps/api/event";
import { Suspense, useEffect, useRef } from "react";
import { Backdrop } from "@/components/layout/Backdrop";
import { Sidebar } from "@/components/layout/Sidebar";
import { TitleBar } from "@/components/layout/TitleBar";
import { useMaximized } from "@/components/layout/WindowControls";
import { Skeleton } from "@/components/ui/Skeleton";
import { useThemeSync } from "@/design/theme";
import { useWallpaperAccentSync } from "@/design/wallpaper";
import { CommandPalette } from "@/features/command-palette/CommandPalette";
import { PairDialog } from "@/features/companion/PairDialog";
import { useDesktopSync } from "@/features/desktop/useDesktopSync";
import { useMainWindowReady } from "@/features/desktop/useMainWindowReady";
import { useAssistantBridge } from "@/features/nova-assistant/useAssistantBridge";
import {
  NotificationCenter,
  Toaster,
} from "@/features/notifications/NotificationUI";
import { usePluginSync } from "@/features/plugins/usePluginSync";
import { useReminders } from "@/features/productivity/reminders";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import {
  ConsentDialog,
  usePageTracking,
} from "@/features/telemetry/ConsentDialog";
import { Tour } from "@/features/tour/Tour";
import { UpdateBanner, useStartupUpdates } from "@/features/updates/UpdateUI";
import { WhatsNewDialog } from "@/features/updates/WhatsNew";
import { type MotionPreference, useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { ROUTES } from "./routes";
import { useGlobalShortcuts } from "./useGlobalShortcuts";

const REDUCED_MOTION: Record<MotionPreference, "user" | "always" | "never"> = {
  system: "user",
  reduced: "always",
  full: "never",
};

export function AppShell() {
  useThemeSync();
  useWallpaperAccentSync();
  useGlobalShortcuts();
  useReminders();
  useDesktopSync();
  useAssistantBridge();
  useStartupUpdates();
  usePageTracking();
  usePluginSync();
  // Last: its answer brings what the page missed, and everything above listens by then.
  useMainWindowReady();
  const route = useUi((s) => s.route);
  const pluginPage = useUi((s) => s.pluginPage);
  const motionPreference = useSettings((s) => s.motion);
  const mainRef = useRef<HTMLElement>(null);
  const Page = ROUTES[route];

  useEffect(() => {
    mainRef.current?.scrollTo({ top: 0 });
  }, [route]);

  // The dock asks for a page: its workshop in the Design Studio, or the Live page (weather).
  useEffect(() => {
    if (!isDesktop()) return;
    const stop = listen<string>("nova://open", ({ payload }) => {
      if (payload === "dock") useUi.getState().openDesign("dock");
      else if (NAV_ITEMS.some((item) => item.id === payload)) useUi.getState().navigate(payload as RouteId);
    });
    return () => void stop.then((unlisten) => unlisten());
  }, []);

  // The window itself is transparent: the shell draws its rounded corners, square when maximized.
  const maximized = useMaximized();
  const framed = isDesktop() && !maximized;
  useEffect(() => {
    if (!isDesktop()) return;
    document.documentElement.dataset.window = maximized
      ? "maximized"
      : "framed";
  }, [maximized]);

  return (
    <MotionConfig reducedMotion={REDUCED_MOTION[motionPreference]}>
      {/* overflow-clip (not hidden): the shell must never be scrolled programmatically, e.g. by scrollIntoView. */}
      {/* NOVA 2.0: the top bar across the window, the rail floating at the left below it. */}
      <div
        className={cn(
          "relative flex h-full flex-col overflow-clip bg-canvas",
          framed && "nova-window-frame",
        )}
      >
        <Backdrop />
        <TitleBar />
        <div className="relative flex min-h-0 flex-1">
          <Sidebar />
          {/* relative: absolutely positioned descendants (e.g. sr-only live regions) stay inside the scroll area. */}
          <main
            ref={mainRef}
            id="main"
            tabIndex={-1}
            className="relative min-h-0 flex-1 overflow-y-auto outline-none"
          >
            {/* Each page fades in on its own. No exit animation: waiting for the old page to
                finish leaving could hang and leave the area empty (seen in the picture tests). */}
            <motion.div
              key={
                pluginPage
                  ? `${route}:${pluginPage.pluginId}:${pluginPage.pageId}`
                  : route
              }
              initial={{ opacity: 0, y: 10 }}
              animate={{
                opacity: 1,
                y: 0,
                transition: { duration: 0.26, ease: [0.22, 1, 0.36, 1] },
              }}
            >
              <Suspense fallback={<PageFallback />}>
                <Page />
              </Suspense>
            </motion.div>
          </main>
        </div>
        <CommandPalette />
        <NotificationCenter />
        <Toaster />
        <UpdateBanner />
        <WhatsNewDialog />
        <ConsentDialog />
        <PairDialog />
        <Tour />
      </div>
    </MotionConfig>
  );
}

function PageFallback() {
  return (
    <div
      className="mx-auto grid max-w-[1440px] grid-cols-12 gap-4 px-7 pt-3"
      aria-busy="true"
      aria-label="Wird geladen"
    >
      <Skeleton className="col-span-8 h-52 rounded-widget" />
      <Skeleton className="col-span-4 h-52 rounded-widget" />
      <Skeleton className="col-span-4 h-72 rounded-widget" />
      <Skeleton className="col-span-4 h-72 rounded-widget" />
      <Skeleton className="col-span-4 h-72 rounded-widget" />
    </div>
  );
}
