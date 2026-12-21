import { type ComponentType, lazy } from "react";
import type { RouteId } from "./navigation";

// Feature modules are code-split so startup only loads what the first page needs.
const HomePage = lazy(() => import("@/features/home/HomePage"));
const DesignPage = lazy(() => import("@/features/design/DesignPage"));
const CleanupPage = lazy(() => import("@/features/cleanup/CleanupPage"));
const SystemPage = lazy(() => import("@/features/system/SystemPage"));
const AppsPage = lazy(() => import("@/features/apps/AppsPage"));
const AiPage = lazy(() => import("@/features/ai/AiPage"));
const ProductivityPage = lazy(() => import("@/features/productivity/ProductivityPage"));
const RoutinesPage = lazy(() => import("@/features/routines/RoutinesPage"));
const MailPage = lazy(() => import("@/features/mail/MailPage"));
const IslandPage = lazy(() => import("@/features/island/IslandPage"));
const DiscordPage = lazy(() => import("@/features/discord/DiscordPage"));
const MediaPage = lazy(() => import("@/features/media/MediaPage"));
const FilesPage = lazy(() => import("@/features/files/FilesPage"));
const LivePage = lazy(() => import("@/features/live/LivePage"));
const WidgetStudioPage = lazy(() => import("@/features/studio/WidgetStudioPage"));
const PluginsPage = lazy(() => import("@/features/plugins/PluginsPage"));
const SettingsPage = lazy(() => import("@/features/settings/SettingsPage"));

/** Exhaustive by type: adding a RouteId without a page fails to compile. */
export const ROUTES: Record<RouteId, ComponentType> = {
  home: HomePage,
  design: DesignPage,
  cleanup: CleanupPage,
  system: SystemPage,
  apps: AppsPage,
  ai: AiPage,
  mail: MailPage,
  productivity: ProductivityPage,
  routines: RoutinesPage,
  island: IslandPage,
  discord: DiscordPage,
  media: MediaPage,
  files: FilesPage,
  live: LivePage,
  studio: WidgetStudioPage,
  plugins: PluginsPage,
  settings: SettingsPage,
};
