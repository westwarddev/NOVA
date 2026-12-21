import { type ApprovalMode, PROTOCOL_VERSION } from "@nova/companion-protocol";
import { router, useLocalSearchParams } from "expo-router";
import { type ComponentRef, type ReactNode, useRef, useState } from "react";
import { KeyboardAvoidingView, ScrollView, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useAppearance } from "../src/appearance";
import { haptic } from "../src/haptics";
import { ConnectionHelp, PlayProtectSteps, RestrictedSettingsHint } from "../src/hints";
import { updateOffered } from "../src/logic";
import { remoteNotice } from "../src/remote-logic";
import { usePermissions } from "../src/permissions";
import { useCompanion } from "../src/store";
import { space, themed, useTheme } from "../src/theme";
import { toast } from "../src/toast";
import { installedVersion, REPOSITORY, useUpdates } from "../src/updates";
import { Avatar, Badge, Button, Card, DesignPreview, Dot, goBack, Icon, IconButton, type IconName, IconTile, linkText, ListGroup, ListRow, Screen, ScreenHeader, SectionHeader, Sheet, Switch, Text, TextField, useLinkColor } from "../src/ui";

const MODES: readonly { value: ApprovalMode; title: string; subtitle: string; icon: IconName }[] = [
  { value: "manual", title: "Manuell", subtitle: "Jede Änderung am PC bestätigst du hier mit dem Fingerabdruck.", icon: "shield" },
  {
    value: "balanced",
    title: "Ausgewogen",
    subtitle: "Ansehen, Lesen und Anlegen laufen von selbst. Bevor NOVA tippt, etwas abschickt, löscht, beendet oder herunterfährt, fragt sie.",
    icon: "fingerprint",
  },
  {
    value: "auto",
    title: "Auto",
    subtitle: "NOVA schreibt und schickt ab, in Apps und Terminals, und ändert ohne Nachfrage. Nur bei PowerShell-Befehlen, Mails, Herunterfahren und Neustarten fragt sie weiter.",
    icon: "bolt",
  },
];

const MODE_NAMES: Record<ApprovalMode, string> = { manual: "Manuell", balanced: "Ausgewogen", auto: "Auto" };

/** How NOVA asks before it acts on this phone's tasks. The PC keeps it; a change needs the fingerprint. */
function ApprovalModes() {
  const styles = useStyles();
  const { colors } = useTheme();
  const mode = useCompanion((s) => s.mode);
  const link = useCompanion((s) => s.link);
  const setMode = useCompanion((s) => s.setMode);
  const [changing, setChanging] = useState<ApprovalMode | null>(null);
  const online = link === "online";

  const choose = async (next: ApprovalMode) => {
    setChanging(next);
    try {
      await setMode(next);
      haptic("success");
      toast(`Freigaben: ${MODE_NAMES[next]}`, { tone: "success" });
    } catch (error) {
      toast(error instanceof Error ? error.message : "Das hat nicht geklappt.", { tone: "warning", durationMs: 6000 });
    } finally {
      setChanging(null);
    }
  };

  const hint = !online
    ? "Ändern geht, solange dein PC verbunden ist."
    : mode === null
      ? "Dafür braucht dein PC NOVA 1.13.4 oder neuer. Bis dahin fragt NOVA vor jeder Änderung."
      : null;

  return (
    <>
      <ListGroup>
        {MODES.map((option) => {
          const active = mode === option.value || (mode === null && option.value === "manual");
          return (
            <ListRow
              key={option.value}
              icon={option.icon}
              tint={active ? "accent" : "neutral"}
              title={option.title}
              subtitle={active ? `Aktiv. ${option.subtitle}` : option.subtitle}
              right={
                changing === option.value ? (
                  <Badge label="Bestätigen …" tint="amber" />
                ) : active ? (
                  <Icon name="check" size={20} color={colors.accentText} strokeWidth={2.1} />
                ) : undefined
              }
              onPress={active || !online || mode === null ? undefined : () => void choose(option.value)}
              disabled={changing !== null}
            />
          );
        })}
      </ListGroup>
      {hint ? <Text variant="footnote">{hint}</Text> : null}
      {mode === "auto" && (
        <View style={[styles.warn, { backgroundColor: colors.tints.amber.bg }]}>
          <Text variant="footnote">
            Wer dein entsperrtes Handy hat, kann NOVA damit am PC handeln lassen. Hat NOVA im selben Auftrag eine Webseite, eine Datei, ein Fenster oder den Bildschirm gelesen, fragt sie vor dem Tippen in ein Terminal trotzdem.
          </Text>
        </View>
      )}
    </>
  );
}

