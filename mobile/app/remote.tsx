import { router, useFocusEffect, useLocalSearchParams } from "expo-router";
import { useCallback, useEffect, useRef, useState } from "react";
import { ActivityIndicator, AppState, ScrollView, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { usePower } from "../src/power";
import { countdownText, durationText, hasRelay, isPending, pathText, phaseText, powerButtons, type RemotePhase, remoteNotice } from "../src/remote-logic";
import { useCompanion } from "../src/store";
import { CHROME_FONT_SCALE, space, themed, useTheme } from "../src/theme";
import { Badge, BigNumber, Button, Card, EmptyState, goBack, Icon, IconButton, type IconName, IconTile, Press, Screen, ScreenHeader, Sheet, Text, useNow } from "../src/ui";

type Asked = "wake" | "shutdown" | "restart";

/** How a state reads at the top of the screen; what it means exactly says the note below. */
const HEADLINE: Record<RemotePhase, string> = { checking: "Ich schaue nach …", online: "Dein PC ist an.", offline: "Dein PC ist offline.", waking: "Ich warte auf deinen PC\u00a0…", stopping: "Dein PC fährt herunter.", restarting: "Dein PC startet neu.", failed: "Verbindung fehlgeschlagen." };

const QUESTION: Record<Asked, { title: string; confirm: string }> = {
  wake: { title: "PC starten?", confirm: "PC starten" },
  shutdown: { title: "PC herunterfahren?", confirm: "Herunterfahren" },
  restart: { title: "PC neu starten?", confirm: "Neu starten" },
};

/** One of the two ways to end what runs on the PC: equal in size, red only where something ends for good. */
function Ending({ icon, label, danger, disabled, busy, onPress }: { icon: IconName; label: string; danger?: boolean; disabled: boolean; busy: boolean; onPress: () => void }) {
  const styles = useStyles();
  const { colors } = useTheme();
  const ink = danger ? colors.tints.red.fg : colors.text;
  return (
    <Press label={label} onPress={onPress} disabled={disabled || busy} state={{ busy }} containerStyle={styles.fill} style={styles.ending}>
      {busy ? <ActivityIndicator color={ink} /> : <Icon name={icon} size={24} color={ink} />}
      <Text variant="bodyStrong" maxFontSizeMultiplier={CHROME_FONT_SCALE} numberOfLines={1} adjustsFontSizeToFit minimumFontScale={0.8} style={{ color: ink }}>
        {label}
      </Text>
    </Press>
  );
}

export default function RemoteScreen() {
  const styles = useStyles();
  const { colors } = useTheme();
  const insets = useSafeAreaInsets();
  const params = useLocalSearchParams<{ action?: string; at?: string }>();
  const pc = useCompanion((s) => s.pc);
  const remote = useCompanion((s) => s.remote);
  const lanName = useCompanion((s) => s.status?.pcName ?? null);
  const confirmPower = useCompanion((s) => s.settings.confirmPower);
  const view = usePower((s) => s.view);
  const busy = usePower((s) => s.busy);
  const helper = usePower((s) => s.helper);
  const setActive = usePower((s) => s.setActive);
  const check = usePower((s) => s.check);
  const run = usePower((s) => s.run);
  const wake = usePower((s) => s.wake);
  const now = useNow(1000);
  const [asked, setAsked] = useState<Asked | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const handled = useRef<string | null>(null);

  // Polls the relay only while this screen is in front and the app is open (battery).
  useFocusEffect(
    useCallback(() => {
      setActive(AppState.currentState === "active");
      const subscription = AppState.addEventListener("change", (state) => setActive(state === "active"));
      return () => {
        subscription.remove();
        setActive(false);
      };
    }, [setActive]),
  );

  const refresh = useCallback(async () => {
    setRefreshing(true);
    try {
      await check();
    } finally {
      setRefreshing(false);
    }
  }, [check]);

  // From the chat: "Ist mein PC an?" checks at once; starting, shutting down and restarting
  // always ask first there, whatever the setting: a sentence can be misread.
  useEffect(() => {
    const key = params.action ? `${params.action}:${params.at ?? ""}` : null;
    if (!key || handled.current === key) return;
    handled.current = key;
    if (params.action === "status") void refresh();
    else if (params.action === "wake" || params.action === "shutdown" || params.action === "restart") setAsked(params.action);
  }, [params.action, params.at, refresh]);

  if (!pc) {
    return (
      <Screen>
        <View style={[styles.page, { paddingTop: insets.top + space.lg }]}>
          <ScreenHeader title="Fernsteuerung" left={<IconButton icon="back" label="Zurück" onPress={goBack} />} />
          <EmptyState icon="power" title="Noch kein PC gekoppelt" text="Kopple zuerst deinen PC, dann kannst du ihn von hier starten und herunterfahren." action={{ label: "Koppeln", onPress: () => router.replace("/pair") }} />
        </View>
      </Screen>
    );
  }

  const notice = remoteNotice(remote);
  const buttons = powerButtons(view, remote, busy !== null, now);
  const pcName = view.pcName ?? lanName ?? pc.pcName;
  const path = pathText(view.path);
  const stopping = view.phase === "stopping" || view.phase === "restarting";
  const up = view.phase === "online" || stopping;
  const fingerprint = Boolean(remote?.needsProof);

  const ask = (action: Asked) => {
    if (action !== "wake" && !confirmPower) void run(action);
    else setAsked(action);
  };

  const confirm = () => {
    const action = asked;
    setAsked(null);
    if (action === "wake") void wake();
    else if (action) void run(action);
  };

  // The one number that matters in this state.
  const figure =
    stopping && view.until !== null && view.until > now
      ? { label: view.phase === "restarting" ? "bis zum Neustart" : "bis er ausgeht", value: countdownText(view.until, now), big: true }
      : view.phase === "waking" && view.since !== null
        ? { label: "wartet auf seine Antwort", value: countdownText(now, view.since), big: true }
        : up && view.bootedAt !== null
          ? { label: "läuft seit", value: durationText(now - view.bootedAt), big: false }
          : null;

  const helperNote =
    (view.phase === "offline" || view.phase === "failed" || view.phase === "waking") && hasRelay(remote) && helper
      ? !helper.configured
        ? "Kein Weck-Helfer eingerichtet: von unterwegs lässt sich dein PC nicht starten."
        : !helper.online
          ? "Dein Weck-Helfer ist gerade offline: von unterwegs kann ihn gerade niemand wecken."
          : null
      : null;

  return (
    <Screen>
      <ScrollView contentContainerStyle={[styles.page, { paddingTop: insets.top + space.lg, paddingBottom: insets.bottom + space.xxl }]}>
        <ScreenHeader title="Fernsteuerung" left={<IconButton icon="back" label="Zurück" onPress={goBack} />} />

        <Card style={styles.status}>
          <View style={styles.statusTop}>
            <Text variant="callout" numberOfLines={1} style={styles.name}>
              {pcName}
            </Text>
            {path && view.phase !== "checking" && <Badge label={path} dot={view.path === "lan" ? colors.success : colors.accentText} />}
          </View>
          <Text variant="display" accessibilityLiveRegion="polite" accessibilityLabel={phaseText(view.phase)}>
            {HEADLINE[view.phase]}
          </Text>
          {figure && (
            <View accessible accessibilityLabel={`${figure.label}: ${figure.value}`}>
              {figure.big ? <BigNumber value={figure.value} size={64} /> : null}
              <Text variant="callout">{figure.big ? figure.label : `${figure.label} ${figure.value}`}</Text>
            </View>
          )}
          {view.note ? (
            <Text variant="callout" tone={view.phase === "failed" ? "danger" : "muted"} accessibilityLiveRegion="polite">
              {view.note}
            </Text>
          ) : null}
          {helperNote ? <Text variant="footnote">{helperNote}</Text> : null}
        </Card>

        {view.hint ? (
          <Card warning style={styles.block}>
            <Text variant="headline">Woran es liegen kann</Text>
            {view.hint.split("\n").map((line) => (
              <View key={line} style={styles.hintRow}>
                <Text variant="callout" tone="warning">
                  •
                </Text>
                <Text variant="callout" style={styles.fill}>
                  {line}
                </Text>
              </View>
            ))}
          </Card>
        ) : null}

        {notice ? (
          <Card warning style={styles.row}>
            <IconTile name="info" tint="amber" />
            <Text variant="callout" style={styles.fill}>
              {notice}
            </Text>
          </Card>
        ) : null}

        <View style={styles.actions}>
          {stopping ? (
            <Button label="Abbrechen" icon="x" disabled={!buttons.abort} busy={busy === "abort"} onPress={() => void run("abort")} />
          ) : view.phase !== "online" ? (
            <Button label="PC starten" icon="power" disabled={!buttons.wake} busy={busy === "wake"} onPress={() => ask("wake")} />
          ) : (
            <View style={styles.endings}>
              <Ending label="Herunterfahren" icon="power" danger disabled={!buttons.shutdown} busy={busy === "shutdown"} onPress={() => ask("shutdown")} />
              <Ending label="Neu starten" icon="refresh" disabled={!buttons.restart} busy={busy === "restart"} onPress={() => ask("restart")} />
            </View>
          )}
          <Button label="Status aktualisieren" kind="ghost" icon="refresh" disabled={!buttons.refresh || refreshing} busy={refreshing} onPress={() => void refresh()} />
        </View>

        <View style={styles.notes}>
          {fingerprint && view.phase === "online" && (
            <Text variant="footnote" center>
              Beides bestätigst du mit deinem Fingerabdruck.
            </Text>
          )}
          {!up && (
            <Text variant="footnote" center>
              „PC starten“ schickt ein Weck-Signal (Wake-on-LAN). Ob dein PC wirklich startet, zeigt erst seine Antwort.
            </Text>
          )}
          {isPending(view.phase) && (
            <Text variant="footnote" center>
              Die App schaut alle 5 Sekunden nach, solange dieser Bildschirm offen ist.
            </Text>
          )}
        </View>
      </ScrollView>

      <Sheet
        visible={asked !== null}
        onClose={() => setAsked(null)}
        title={asked ? QUESTION[asked].title : ""}
        footer={
          <>
            <Button label={asked ? QUESTION[asked].confirm : ""} kind={asked === "wake" ? "primary" : "danger"} icon={asked === "restart" ? "refresh" : "power"} onPress={confirm} />
            <Button label="Abbrechen" kind="ghost" onPress={() => setAsked(null)} />
          </>
        }
      >
        {asked === "wake" ? (
          <Text variant="callout">Dein Handy schickt {pcName} ein Weck-Signal, im Heimnetz und, wenn eingerichtet, über den Weck-Helfer. Ob der PC startet, siehst du hier, sobald er antwortet.</Text>
        ) : (
          <>
            <Text variant="callout">Alle Programme werden geschlossen, auch mit ungespeicherter Arbeit. Am PC kann man es noch abbrechen.</Text>
            {fingerprint && (
              <View style={[styles.warn, { backgroundColor: colors.tints.neutral.bg }]}>
                <Text variant="footnote">Danach fragt dein Handy nach deinem Fingerabdruck.</Text>
              </View>
            )}
          </>
        )}
      </Sheet>
    </Screen>
  );
}

const useStyles = themed(({ colors, radius }) => ({
  fill: { flex: 1 },
  page: { paddingHorizontal: space.page, gap: space.md },
  status: { gap: space.md, padding: space.xl },
  statusTop: { flexDirection: "row", alignItems: "center", gap: space.md },
  name: { flex: 1 },
  block: { gap: space.sm },
  hintRow: { flexDirection: "row", gap: space.sm },
  row: { flexDirection: "row", alignItems: "center", gap: space.md + 2 },
  actions: { gap: space.sm + 2, marginTop: space.xs },
  endings: { flexDirection: "row", gap: space.md },
  ending: { minHeight: 104, justifyContent: "space-between", padding: space.md + 2, borderRadius: radius.xl, backgroundColor: colors.surface, backgroundImage: colors.sheen, borderWidth: 1, borderColor: colors.border, borderTopColor: colors.borderTop, alignItems: "flex-start" },
  notes: { gap: space.xs, paddingHorizontal: space.sm },
  warn: { borderRadius: radius.md, padding: space.md },
}));
