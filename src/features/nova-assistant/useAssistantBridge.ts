import { emit, listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { NAV_ITEMS } from "@/app/navigation";
import { isDesktop } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { ASSISTANT_EVENTS } from "./types";

/**
 * Main window side of the assistant: keeps the dot and panel in the user's
 * accent and motion settings, and opens the pages they link to.
 */
export function useAssistantBridge(): void {
  const accent = useSettings((s) => s.accent);
  const transparency = useSettings((s) => s.transparency);
  const motion = useSettings((s) => s.motion);
  const displayName = useSettings((s) => s.displayName);
  const backdropGradient = useSettings((s) => s.backdropGradient);
  const uiFont = useSettings((s) => s.uiFont);
  const openAt = useUi((s) => s.openAt);

  useEffect(() => {
    if (!isDesktop()) return;
    emit(ASSISTANT_EVENTS.appearance, { accent, transparency, motion, displayName, backdropGradient, uiFont }).catch(() => {});
  }, [accent, transparency, motion, displayName, backdropGradient, uiFont]);

  useEffect(() => {
    if (!isDesktop()) return;
    const unlisten = listen<{ route?: unknown; section?: unknown }>(ASSISTANT_EVENTS.navigate, ({ payload }) => {
      // Any of NOVA's pages: the assistant, the tray, the phone and the dock's search all ask this way.
      const item = NAV_ITEMS.find(({ id }) => id === payload.route);
      if (item) openAt(item.id, typeof payload.section === "string" ? payload.section : undefined);
    });
    return () => void unlisten.then((stop) => stop());
  }, [openAt]);
}