function megabytes(bytes: number): string {
  return `${(bytes / 1024 / 1024).toFixed(0)} MB`;
}

/** Version, what is new, download with progress, and the Play Protect note before Android's installer opens. */
function Updates() {
  const styles = useStyles();
  const { colors } = useTheme();
  const update = useUpdates();
  const installed = installedVersion();
  const release = update.release;
  const [explain, setExplain] = useState(false);
  const checked = update.checkedAt ? new Date(update.checkedAt).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" }) : null;
  const offered = release !== null && updateOffered(release, installed);
  const percent = update.progress === null ? null : Math.round(update.progress * 100);

  const status =
    update.phase === "checking"
      ? "Sucht auf GitHub …"
      : update.phase === "downloading"
        ? percent === null
          ? "Lädt herunter …"
          : `Lädt herunter … ${percent} %`
        : update.phase === "verifying"
          ? "Prüft die Datei gegen die Prüfsumme von GitHub …"
          : update.phase === "ready" && release
            ? `Version ${release.version} ist geladen und geprüft.`
            : update.phase === "available" && release
              ? `Version ${release.version} ist verfügbar (${megabytes(release.size)}).`
              : update.phase === "current"
                ? `Aktuell${checked ? `, geprüft um ${checked}` : ""}.`
                : "Updates kommen von GitHub, wie bei NOVA am PC.";

  const start = () => {
    setExplain(false);
    const result = update.install();
    if (result === "permission") toast("Erlaube NOVA Companion, Apps zu installieren, und tippe dann noch einmal auf „Installieren“.", { durationMs: 6000 });
  };

  return (
    <Card style={styles.block}>
      <View style={styles.row}>
        <IconTile name="download" />
        <View style={styles.fill}>
          <Text variant="headline">NOVA Companion {installed.version}</Text>
          <Text variant="footnote" accessibilityLiveRegion="polite">
            {status}
          </Text>
        </View>
      </View>

      {release?.notes && offered ? (
        <View style={styles.notes}>
          <Text variant="caption">Neu in {release.version}</Text>
          <Text variant="callout">{release.notes}</Text>
        </View>
      ) : null}

      {(update.phase === "downloading" || update.phase === "verifying") && (
        <View style={styles.track} accessibilityRole="progressbar" accessibilityValue={{ min: 0, max: 100, now: percent ?? 0 }}>
          <View style={[styles.trackFill, { width: `${percent ?? 4}%`, backgroundColor: colors.accent }]} />
        </View>
      )}

      {update.error ? (
        <Text variant="footnote" tone="warning" accessibilityLiveRegion="polite">
          {update.error}
        </Text>
      ) : null}

      {update.phase === "available" && <Button label="Herunterladen" icon="download" onPress={() => void update.download()} />}
      {update.phase === "downloading" && <Button label="Abbrechen" kind="secondary" onPress={update.cancelDownload} />}
      {update.phase === "ready" && <Button label="Installieren" icon="check" onPress={() => setExplain(true)} />}
      {update.phase === "error" && offered && <Button label="Erneut laden" icon="refresh" onPress={() => void update.download()} />}
      {(update.phase === "idle" || update.phase === "current" || update.phase === "error" || update.phase === "checking") && (
        <Button label="Nach Updates suchen" kind="secondary" busy={update.phase === "checking"} icon="refresh" onPress={() => void update.check()} />
      )}

      <Sheet
        visible={explain}
        onClose={() => setExplain(false)}
        title="Gleich fragt Android"
        footer={
          <>
            <Button label="Verstanden, installieren" icon="check" onPress={start} />
            <Button label="Später" kind="ghost" onPress={() => setExplain(false)} />
          </>
        }
      >
        <PlayProtectSteps />
      </Sheet>
    </Card>
  );
}

