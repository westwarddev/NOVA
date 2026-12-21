import { liveApprovals } from "@nova/companion-protocol/state";
import { router } from "expo-router";
import { useEffect, useMemo, useState } from "react";
import { RefreshControl, ScrollView, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { daySummary, greeting } from "../../src/logic";
import { usePower } from "../../src/power";
import { canWake, homeLine, isPending, phaseText } from "../../src/remote-logic";
import { useCompanion } from "../../src/store";
import { CHROME_FONT_SCALE, space, TAB_BAR_ROOM, themed, useTheme } from "../../src/theme";
import { toast } from "../../src/toast";
import { useUpdates } from "../../src/updates";
import { ApprovalCard, BigNumber, Button, Card, Dot, Icon, IconButton, type IconName, IconTile, linkText, ListGroup, ListRow, Orb, Press, SectionHeader, TabScene, Text, useLinkColor, useNow, useReconnect } from "../../src/ui";

const NOW = { kind: "now" } as const;

/** "Sonntag, 15. November" in German. */
function dateLine(date: Date): string {
  try {
    return date.toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long" });
  } catch {
    return "";
  }
}

/** One of the quick actions. `note` is for the ear: what to expect, e.g. that the PC will ask first. */
function Tile({ icon, title, note, onPress }: { icon: IconName; title: string; note: string; onPress: () => void }) {
  const styles = useStyles();
  const { colors } = useTheme();
  return (
    <Press label={`${title}. ${note}`} onPress={onPress} containerStyle={styles.fill} style={styles.tile}>
      <Icon name={icon} size={22} color={colors.accentText} />
      <Text variant="callout" tone="text" maxFontSizeMultiplier={CHROME_FONT_SCALE} numberOfLines={1} adjustsFontSizeToFit minimumFontScale={0.8} style={styles.tileLabel}>
        {title}
      </Text>
    </Press>
  );
}

function Stat({ value, label }: { value: number; label: string }) {
  const styles = useStyles();
  const { colors } = useTheme();
  return (
    <View style={styles.stat} accessible accessibilityLabel={`${label}: ${value}`}>
      <BigNumber value={String(value)} color={value === 0 ? colors.subtle : colors.text} />
      <Text variant="footnote">{label}</Text>
    </View>
  );
}

/**
 * The PC is out of reach: starting it comes first if that can work, trying again second.
 * The card keeps its shape while the app tries, so the button stays under the thumb.
 */
function Unreachable() {
  const styles = useStyles();
  const link = useCompanion((s) => s.link);
  const remote = useCompanion((s) => s.remote);
  const refresh = useCompanion((s) => s.refresh);
  const phase = usePower((s) => s.view.phase);
  const { status, queued } = useReconnect();
  const pending = isPending(phase);
  const wake = canWake(remote);
  return (
    <Card style={styles.block}>
      <View accessible accessibilityRole="alert" accessibilityLiveRegion="polite">
        <Text variant="callout" tone="text">
          {pending ? phaseText(phase) : status}
        </Text>
        <Text variant="footnote">{queued ?? "Aufträge, die du jetzt gibst, warten auf dem Handy."}</Text>
      </View>
      {pending ? (
        <Button label="Fernsteuerung ansehen" icon="power" kind="secondary" onPress={() => router.push("/remote")} />
      ) : (
        <View style={styles.buttons}>
          {/* The remote screen asks once more before it sends the signal. */}
          {wake && <Button label="PC starten" icon="power" onPress={() => router.push({ pathname: "/remote", params: { action: "wake", at: String(Date.now()) } })} />}
          <Button label="Verbinden" icon="refresh" kind={wake ? "secondary" : "primary"} disabled={link === "connecting"} onPress={() => void refresh()} />
        </View>
      )}
    </Card>
  );
}

export default function StartScreen() {
  const styles = useStyles();
  const { colors } = useTheme();
  const insets = useSafeAreaInsets();
  const pc = useCompanion((s) => s.pc);
  const link = useCompanion((s) => s.link);
  const status = useCompanion((s) => s.status);
  const latency = useCompanion((s) => s.latency);
  const approvals = useCompanion((s) => s.approvals);
  const offset = useCompanion((s) => s.clockOffset);
  const tasks = useCompanion((s) => s.tasks);
  const outbox = useCompanion((s) => s.outbox);
  const forwarding = useCompanion((s) => (s.settings.notifications ? 1 : 0) + (s.settings.calls ? 2 : 0));
  const send = useCompanion((s) => s.send);
  const refresh = useCompanion((s) => s.refresh);
  const update = useUpdates((s) => (s.phase === "available" || s.phase === "ready" ? s.release : null));
  const remote = useCompanion((s) => s.remote);
  const remoteView = usePower((s) => s.view);
  const linkColor = useLinkColor(link);
  const now = useNow(5000);
  const [refreshing, setRefreshing] = useState(false);
  // At the very start the app looks for a second or two: only a try that failed makes the PC "unreachable".
  const [missed, setMissed] = useState(link === "offline");
  useEffect(() => {
    if (link === "offline") setMissed(true);
    else if (link === "online") setMissed(false);
  }, [link]);
  const today = useMemo(() => daySummary(tasks, outbox, new Date(now)), [tasks, outbox, now]);

  // The tabs only exist while a PC is paired (see _layout.tsx).
  if (!pc) return null;

  const online = link === "online";
  const open = liveApprovals(approvals, now + offset);
  const approval = open[0];
  const headline = online ? (status?.busy ? "NOVA arbeitet gerade." : status?.inGame ? "Am PC läuft ein Spiel." : "NOVA ist bereit.") : missed ? "Dein PC ist nicht erreichbar." : "Ich suche deinen PC\u00a0…";

  /** A ready-made task: sent like a typed one, so it shows up in the chat with its answer. */
  const ask = (text: string, wantScreenshot = false) => {
    send(text, { schedule: NOW, wantScreenshot, voice: false });
    if (wantScreenshot) router.navigate("/chat");
    else toast(online ? "Auftrag an NOVA gesendet" : "Auftrag wartet, bis dein PC erreichbar ist", { tone: online ? "success" : "neutral", action: { label: "Chat", onPress: () => router.navigate("/chat") } });
  };

  const pull = async () => {
    setRefreshing(true);
    await refresh();
    setRefreshing(false);
  };

  return (
    <TabScene>
      <ScrollView
        contentContainerStyle={[styles.page, { paddingTop: insets.top + 10, paddingBottom: TAB_BAR_ROOM + insets.bottom }]}
        refreshControl={<RefreshControl refreshing={refreshing} onRefresh={() => void pull()} tintColor={colors.text} colors={[colors.accent]} progressBackgroundColor={colors.raised} />}
      >
        <View style={styles.top}>
          <View style={styles.line} accessible accessibilityLabel={`${status?.pcName ?? pc.pcName}, ${linkText(link)}${online ? ", Ende-zu-Ende verschlüsselt" : ""}`}>
            <Dot color={linkColor} />
            <Text variant="callout" tone="text" numberOfLines={1} style={styles.name}>
              {status?.pcName ?? pc.pcName}
            </Text>
            <Text variant="footnote" numberOfLines={1}>
              {online && latency !== null ? `${latency} ms` : linkText(link)}
            </Text>
            {online && <Icon name="lock" size={13} color={colors.subtle} />}
          </View>
          <IconButton icon="settings" label="Einstellungen" onPress={() => router.push("/settings")} />
        </View>

        <View style={styles.hello}>
          <Text variant="display" tone="subtle" numberOfLines={1} adjustsFontSizeToFit minimumFontScale={0.7}>
            {greeting(new Date(now))}.
          </Text>
          <Text variant="display" accessibilityRole="header" accessibilityLiveRegion="polite">
            {headline}
          </Text>
        </View>

        {approval && <ApprovalCard request={approval} more={open.length - 1} />}

        {!online && missed && <Unreachable />}

        <Press label="Neuer Auftrag an NOVA" onPress={() => router.push("/capture")} style={styles.ask}>
          <Orb size={42} active={Boolean(online && status?.busy)} />
          <Text variant="body" tone="muted" style={styles.fill} numberOfLines={1}>
            Was soll NOVA tun?
          </Text>
        </Press>
        {online && status && !status.aiReady && (
          <Text variant="footnote" style={styles.note}>
            Am PC ist kein KI-Schlüssel hinterlegt. NOVA versteht dann nur einfache Befehle wie „Öffne Spotify“.
          </Text>
        )}

        <View style={styles.tiles}>
          <Tile icon="image" title="Bildschirm" note="Zeig mir, was am PC läuft" onPress={() => ask("Was ist gerade auf meinem Bildschirm zu sehen? Kurz zusammengefasst.", true)} />
          <Tile icon="note" title="Notiz" note="Am PC speichern, mit Freigabe" onPress={() => router.push({ pathname: "/capture", params: { text: "Notiere: " } })} />
          <Tile icon="lock" title="Sperren" note="Sperrt deinen PC. NOVA fragt nach deiner Freigabe" onPress={() => ask("Sperre meinen PC.")} />
        </View>

        {update && (
          <Card label={`Version ${update.version} ist da`} onPress={() => router.push("/settings")} style={styles.row}>
            <IconTile name="download" tint="accent" />
            <View style={styles.rowText}>
              <Text variant="headline">Version {update.version} ist da</Text>
              <Text variant="footnote">Tippe, um sie zu laden und zu installieren.</Text>
            </View>
            <Icon name="chevron" size={18} color={colors.subtle} />
          </Card>
        )}

        {online && status?.media && (
          <Card style={styles.block}>
            <View style={styles.row}>
              <IconTile name="music" tint="accent" size={46} />
              <View style={styles.rowText}>
                <Text variant="headline" numberOfLines={1}>
                  {status.media.title}
                </Text>
                <Text variant="footnote" numberOfLines={1}>
                  {status.media.artist || "Unbekannt"} · {status.media.playing ? "läuft" : "pausiert"}
                </Text>
              </View>
            </View>
            <View style={styles.controls}>
              <IconButton icon="previous" label="Vorheriger Titel" onPress={() => ask("Spiel den vorherigen Titel.")} />
              <IconButton
                icon={status.media.playing ? "pause" : "play"}
                label={status.media.playing ? "Wiedergabe pausieren" : "Wiedergabe fortsetzen"}
                tone="accent"
                size={56}
                onPress={() => ask(status.media?.playing ? "Pausiere die Wiedergabe." : "Setz die Wiedergabe fort.")}
              />
              <IconButton icon="next" label="Nächster Titel" onPress={() => ask("Spiel den nächsten Titel.")} />
            </View>
            <Text variant="footnote" center>
              Jede Taste ist ein Auftrag an NOVA und dauert einen Moment.
            </Text>
          </Card>
        )}

        <SectionHeader title={`Heute · ${dateLine(new Date(now))}`} />
        <Card label={`Aufgaben öffnen. Heute ${today.done} erledigt, ${today.open} offen, ${today.planned} geplant`} onPress={() => router.navigate("/tasks")} style={styles.stats}>
          <Stat value={today.done} label="erledigt" />
          <Stat value={today.open} label="offen" />
          <Stat value={today.planned} label="geplant" />
        </Card>

        <ListGroup>
          <ListRow icon="power" title="Fernsteuerung" subtitle={homeLine(remoteView, online && status !== null, remote)} onPress={() => router.push("/remote")} />
          <ListRow
            icon="island"
            title="NOVA Island"
            subtitle={
              forwarding === 0
                ? "Zeig WhatsApp und Anrufe oben auf deinem PC-Bildschirm."
                : `${forwarding === 3 ? "Benachrichtigungen und Anrufe" : forwarding === 1 ? "Benachrichtigungen" : "Anrufe"} erscheinen oben am PC.`
            }
            onPress={() => router.push({ pathname: "/settings", params: { section: "island" } })}
          />
        </ListGroup>
      </ScrollView>
    </TabScene>
  );
}

const useStyles = themed(({ colors, radius }) => ({
  fill: { flex: 1 },
  page: { paddingHorizontal: space.page, gap: space.md },
  top: { flexDirection: "row", alignItems: "center", gap: space.md },
  line: { flex: 1, flexDirection: "row", alignItems: "center", gap: space.sm, minHeight: 48 },
  name: { flexShrink: 1 },
  hello: { paddingTop: space.lg, paddingBottom: space.lg },
  block: { gap: space.lg },
  buttons: { gap: space.sm + 2 },
  ask: { flexDirection: "row", alignItems: "center", gap: space.md, minHeight: 66, paddingLeft: space.md, paddingRight: space.lg, borderRadius: radius.control === 999 ? 33 : radius.control, backgroundColor: colors.surface, backgroundImage: colors.sheen, borderWidth: 1, borderColor: colors.border, borderTopColor: colors.borderTop },
  note: { paddingHorizontal: space.xs },
  tiles: { flexDirection: "row", gap: space.sm + 2 },
  tile: { minHeight: 92, justifyContent: "space-between", padding: space.md, borderRadius: radius.lg, backgroundColor: colors.surface, backgroundImage: colors.sheen, borderWidth: 1, borderColor: colors.border, borderTopColor: colors.borderTop },
  tileLabel: { fontSize: 13.5 },
  row: { flexDirection: "row", alignItems: "center", gap: space.md + 2 },
  rowText: { flex: 1, gap: 2 },
  controls: { flexDirection: "row", alignItems: "center", justifyContent: "center", gap: space.xl },
  stats: { flexDirection: "row", alignItems: "flex-end", paddingHorizontal: space.xl, paddingVertical: space.lg },
  stat: { flex: 1, gap: 1 },
}));
