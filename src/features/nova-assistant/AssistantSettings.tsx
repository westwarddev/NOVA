import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { Keyboard, Power } from "lucide-react";
import { useEffect, useState } from "react";
import { IslandIcon, TalkIcon } from "@/components/icons";
import { SettingCard, SettingLine, ShortcutRecorder } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { Switch } from "@/components/ui/Switch";
import { notifyError } from "@/features/notifications/store";
import { LiveCard } from "@/features/nova-live/LiveCard";
import { recordChange } from "@/features/settings/recent";
import { PrivacyNote, SettingsNotice, SettingsSection } from "@/features/settings/SettingsLayout";
import { callNative, isDesktop } from "@/lib/native";
import { useUi } from "@/stores/ui";
import { ASSISTANT_STATUS_KEY, assistantStatus, configureAssistant } from "./api";
import { shortcutText, toAccelerator } from "./shortcut";
import { ASSISTANT_EVENTS, type AssistantPrefsUpdate, type AssistantStatus } from "./types";

/** Shared with Settings → Start, so both switches stay in sync. */
const AUTOSTART_KEY = ["desktop", "autostart"] as const;

const TITLE = "Mit NOVA sprechen";
const DESCRIPTION = "NOVA wohnt in der Island oben am Bildschirm. Hier stellst du ein, wie du ein Gespräch startest und ob NOVA im Hintergrund da bleibt.";

/**
 * Settings → Mit NOVA sprechen (NOVA 2.0). The dot is gone: NOVA lives in the island, whose
 * look and place are set under NOVA Island. What is left here is how a conversation starts
 * and whether NOVA stays around. The preferences live on the Rust side.
 */
export function AssistantSettings() {
  const desktop = isDesktop();
  const client = useQueryClient();
  const navigate = useUi((s) => s.navigate);
  const { data: status } = useQuery({ queryKey: ASSISTANT_STATUS_KEY, queryFn: assistantStatus, enabled: desktop });
  const [rejected, setRejected] = useState<string | null>(null);

  const configure = useMutation({
    mutationFn: configureAssistant,
    onSuccess: (next) => {
      client.setQueryData(ASSISTANT_STATUS_KEY, next);
      setRejected(null);
    },
    onError: (error) => setRejected(error instanceof Error ? error.message : String(error)),
  });
  const { data: autostart } = useQuery({ queryKey: AUTOSTART_KEY, queryFn: () => callNative<boolean>("autostart_get"), enabled: desktop });
  const setAutostart = useMutation({
    mutationFn: (enabled: boolean) => callNative<boolean>("autostart_set", { enabled }),
    onSuccess: (enabled) => client.setQueryData(AUTOSTART_KEY, enabled),
    onError: (error) => notifyError("Der Autostart ließ sich nicht ändern", error),
  });

  useEffect(() => {
    if (!desktop) return;
    const unlisten = listen<AssistantStatus>(ASSISTANT_EVENTS.prefs, (event) => client.setQueryData(ASSISTANT_STATUS_KEY, event.payload));
    return () => void unlisten.then((stop) => stop());
  }, [client, desktop]);

  const update = (patch: Partial<AssistantPrefsUpdate>) => {
    if (!status) return;
    const { shortcut, background } = status;
    configure.mutate({ shortcut, background, ...patch });
  };
  // Recorded from keys, which the page's change log can't tell from typing: noted here.
  const setShortcut = (shortcut: string) => {
    update({ shortcut });
    recordChange("assistant", "Tastenkürzel");
  };

  if (!desktop) {
    return (
      <SettingsSection id="assistant" title={TITLE} description={DESCRIPTION} icon={TalkIcon}>
        <SettingsNotice>Das gibt es in der NOVA-Desktop-App.</SettingsNotice>
      </SettingsSection>
    );
  }

  const busy = !status || configure.isPending;
  const shortcutProblem = rejected ?? status?.shortcutError ?? null;
  const stays = status?.background ?? false;

  return (
    <SettingsSection id="assistant" title={TITLE} description={DESCRIPTION} icon={TalkIcon}>
      <SettingCard
        title="NOVA wohnt in der Island"
        description="Dort hört NOVA zu, antwortet, zeigt, wie lange es noch spricht, und fragt, bevor es etwas tut. Ist die Island aus, kommt sie nur dafür und geht danach wieder."
        icon={IslandIcon}
        actions={
          <Button size="sm" onClick={() => navigate("island")}>
            Island gestalten
          </Button>
        }
      >
        {null}
      </SettingCard>

      <SettingCard title="Gespräch starten" description="Mit „Hey NOVA“, zweimal Klatschen, einem Klick auf die Island oder diesem Kürzel." icon={Keyboard}>
        <SettingLine
          label="Tastenkürzel"
          description={
            shortcutProblem ? (
              <span role="alert" className="text-danger">
                {shortcutProblem}
              </span>
            ) : (
              "Startet ein Gespräch aus jeder App; noch einmal gedrückt, endet es. Klick auf das Feld und drück die neue Kombination."
            )
          }
        >
          <span className="flex items-center gap-1.5">
            {status && !status.shortcut && status.defaultShortcut && (
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => setShortcut(status.defaultShortcut)}>
                {shortcutText(status.defaultShortcut)} nehmen
              </Button>
            )}
            <ShortcutRecorder label="Tastenkürzel" value={shortcutText(status?.shortcut ?? "")} disabled={busy} clearable onChange={(recorded) => setShortcut(toAccelerator(recorded))} />
          </span>
        </SettingLine>
      </SettingCard>

      <LiveCard />

      <SettingCard title="Im Hintergrund" description="Damit NOVA auch da ist, wenn sein Fenster zu ist." icon={Power}>
        <SettingLine label="Im Hintergrund verfügbar bleiben" description="Schließt du NOVAs Fenster, bleiben Island, Tastenkürzel und „Hey NOVA“ da. Beenden über das Symbol im Infobereich oder das Menü der Island.">
          <Switch label="Im Hintergrund verfügbar bleiben" checked={stays} disabled={busy} onChange={(background) => update({ background })} />
        </SettingLine>
        <SettingLine label="Mit Windows starten" description="NOVA startet im Hintergrund, nur mit der Island. So ist es nach jedem Neustart da.">
          <Switch label="Mit Windows starten" checked={autostart ?? false} disabled={autostart === undefined || setAutostart.isPending} onChange={(enabled) => setAutostart.mutate(enabled)} />
        </SettingLine>
      </SettingCard>

      <PrivacyNote>Die Island benutzt dein Mikrofon nie von selbst und nimmt nie deinen Bildschirm auf. Nur „Hey NOVA“, das Doppelklatschen und NOVA Live hören zu, und nur, solange du sie einschaltest.</PrivacyNote>
    </SettingsSection>
  );
}
