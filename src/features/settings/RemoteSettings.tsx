import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CircleAlert, CircleCheck, Copy, MonitorSmartphone, Power, RadioTower, ShieldCheck, TriangleAlert, Zap } from "lucide-react";
import { useState } from "react";
import { SettingCard, SettingLine, SliderRow } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { Switch } from "@/components/ui/Switch";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { callNative, isDesktop } from "@/lib/native";
import { useUi } from "@/stores/ui";
import { SettingsNotice, SettingsSection } from "./SettingsLayout";

/** Mirrors `RemoteView` in src-tauri/src/remote/mod.rs. */
export interface RemoteView {
  enabled: boolean;
  requireFingerprint: boolean;
  graceSeconds: number;
  companion: boolean;
  phones: number;
  relayConfigured: boolean;
  relay: { state: "off" | "connecting" | "connected" | "error"; error: string | null; lastContact: number | null; phones: number };
  wakeHelper: boolean;
  mac: string | null;
  macOverride: string | null;
  broadcast: string[];
  events: { at: number; phone: string; action: "shutdown" | "restart" | "status" | "abort"; path: "local" | "relay"; ok: boolean; message: string }[];
}

/** Mirrors `wol::Check`. */
export interface WolCheck {
  items: { level: "ok" | "warn" | "bad"; text: string }[];
  adapter: string | null;
  mac: string | null;
  broadcast: string[];
}

export const REMOTE_KEY = ["remote"];
const ACTIONS: Record<RemoteView["events"][number]["action"], string> = { shutdown: "Herunterfahren", restart: "Neustart", status: "Status", abort: "Abbrechen" };

/** Words for the relay link's state. */
export function relayLine(view: Pick<RemoteView, "enabled" | "relayConfigured" | "relay">): { text: string; tone: "ok" | "warn" | "off" } {
  if (!view.enabled) return { text: "Aus", tone: "off" };
  if (!view.relayConfigured) return { text: "Nur im Heimnetz: NOVA-Relay ist nicht eingerichtet (Discord-Tab).", tone: "warn" };
  switch (view.relay.state) {
    case "connected":
      return { text: `Von unterwegs erreichbar über dein Relay (${view.relay.phones} ${view.relay.phones === 1 ? "Handy" : "Handys"}).`, tone: "ok" };
    case "connecting":
      return { text: "Verbinde mit dem Relay …", tone: "warn" };
    case "error":
      return { text: `Relay nicht erreichbar: ${view.relay.error ?? "unbekannter Fehler"}`, tone: "warn" };
    default:
      return { text: "Startet …", tone: "warn" };
  }
}

