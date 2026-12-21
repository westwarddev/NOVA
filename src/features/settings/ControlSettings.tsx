import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { Blocks, FolderPlus, Gamepad2, Hand, MousePointerClick, Octagon, ServerCog } from "lucide-react";
import { SettingCard, SettingLine, SliderRow } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { Switch } from "@/components/ui/Switch";
import { notify, notifyError } from "@/features/notifications/store";
import { callNative, isDesktop } from "@/lib/native";
import { PrivacyNote, SettingsNotice, SettingsSection } from "./SettingsLayout";

/** Mirrors `ControlView` in src-tauri/src/control/mod.rs. */
export interface ControlView {
  prefs: { games: boolean; gameMinutes: number; allowedServers: string[]; autoSetup: boolean; customFolders: { dir: string; minecraft: string }[] };
  minecraft: { installed: boolean; running: boolean; sensitivity: number; fov: number; notes: string };
  inControl: boolean;
  profiles: MinecraftProfile[];
  bridge: { connected: boolean; inWorld: boolean; server: string | null; baritone: boolean; allowed: boolean; error: string | null } | null;
  supportedVersions: string;
  supportedList: string[];
}

/** Mirrors `bridge::Profile`. */
export interface MinecraftProfile {
  name: string;
  launcher: string;
  dir: string;
  modsDir: string;
  minecraft: string | null;
  fabric: boolean;
  bridge: boolean;
  baritone: boolean;
  running: boolean;
  supported: boolean;
  automatic: boolean;
}

/** What a profile needs before NOVA Bridge works in it. */
export function profileLine(profile: MinecraftProfile, supportedVersions = "1.20.1 bis 1.21.11", autoSetup = false): string {
  const version = profile.minecraft ? `Minecraft ${profile.minecraft}` : "Version unbekannt";
  const parts = [`${profile.launcher} · ${version}${profile.fabric ? " · Fabric" : ""}`];
  if (profile.running) parts.push("läuft gerade");
  if (!profile.fabric) parts.push("ohne Fabric: NOVA Bridge braucht ein Fabric-Profil");
  else if (!profile.supported) parts.push(`Minecraft ${profile.minecraft ?? "?"} wird noch nicht unterstützt (${supportedVersions})`);
  else if (profile.bridge && profile.baritone) parts.push("NOVA Bridge und Baritone sind drin");
  else if (autoSetup && profile.automatic) parts.push("NOVA richtet es gleich von selbst ein");
  else if (profile.bridge) parts.push("NOVA Bridge drin, Baritone fehlt");
  else if (!profile.automatic) parts.push("geteilter Ordner aller Versionen: nur von Hand");
  return parts.join(" · ");
}

/** The running game's bridge in words. */
export function bridgeLine(bridge: ControlView["bridge"]): string {
  if (!bridge) return "Minecraft läuft gerade nicht.";
  if (!bridge.connected) return "Minecraft läuft, aber NOVA Bridge antwortet nicht. Installieren und Minecraft neu starten.";
  if (!bridge.inWorld) return "NOVA Bridge ist verbunden. Sobald du in einer Welt bist, kann NOVA loslegen.";
  const where = bridge.server === "singleplayer" ? "Einzelspieler" : `Server ${bridge.server}`;
  if (!bridge.baritone) return `Verbunden (${where}), aber Baritone fehlt in diesem Profil.`;
  return bridge.allowed ? `Verbunden (${where}). NOVA kann Bäume fällen, abbauen, laufen und folgen.` : `Verbunden (${where}). Hier liest NOVA nur: Bots sind auf fremden Servern meist verboten.`;
}

export const CONTROL_KEY = ["control"];

/** One line about Minecraft as NOVA finds it. */
export function minecraftLine(minecraft: ControlView["minecraft"]): string {
  if (!minecraft.installed) return "Keine Minecraft-Einstellungen gefunden. NOVA nimmt die Standardtasten an.";
  const sensitivity = Math.round(minecraft.sensitivity * 200);
  const parts = [`Empfindlichkeit ${sensitivity} %`, `Sichtfeld ${Math.round(minecraft.fov)}°`, minecraft.running ? "läuft gerade" : "nicht gestartet"];
  return `Java Edition gefunden: ${parts.join(" · ")}.${minecraft.notes ? ` ${minecraft.notes}.` : ""}`;
}

