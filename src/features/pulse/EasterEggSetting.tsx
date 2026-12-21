import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { SettingLine } from "@/components/settings-kit";
import { Switch } from "@/components/ui/Switch";
import { notifyError } from "@/features/notifications/store";
import { callNative, isDesktop } from "@/lib/native";

const KEY = ["pulse", "enabled"] as const;

/**
 * The one thing NOVA says about its Easter egg: that there is one, and a switch for it.
 * What it is and how to find it stays unsaid, here and everywhere else. Only the desktop
 * app has it, so the browser preview shows no row.
 */
export function EasterEggSetting() {
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState(false);
  const { data: enabled } = useQuery({ queryKey: KEY, queryFn: () => callNative<boolean>("pulse_get_enabled"), enabled: isDesktop(), staleTime: Number.POSITIVE_INFINITY, retry: false });
  if (typeof enabled !== "boolean") return null;

  const change = async (next: boolean) => {
    setBusy(true);
    try {
      queryClient.setQueryData(KEY, await callNative<boolean>("pulse_set_enabled", { enabled: next }));
    } catch (error) {
      notifyError("Das Easter Egg ließ sich nicht umschalten", error);
    } finally {
      setBusy(false);
    }
  };

  return (
    <SettingLine label="Easter Egg" description="In NOVA ist etwas versteckt. Was es ist und wie du es findest, verraten wir nicht.">
      <Switch checked={enabled} label="Easter Egg" disabled={busy} onChange={(next) => void change(next)} />
    </SettingLine>
  );
}