/** Settings → Fernsteuerung: the phone shuts this PC down, restarts it and wakes it. */
export function RemoteSettings() {
  const client = useQueryClient();
  const navigate = useUi((s) => s.navigate);
  const { data: view } = useQuery({ queryKey: REMOTE_KEY, queryFn: () => callNative<RemoteView>("remote_status"), enabled: isDesktop(), refetchInterval: 10_000 });
  const [check, setCheck] = useState<WolCheck | null>(null);
  const [wakeKey, setWakeKey] = useState<{ relay: string; credential: string; command: string } | null>(null);
  const [mac, setMac] = useState<string | null>(null);

  const save = (data: RemoteView) => client.setQueryData(REMOTE_KEY, data);
  const configure = useMutation({
    mutationFn: (update: { enabled?: boolean; requireFingerprint?: boolean; graceSeconds?: number; macOverride?: string }) => callNative<RemoteView>("remote_configure", update),
    onSuccess: save,
    onError: (error) => notifyError("Das ließ sich nicht speichern", error),
  });
  const runCheck = useMutation({ mutationFn: () => callNative<WolCheck>("remote_wol_check"), onSuccess: setCheck, onError: (error) => notifyError("Die Prüfung hat nicht geklappt", error) });
  const newWakeKey = useMutation({
    mutationFn: () => callNative<{ relay: string; credential: string; command: string }>("remote_wake_key"),
    onSuccess: (data) => {
      setWakeKey(data);
      void client.invalidateQueries({ queryKey: REMOTE_KEY });
    },
    onError: (error) => notifyError("Kein Schlüssel für den Weck-Helfer", error),
  });
  const forgetWake = useMutation({ mutationFn: () => callNative<RemoteView>("remote_wake_forget"), onSuccess: save });

  const title = "Fernsteuerung";
  const description = "Mit NOVA Companion den PC herunterfahren, neu starten, fragen, ob er an ist, und ihn per Wake-on-LAN starten, auch von unterwegs.";
  if (!isDesktop()) {
    return (
      <SettingsSection id="remote" title={title} description={description} icon={MonitorSmartphone}>
        <SettingsNotice>Das gibt es in der NOVA-Desktop-App.</SettingsNotice>
      </SettingsSection>
    );
  }
  if (!view) return null;
  const relay = relayLine(view);

  return (
    <SettingsSection id="remote" title={title} description={description} icon={MonitorSmartphone}>
      {!view.companion && (
        <SettingsNotice>
          Dafür braucht es das Plugin „NOVA Companion“ und ein gekoppeltes Handy.{" "}
          <button type="button" className="text-accent underline-offset-2 hover:underline" onClick={() => navigate("plugins")}>
            Zu den Plugins
          </button>
        </SettingsNotice>
      )}
      <SettingCard title="Handy als Fernbedienung" icon={Power}>
        <SettingLine
          label="Fernsteuerung"
          description={view.enabled ? `An. ${view.phones} ${view.phones === 1 ? "gekoppeltes Handy darf" : "gekoppelte Handys dürfen"} den PC herunterfahren, neu starten und nach seinem Status fragen.` : "Aus. Kein Handy kann den PC herunterfahren oder neu starten."}
        >
          <Switch label="Fernsteuerung" checked={view.enabled} disabled={configure.isPending || !view.companion} onChange={(enabled) => configure.mutate({ enabled })} />
        </SettingLine>
        <SettingLine label="Mit Fingerabdruck bestätigen" description="Herunterfahren und Neustart nur, wenn du am Handy mit Fingerabdruck oder Gesicht bestätigst. Empfohlen." disabled={!view.enabled}>
          <Switch label="Mit Fingerabdruck bestätigen" checked={view.requireFingerprint} disabled={configure.isPending || !view.enabled} onChange={(requireFingerprint) => configure.mutate({ requireFingerprint })} />
        </SettingLine>
        <SliderRow
          label="Vorwarnzeit"
          description="So lange zeigt Windows vorher eine Warnung; am PC lässt es sich bis dahin abbrechen. Offene Programme werden danach geschlossen, auch mit ungespeicherter Arbeit."
          value={view.graceSeconds}
          min={30}
          max={300}
          step={15}
          defaultValue={30}
          format={(v) => `${v} s`}
          disabled={!view.enabled}
          onChange={(graceSeconds) => configure.mutate({ graceSeconds })}
        />
        <SettingLine label="Von unterwegs" description={<span className={cn(relay.tone === "ok" && "text-success", relay.tone === "warn" && "text-warning")}>{relay.text}</span>}>
          {!view.relayConfigured && view.enabled ? (
            <Button size="sm" variant="secondary" onClick={() => navigate("discord")}>
              Relay einrichten
            </Button>
          ) : (
            <RadioTower size={16} className="text-fg-subtle" aria-hidden />
          )}
        </SettingLine>
      </SettingCard>

      <SettingCard title="PC starten (Wake-on-LAN)" icon={Zap} description="Ein ausgeschalteter PC hört nur auf ein „Magic Packet“ aus dem Heimnetz. Das schickt dein Handy, solange es im WLAN zu Hause ist. Von unterwegs braucht es ein Gerät, das zu Hause immer an ist (Weck-Helfer).">
        <SettingLine label="Netzwerkkarte" description={view.mac ? `${view.mac} · Broadcast ${view.broadcast.join(", ") || "255.255.255.255"}` : "NOVA findet keine Netzwerkkarte im Heimnetz."}>
          <span className="flex items-center gap-2">
            <input
              aria-label="Andere MAC-Adresse"
              value={mac ?? view.macOverride ?? ""}
              onChange={(event) => setMac(event.target.value)}
              placeholder="Automatisch"
              className="h-9 w-44 rounded-lg border border-line bg-white/[0.04] px-3 font-mono text-[12px] text-fg outline-none placeholder:text-fg-subtle focus:border-accent/60"
            />
            <Button size="sm" variant="secondary" disabled={mac === null || configure.isPending} onClick={() => configure.mutate({ macOverride: mac ?? "" }, { onSuccess: () => setMac(null) })}>
              Speichern
            </Button>
          </span>
        </SettingLine>
        <SettingLine label="Bereit für Wake-on-LAN?" description="Prüft Netzwerkadapter, Energieverwaltung und Schnellstart. Das BIOS kann NOVA nicht sehen.">
          <Button size="sm" variant="secondary" disabled={runCheck.isPending} onClick={() => runCheck.mutate()}>
            {runCheck.isPending ? "Prüfe …" : "Prüfen"}
          </Button>
        </SettingLine>
        {check && (
          <ul className="space-y-1.5 py-3" aria-label="Ergebnis der Prüfung">
            {check.items.map((item) => {
              const Icon = item.level === "ok" ? CircleCheck : item.level === "bad" ? CircleAlert : TriangleAlert;
              return (
                <li key={item.text} className="flex gap-2 text-[12.5px] text-fg-muted">
                  <Icon size={15} className={cn("mt-0.5 shrink-0", item.level === "ok" ? "text-success" : item.level === "bad" ? "text-danger" : "text-warning")} aria-hidden />
                  <span>{item.text}</span>
                </li>
              );
            })}
          </ul>
        )}
        <SettingLine
          label="Weck-Helfer im Heimnetz"
          description={
            view.wakeHelper
              ? "Eingerichtet. Läuft er auf einem Gerät, das immer an ist (z. B. Raspberry Pi), weckt dein Handy den PC auch von unterwegs."
              : "Für unterwegs: ein kleines Programm (tools/nova-wake) auf einem Gerät, das zu Hause immer an ist. Keine Portfreigabe am Router nötig."
          }
          disabled={!view.enabled || !view.relayConfigured}
        >
          <span className="flex gap-2">
            {view.wakeHelper && (
              <Button size="sm" variant="ghost" disabled={forgetWake.isPending} onClick={() => forgetWake.mutate()}>
                Sperren
              </Button>
            )}
            <Button size="sm" variant="secondary" disabled={!view.enabled || !view.relayConfigured || newWakeKey.isPending} onClick={() => newWakeKey.mutate()}>
              {view.wakeHelper ? "Neuer Schlüssel" : "Einrichten"}
            </Button>
          </span>
        </SettingLine>
        {wakeKey && (
          <div className="rounded-xl border border-line bg-white/[0.03] p-3">
            <p className="mb-2 text-[12px] text-fg-muted">Einmal angezeigt. So startest du den Weck-Helfer (Node.js 18 oder neuer), Anleitung in tools/nova-wake/README.md:</p>
            <code className="block break-all rounded-lg bg-black/30 p-2 font-mono text-[11.5px] text-fg">{wakeKey.command}</code>
            <div className="mt-2 flex justify-end gap-2">
              <Button size="sm" variant="ghost" onClick={() => setWakeKey(null)}>
                Ausblenden
              </Button>
              <Button size="sm" variant="secondary" icon={<Copy size={13} aria-hidden />} onClick={() => void navigator.clipboard.writeText(wakeKey.command)}>
                Kopieren
              </Button>
            </div>
          </div>
        )}
      </SettingCard>

      <SettingCard title="Zuletzt" icon={ShieldCheck} description="Was Handys zuletzt wollten, seit NOVA läuft. Abgelehnte Befehle stehen hier auch.">
        {view.events.length === 0 ? (
          <p className="py-2 text-[12.5px] text-fg-subtle">Noch nichts.</p>
        ) : (
          <ul className="divide-y divide-line">
            {view.events.map((event) => (
              <li key={`${event.at}-${event.action}`} className="flex gap-3 py-2 text-[12.5px]">
                <span className="w-12 shrink-0 text-fg-subtle tabular-nums">{new Date(event.at).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })}</span>
                <span className="min-w-0 flex-1">
                  <span className={cn("font-medium", event.ok ? "text-fg" : "text-warning")}>
                    {ACTIONS[event.action]} · {event.phone} · {event.path === "relay" ? "über das Relay" : "im Heimnetz"}
                  </span>
                  <span className="block text-fg-muted">{event.message}</span>
                </span>
              </li>
            ))}
          </ul>
        )}
      </SettingCard>
    </SettingsSection>
  );
}