/** Settings → Steuerung: NOVA shows where to click, clicks for the user and plays Minecraft. */
export function ControlSettings() {
  const client = useQueryClient();
  const { data: view } = useQuery({ queryKey: CONTROL_KEY, queryFn: () => callNative<ControlView>("control_status"), enabled: isDesktop(), refetchInterval: 10_000 });
  const [folderVersion, setFolderVersion] = useState<string | null>(null);
  const addFolder = useMutation({
    mutationFn: async (minecraft: string) => {
      const dir = await open({ directory: true, title: "Mods-Ordner des Clients wählen" });
      if (typeof dir !== "string") return null;
      return callNative<ControlView>("minecraft_add_folder", { dir, minecraft });
    },
    onSuccess: (data) => {
      if (data) client.setQueryData(CONTROL_KEY, data);
    },
    onError: (error) => notifyError("Der Ordner ließ sich nicht hinzufügen", error),
  });
  const removeFolder = useMutation({
    mutationFn: (dir: string) => callNative<ControlView>("minecraft_remove_folder", { dir }),
    onSuccess: (data) => client.setQueryData(CONTROL_KEY, data),
  });
  const install = useMutation({
    mutationFn: (dir: string) => callNative<string>("minecraft_install", { dir }),
    onSuccess: (said) => {
      notify("NOVA Bridge installiert", { kind: "success", body: said, toast: true });
      void client.invalidateQueries({ queryKey: CONTROL_KEY });
    },
    onError: (error) => notifyError("NOVA Bridge ließ sich nicht installieren", error),
  });
  const allowServer = useMutation({
    mutationFn: ({ server, allowed }: { server: string; allowed: boolean }) => callNative<ControlView>("control_allow_server", { server, allowed }),
    onSuccess: (data) => client.setQueryData(CONTROL_KEY, data),
    onError: (error) => notifyError("Das ließ sich nicht speichern", error),
  });
  const configure = useMutation({
    mutationFn: (update: { games?: boolean; gameMinutes?: number; autoSetup?: boolean }) => callNative<ControlView>("control_configure", update),
    onSuccess: (data) => client.setQueryData(CONTROL_KEY, data),
    onError: (error) => notifyError("Das ließ sich nicht speichern", error),
  });
  const stop = useMutation({ mutationFn: () => callNative<void>("control_stop"), onSuccess: () => void client.invalidateQueries({ queryKey: CONTROL_KEY }) });

  const title = "Steuerung";
  const description = "NOVA zeigt dir, wo du klicken musst, klickt auf Wunsch selbst und spielt Minecraft für dich, sichtbar und jederzeit abbrechbar.";
  if (!isDesktop()) {
    return (
      <SettingsSection id="control" title={title} description={description} icon={MousePointerClick}>
        <SettingsNotice>Das gibt es in der NOVA-Desktop-App.</SettingsNotice>
      </SettingsSection>
    );
  }
  if (!view) return null;

  return (
    <SettingsSection id="control" title={title} description={description} icon={MousePointerClick}>
      <SettingCard title="Zeigen und klicken" icon={Hand}>
        <SettingLine
          label="Zeig mir, wo ich klicken muss"
          description="NOVA schaut auf den Bildschirm und markiert die Stelle mit einem roten Kreis, einem Pfeil und einem kurzen Hinweis. Du klickst selbst; danach zeigt NOVA den nächsten Schritt. Esc beendet die Anleitung."
        >
          <MousePointerClick size={16} className="text-fg-subtle" aria-hidden />
        </SettingLine>
        <SettingLine
          label="Klick das für mich an"
          description="Nur wenn du es sagst. NOVA fragt vorher wie bei allem, was etwas verändert (außer im Auto-Modus), zeigt die Stelle, bewegt die Maus sichtbar und gibt sie danach zurück. Nicht in Terminals, nicht in NOVA selbst und nicht in Spielen mit Anti-Cheat."
        >
          <Hand size={16} className="text-fg-subtle" aria-hidden />
        </SettingLine>
        <SettingLine
          label="Stoppen"
          description="Solange NOVA Maus und Tastatur hat, steht oben „NOVA steuert“. Bewegst du selbst die Maus, klickst oder drückst eine Taste, hört NOVA sofort auf. Auch „Stopp“ im NOVA-Fenster oder „NOVA, stopp“ beendet alles."
        >
          {view.inControl ? (
            <Button size="sm" variant="secondary" icon={<Octagon size={13} aria-hidden />} disabled={stop.isPending} onClick={() => stop.mutate()}>
              Jetzt stoppen
            </Button>
          ) : (
            <Octagon size={16} className="text-fg-subtle" aria-hidden />
          )}
        </SettingLine>
      </SettingCard>

      <SettingCard title="Spiele steuern" icon={Gamepad2} description="„NOVA, fäll den Baum vor mir“, „lauf nach vorne“, „öffne mein Inventar“: NOVA spielt mit Tastatur und Maus wie eine Person am PC, ohne Mods und ohne Cheats. Zuerst Minecraft: Java Edition.">
        <SettingLine
          label="Spiele steuern"
          description={view.prefs.games ? "An. NOVA steuert Minecraft, wenn du darum bittest, ohne jedes Mal zu fragen." : "Aus. NOVA steuert keine Spiele."}
        >
          <Switch label="Spiele steuern" checked={view.prefs.games} disabled={configure.isPending} onChange={(games) => configure.mutate({ games })} />
        </SettingLine>
        <SliderRow
          label="Höchstens pro Auftrag"
          description="So lange darf ein Auftrag wie „fäll alle Bäume hier“ laufen. Danach hört NOVA auf und sagt, wie weit es gekommen ist."
          value={view.prefs.gameMinutes}
          min={1}
          max={30}
          step={1}
          defaultValue={10}
          format={(v) => `${v} min`}
          disabled={!view.prefs.games}
          onChange={(gameMinutes) => configure.mutate({ gameMinutes })}
        />
        <SettingLine label="Minecraft" description={minecraftLine(view.minecraft)}>
          <Gamepad2 size={16} className="text-fg-subtle" aria-hidden />
        </SettingLine>
      </SettingCard>
      <SettingCard
        title="Minecraft mit NOVA Bridge"
        icon={Blocks}
        description={`Damit weiß NOVA genau, wo Bäume und Blöcke sind, und Baritone (ein Open-Source-Bot) läuft, baut ab und sammelt ein: „Fäll alle Bäume in meinem Umkreis“, „Bau 20 Eisen ab“, „Folge Max“, „Ernte die Felder“. Für Fabric, Minecraft ${view.supportedVersions}.`}
      >
        <SettingLine label="Verbindung" description={bridgeLine(view.bridge)}>
          <Blocks size={16} className="text-fg-subtle" aria-hidden />
        </SettingLine>
        <SettingLine
          label="Automatisch einrichten"
          description={
            view.prefs.autoSetup
              ? "An. NOVA legt NOVA Bridge und die passende Baritone-Version selbst in jedes Fabric-Profil (Modrinth, Prism, CurseForge, jedes Spiel, das sie einmal laufen sah, und deine eigenen Ordner) und nimmt sie wieder heraus, wenn ein Profil auf eine Version wechselt, die nicht passt. Sobald Minecraft läuft, verbindet sich NOVA von selbst."
              : "Aus. NOVA richtet nur ein, wenn du bei einem Profil auf „Installieren“ klickst."
          }
          disabled={!view.prefs.games}
        >
          <Switch label="Automatisch einrichten" checked={view.prefs.autoSetup} disabled={configure.isPending || !view.prefs.games} onChange={(autoSetup) => configure.mutate({ autoSetup })} />
        </SettingLine>
        {view.profiles.length === 0 && <SettingLine label="Profile" description="NOVA findet keine Minecraft-Installation (Minecraft Launcher, Modrinth App, Prism, CurseForge).">{null}</SettingLine>}
        {view.profiles.map((profile) => (
          <SettingLine key={profile.dir} label={profile.name} description={profileLine(profile, view.supportedVersions, view.prefs.autoSetup && view.prefs.games)}>
            <span className="flex gap-2">
              {profile.supported && !(profile.bridge && profile.baritone) && !(view.prefs.autoSetup && view.prefs.games && profile.automatic) ? (
                <Button size="sm" variant="secondary" disabled={install.isPending} onClick={() => install.mutate(profile.dir)}>
                  {install.isPending && install.variables === profile.dir ? "Installiere …" : "Installieren"}
                </Button>
              ) : null}
              {profile.launcher === "Eigener Ordner" ? (
                <Button size="sm" variant="ghost" disabled={removeFolder.isPending} onClick={() => removeFolder.mutate(profile.dir)}>
                  Entfernen
                </Button>
              ) : null}
            </span>
          </SettingLine>
        ))}
        <SettingLine
          label="Anderer Client"
          description="Lunar, NoRisk, Feather und andere Clients legen ihre Mods an eigenen Orten ab. Version wählen, dann den Mods-Ordner des Clients (Lunar: im Profil unter Mods das Ordner-Symbol). NOVA hält ihn dann auch automatisch aktuell."
        >
          <span className="flex items-center gap-2">
            <select
              aria-label="Minecraft-Version des Clients"
              value={folderVersion ?? view.supportedList[0] ?? ""}
              onChange={(event) => setFolderVersion(event.target.value)}
              className="h-9 rounded-lg border border-line bg-white/[0.04] px-2 text-[12.5px] text-fg outline-none focus:border-accent/60"
            >
              {view.supportedList.map((version) => (
                <option key={version} value={version}>
                  {version}
                </option>
              ))}
            </select>
            <Button size="sm" variant="secondary" icon={<FolderPlus size={13} aria-hidden />} disabled={addFolder.isPending} onClick={() => addFolder.mutate(folderVersion ?? view.supportedList[0] ?? "")}>
              Mods-Ordner wählen …
            </Button>
          </span>
        </SettingLine>
        <SettingLine
          label="Erlaubte Server"
          description={
            view.prefs.allowedServers.length > 0
              ? `Hier darf NOVA mit Baritone spielen: ${view.prefs.allowedServers.join(", ")}. Im Einzelspieler immer.`
              : "Nur im Einzelspieler. Auf fremden Servern sind Bots meist verboten und Anti-Cheat sperrt dafür; erlaube nur deinen eigenen oder einen, auf dem es ausdrücklich okay ist."
          }
        >
          <span className="flex flex-wrap justify-end gap-2">
            {view.bridge?.connected && view.bridge.server && view.bridge.server !== "singleplayer" && !view.bridge.allowed && (
              <Button size="sm" variant="secondary" icon={<ServerCog size={13} aria-hidden />} disabled={allowServer.isPending} onClick={() => allowServer.mutate({ server: view.bridge?.server ?? "", allowed: true })}>
                {`${view.bridge.server} erlauben`}
              </Button>
            )}
            {view.prefs.allowedServers.map((server) => (
              <Button key={server} size="sm" variant="ghost" disabled={allowServer.isPending} onClick={() => allowServer.mutate({ server, allowed: false })}>
                {`${server} entfernen`}
              </Button>
            ))}
          </span>
        </SettingLine>
      </SettingCard>
      <PrivacyNote>
        Auf fremden Servern können Automatisierungen gegen die Regeln sein; NOVA fragt dort nach. Spiele mit Anti-Cheat (Fortnite, Valorant, CS2 …) steuert NOVA nie. Im exklusiven Vollbild sieht man die Markierungen von NOVA eventuell nicht: „Randloses Fenster“ oder Fenstermodus funktioniert am besten. Bildschirmfotos gehen an deinen KI-Anbieter und werden nicht gespeichert.
      </PrivacyNote>
    </SettingsSection>
  );
}