/** How the app looks, and the way to change it: the design in use, in small. */
function DesignCard() {
  const styles = useStyles();
  const theme = useTheme();
  const base = useAppearance((look) => look.wanted.choice.base);
  return (
    <Card label={`Design ändern. Gerade ${theme.name}`} onPress={() => router.push("/design")} style={styles.design}>
      <DesignPreview theme={theme} width={78} height={138} />
      <View style={styles.designText}>
        <Text variant="title">{theme.name}</Text>
        <Text variant="footnote">{base === "pc" ? "Wie an deinem PC" : "Nur auf diesem Handy"}</Text>
        <View style={styles.designMore}>
          <Text variant="callout" tone="accent">
            Design ändern
          </Text>
          <Icon name="chevron" size={16} color={theme.colors.accentText} />
        </View>
      </View>
    </Card>
  );
}

/** Where another screen can send the user to: `/settings?section=approvals`. */
type Section = "approvals" | "island";

export default function SettingsScreen() {
  const styles = useStyles();
  const { colors } = useTheme();
  const insets = useSafeAreaInsets();
  const pc = useCompanion((s) => s.pc);
  const pcName = useCompanion((s) => s.status?.pcName ?? s.pc?.pcName ?? "");
  const link = useCompanion((s) => s.link);
  const latency = useCompanion((s) => s.latency);
  const settings = useCompanion((s) => s.settings);
  const setSettings = useCompanion((s) => s.setSettings);
  const addHost = useCompanion((s) => s.addHost);
  const removeHost = useCompanion((s) => s.removeHost);
  const forget = useCompanion((s) => s.forget);
  const remote = useCompanion((s) => s.remote);
  const linkColor = useLinkColor(link);
  const { section } = useLocalSearchParams<{ section?: Section }>();
  const page = useRef<ComponentRef<typeof ScrollView>>(null);
  const arrived = useRef(false);
  // A PC that can't be found is why people come here: then the addresses are open already.
  const [setup, setSetup] = useState(link === "offline");
  const { states, ask, openNotificationAccess, bridgeAvailable } = usePermissions();
  const [host, setHost] = useState("");
  const [hostError, setHostError] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [unpairing, setUnpairing] = useState(false);
  const installed = installedVersion();

  const forwarding = settings.notifications || settings.calls;

  const add = async () => {
    if (await addHost(host)) {
      setHost("");
      haptic("success");
      toast("Adresse gespeichert", { tone: "success" });
    } else {
      setHostError("Das ist keine Adresse in deinem Heimnetz (z. B. 192.168.x.x oder 10.x.x.x).");
    }
  };

  /** A part another screen can open directly: the page starts there, once. */
  const target = (name: Section, children: ReactNode) => (
    <View
      style={styles.section}
      onLayout={(event) => {
        if (section !== name || arrived.current) return;
        arrived.current = true;
        page.current?.scrollTo({ y: event.nativeEvent.layout.y - 12, animated: false });
      }}
    >
      {children}
    </View>
  );

  const toggleApp = (app: string, on: boolean) => {
    const mutedApps = on ? settings.mutedApps.filter((each) => each !== app) : [...settings.mutedApps, app];
    void setSettings({ mutedApps });
  };

  return (
    <Screen>
      <KeyboardAvoidingView style={styles.fill} behavior="padding">
        <ScrollView ref={page} contentContainerStyle={[styles.page, { paddingTop: insets.top + space.lg, paddingBottom: insets.bottom + space.xxl }]} keyboardShouldPersistTaps="handled">
          <ScreenHeader title="Einstellungen" left={<IconButton icon="back" label="Zurück" onPress={goBack} />} />

          {pc ? (
            <Card style={styles.row}>
              <Avatar name={pcName} tint="accent" size={48} />
              <View style={styles.fill}>
                <Text variant="headline" numberOfLines={2}>
                  {pcName}
                </Text>
                <View style={styles.link}>
                  <Dot color={linkColor} size={7} />
                  <Text variant="footnote">{link === "online" && latency !== null ? `${linkText(link)} · ${latency} ms` : linkText(link)}</Text>
                </View>
                <Text variant="footnote">Gekoppelter PC · Ende-zu-Ende verschlüsselt</Text>
              </View>
            </Card>
          ) : (
            <Card>
              <Text variant="callout">Noch kein PC gekoppelt.</Text>
            </Card>
          )}

          <SectionHeader title="Aussehen" />
          <DesignCard />

          {pc &&
            target(
              "approvals",
              <>
                <SectionHeader title="Freigaben" />
                <ApprovalModes />
              </>,
            )}

          {pc && (
            <>
              <SectionHeader title="Fernsteuerung" />
              <ListGroup>
                <ListRow
                  icon="power"
                  title="PC starten und ausschalten"
                  subtitle={remoteNotice(remote) ?? (remote?.relay ? "Starten, herunterfahren, neu starten: im Heimnetz und über NOVA-Relay." : "Starten, herunterfahren, neu starten: im Heimnetz.")}
                  onPress={() => router.push("/remote")}
                />
                <ListRow
                  icon="shield"
                  tint="amber"
                  title="Vor dem Herunterfahren nachfragen"
                  subtitle="Fragt noch einmal, bevor dein PC herunterfährt oder neu startet. Aus dem Chat fragt die App immer."
                  toggle={{ value: settings.confirmPower, onChange: (confirmPower) => void setSettings({ confirmPower }) }}
                />
              </ListGroup>
            </>
          )}

          {target(
            "island",
            <>
              <SectionHeader title="NOVA Island am PC" />
              <ListGroup>
                <ListRow
                  icon="bell"
                  title="Benachrichtigungen an den PC"
                  subtitle="Erscheinen auf NOVA Island, solange die Verbindung steht. Nichts wird gespeichert, weder hier noch am PC."
                  toggle={{ value: settings.notifications, disabled: !bridgeAvailable, onChange: (notifications) => void setSettings({ notifications }) }}
                />
                {forwarding && (
                  <ListRow
                    icon="shield"
                    tint={states.notificationAccess ? "green" : "amber"}
                    title="Benachrichtigungszugriff"
                    subtitle={states.notificationAccess ? "Erlaubt. Du kannst ihn in Android jederzeit entziehen." : "Fehlt. Öffnet Androids Einstellungen; wähle dort NOVA Companion."}
                    right={<Badge label={states.notificationAccess ? "Erteilt" : "Fehlt"} tint={states.notificationAccess ? "green" : "amber"} />}
                    onPress={openNotificationAccess}
                  />
                )}
              </ListGroup>
              {forwarding && !states.notificationAccess && (
                <Card>
                  <RestrictedSettingsHint />
                </Card>
              )}
              {!bridgeAvailable && <Text variant="footnote">NOVA Island braucht die installierte App ab Version 1.1 (nicht Expo Go).</Text>}
              {settings.notifications && (
                <Card style={styles.block}>
                  <Text variant="headline">Je App</Text>
                  {settings.seenApps.length === 0 ? (
                    <Text variant="footnote">Apps erscheinen hier, sobald sie eine Benachrichtigung geschickt haben. Dann kannst du jede einzeln ausnehmen.</Text>
                  ) : (
                    settings.seenApps.map((app) => (
                      <View key={app.app} style={styles.app}>
                        <Avatar name={app.name} size={36} />
                        <Text style={styles.fill} numberOfLines={2}>
                          {app.name}
                        </Text>
                        <Switch label={`${app.name} an den PC weiterleiten`} value={!settings.mutedApps.includes(app.app)} onChange={(on) => toggleApp(app.app, on)} />
                      </View>
                    ))
                  )}
                </Card>
              )}
            </>,
          )}

          <SectionHeader title="Anrufe" />
          <ListGroup>
            <ListRow
              icon="phone"
              title="Anrufe an den PC"
              subtitle="NOVA Island zeigt, wer anruft, mit Name und Bild aus der Anruf-Benachrichtigung."
              toggle={{ value: settings.calls, disabled: !bridgeAvailable, onChange: (calls) => void setSettings({ calls }) }}
            />
            <ListRow
              icon="check"
              tint={states.answerCalls ? "green" : "neutral"}
              title="Am PC annehmen und auflegen"
              subtitle={
                states.answerCalls
                  ? "Erlaubt: NOVA Companion darf Anrufe selbst annehmen und beenden."
                  : "Geht ohne weitere Erlaubnis nur, wenn deine Telefon-App die Tasten selbst anbietet (Android 12 oder neuer, z. B. Google Telefon). Sonst zeigt der PC den Anruf nur an. Mit der Berechtigung „Anrufe verwalten“ geht es auf jedem Handy."
              }
              right={states.answerCalls ? <Badge label="Erteilt" /> : undefined}
              onPress={states.answerCalls || !settings.calls ? undefined : () => void ask("answerCalls")}
              disabled={!settings.calls}
            />
          </ListGroup>

          <SectionHeader title="Datenschutz" />
          <ListGroup>
            <ListRow
              icon="eyeOff"
              title="Nur App-Namen senden"
              subtitle="Der PC erfährt, dass WhatsApp etwas hat, aber nicht was."
              toggle={{ value: settings.onlyAppNames, disabled: !bridgeAvailable, onChange: (onlyAppNames) => void setSettings({ onlyAppNames }) }}
            />
            <ListRow
              icon="volumeOff"
              title="Stille Benachrichtigungen auslassen"
              subtitle="Was Android ohne Ton und Einblendung zeigt, bleibt auf dem Handy. Als geheim markierte Benachrichtigungen gehen nie an den PC."
              toggle={{ value: settings.skipSilent, disabled: !bridgeAvailable, onChange: (skipSilent) => void setSettings({ skipSilent }) }}
            />
            <ListRow
              icon="bell"
              title="Benachrichtigungen der App"
              subtitle="„Neue Freigabe“ und „Auftrag fertig“, immer ohne Inhalt."
              right={<Badge label={states.notifications ? "Erteilt" : "Fehlt"} tint={states.notifications ? "green" : "amber"} />}
              onPress={states.notifications ? undefined : () => void ask("notifications")}
            />
            {remote?.relay ? (
              <ListRow
                icon="lock"
                title="Heimnetz und dein eigener Relay"
                subtitle="Jede Nachricht ist Ende-zu-Ende verschlüsselt. Von unterwegs gehen Befehle an den PC über deinen NOVA-Relay, der nur verschlüsselte Nachrichten sieht. Die App hat kein Konto und sammelt keine Nutzungsdaten."
              />
            ) : (
              <ListRow icon="lock" title="Bleibt in deinem Heimnetz" subtitle="Jede Nachricht ist Ende-zu-Ende verschlüsselt. Die App hat kein Konto, keinen Server und sammelt keine Nutzungsdaten." />
            )}
          </ListGroup>

          <SectionHeader title="Diese App" />
          <Updates />
          <ListGroup>
            <ListRow icon="vibrate" title="Haptik" subtitle="Kurzes Tippen unter dem Finger bei wichtigen Aktionen." toggle={{ value: settings.haptics, onChange: (haptics) => void setSettings({ haptics }) }} />
            <ListRow
              icon="refresh"
              title="Beim Start nach Updates suchen"
              subtitle="Fragt GitHub, ob es eine neue Version gibt. Sonst geht nichts dorthin."
              toggle={{ value: settings.checkUpdates, onChange: (checkUpdates) => void setSettings({ checkUpdates }) }}
            />
          </ListGroup>

          <SectionHeader title="Verbindung einrichten" />
          <ListGroup>
            <ListRow icon="wifi" title="Adressen und Hilfe" subtitle={setup ? "Antippen zum Schließen" : "Falls dein Handy den PC nicht von selbst findet."} onPress={() => setSetup((open) => !open)} />
          </ListGroup>
          {setup && (
            <>
              {pc && (
                <>
                  <ListGroup>
                    {pc.hosts.map((address, i) => (
                      <ListRow
                        key={address}
                        icon="link"
                        title={address}
                        subtitle={i === 0 ? "Zuletzt erreicht" : "Weitere Adresse"}
                        onPress={pc.hosts.length > 1 ? () => setRemoving(address) : undefined}
                      />
                    ))}
                  </ListGroup>
                  <Card style={styles.block}>
                    <TextField
                      label="PC-Adresse hinzufügen"
                      value={host}
                      onChangeText={(value) => {
                        setHost(value);
                        setHostError(null);
                      }}
                      placeholder="192.168.178.98"
                      keyboardType="numbers-and-punctuation"
                      autoCapitalize="none"
                      autoCorrect={false}
                      maxLength={21}
                      error={hostError}
                      helper="Steht am PC auf der Seite „Handy“ unter „So klappt die Verbindung“. Nötig nur, wenn dein Handy den PC nicht von selbst findet."
                      onSubmitEditing={() => void add()}
                    />
                    <Button label="Hinzufügen" kind="secondary" size="sm" stretch={false} disabled={!host.trim()} onPress={() => void add()} />
                  </Card>
                </>
              )}
              <Card style={styles.block}>
                <Text variant="headline">Ohne WLAN verbinden</Text>
                <ConnectionHelp />
              </Card>
            </>
          )}

          <SectionHeader title="Über" />
          <ListGroup>
            <ListRow icon="sparkles" title="NOVA Companion" value={`${installed.version} (${installed.code})`} />
            <ListRow icon="link" title="Protokoll" value={`Version ${PROTOCOL_VERSION}`} />
            <ListRow icon="download" title="Quelle" subtitle={`github.com/${REPOSITORY}`} />
            <ListRow icon="shield" title="Berechtigungen ansehen" subtitle="Was die App darf und wofür." onPress={() => router.push("/pair")} />
            {pc && <ListRow icon="trash" danger title="Kopplung aufheben" subtitle="Dein Handy vergisst diesen PC." onPress={() => setUnpairing(true)} />}
          </ListGroup>
        </ScrollView>
      </KeyboardAvoidingView>

      <Sheet
        visible={removing !== null}
        onClose={() => setRemoving(null)}
        title="Adresse entfernen?"
        footer={
          <>
            <Button
              label="Entfernen"
              kind="danger"
              onPress={() => {
                if (removing) void removeHost(removing);
                setRemoving(null);
              }}
            />
            <Button label="Abbrechen" kind="ghost" onPress={() => setRemoving(null)} />
          </>
        }
      >
        <Text variant="callout">{removing} wird nicht mehr versucht. Findet dein Handy den PC unter dieser Adresse wieder, merkt es sie sich von selbst.</Text>
      </Sheet>

      <Sheet
        visible={unpairing}
        onClose={() => setUnpairing(false)}
        title="Kopplung aufheben?"
        footer={
          <>
            <Button
              label="Aufheben"
              kind="danger"
              onPress={() => {
                setUnpairing(false);
                void forget().then(() => router.replace("/pair"));
              }}
            />
            <Button label="Abbrechen" kind="ghost" onPress={() => setUnpairing(false)} />
          </>
        }
      >
        <Text variant="callout">Dein Handy vergisst diesen PC, den Chat und alle wartenden Aufträge. Entferne das Handy auch am PC auf der Seite „Handy“, damit es dort nicht gekoppelt bleibt.</Text>
        <View style={[styles.warn, { backgroundColor: colors.tints.amber.bg }]}>
          <Text variant="footnote">Zum Wiederverbinden brauchst du einen neuen Code vom PC.</Text>
        </View>
      </Sheet>
    </Screen>
  );
}

const useStyles = themed(({ colors, radius }) => ({
  fill: { flex: 1 },
  page: { paddingHorizontal: space.page, gap: space.md },
  row: { flexDirection: "row", gap: space.md + 2, alignItems: "center" },
  block: { gap: space.md },
  notes: { gap: space.xs },
  track: { height: 6, borderRadius: radius.pill, backgroundColor: colors.surfaceStrong, overflow: "hidden" },
  trackFill: { height: 6, borderRadius: radius.pill },
  section: { gap: space.md },
  link: { flexDirection: "row", alignItems: "center", gap: 7, marginTop: 2 },
  design: { flexDirection: "row", alignItems: "center", gap: space.lg, padding: space.md + 2 },
  designText: { flex: 1, gap: 2 },
  designMore: { flexDirection: "row", alignItems: "center", gap: 4, marginTop: space.md },
  app: { flexDirection: "row", alignItems: "center", gap: space.md, minHeight: 48 },
  warn: { borderRadius: radius.md, padding: space.md },
}));
