import * as LocalAuthentication from "expo-local-authentication";
import { useLocalSearchParams } from "expo-router";
import { useEffect, useRef, useState } from "react";
import { ScrollView, useWindowDimensions, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { haptic } from "../../src/haptics";
import { RISK } from "../../src/risk";
import { useCompanion } from "../../src/store";
import { space, themed, useTheme } from "../../src/theme";
import { toast } from "../../src/toast";
import { BigNumber, Button, Card, clockText, EmptyState, goBack, Icon, IconButton, OfflineBanner, Ring, Screen, Text, useNow } from "../../src/ui";

/** The PC gives every approval two minutes (tasks.rs, APPROVAL_LIFETIME_MS). */
const LIFETIME_S = 120;

/** Says "Fingerabdruck" only on a phone that has a fingerprint reader. */
function useBiometricWord(): string {
  const [word, setWord] = useState("Fingerabdruck");
  useEffect(() => {
    LocalAuthentication.supportedAuthenticationTypesAsync()
      .then((types) => {
        if (!types.includes(LocalAuthentication.AuthenticationType.FINGERPRINT) && types.length) setWord("Gesichtserkennung");
      })
      .catch(() => {});
  }, []);
  return word;
}

export default function ApprovalScreen() {
  const styles = useStyles();
  const { colors } = useTheme();
  const insets = useSafeAreaInsets();
  const { id } = useLocalSearchParams<{ id: string }>();
  const open = useCompanion((s) => s.approvals.find((a) => a.requestId === id));
  const offset = useCompanion((s) => s.clockOffset);
  const online = useCompanion((s) => s.link === "online");
  const approve = useCompanion((s) => s.approve);
  const decline = useCompanion((s) => s.decline);
  const biometric = useBiometricWord();
  // On a small screen, or with large type, the words need the room more than the clock does.
  const { height, fontScale } = useWindowDimensions();
  const ring = height < 740 || fontScale > 1.15 ? 136 : 172;
  const now = useNow(1000) + offset;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The PC's confirmation removes the approval from the list a moment before this
  // screen closes. While an answer is on its way the request stays on screen, so
  // "Nicht mehr offen" doesn't flash up after a successful approval.
  const last = useRef(open);
  if (open) last.current = open;
  const request = busy ? last.current : open;

  const left = request ? Math.max(0, Math.round((request.expiresAt - now) / 1000)) : 0;

  if (!request || (left === 0 && !busy)) {
    return (
      <Screen style={{ paddingTop: insets.top + space.xl, paddingBottom: insets.bottom + space.xl }}>
        <View style={styles.gone}>
          <EmptyState icon="shield" title="Nicht mehr offen" text="Diese Freigabe wurde beantwortet oder ist abgelaufen. NOVA hat nichts getan, was du nicht freigegeben hast." />
          <Button label="Schließen" kind="secondary" onPress={goBack} />
        </View>
      </Screen>
    );
  }

  const risk = RISK[request.risk];
  const tint = colors.tints[risk.tint];
  const high = request.risk === "high";

  const confirm = async () => {
    setBusy(true);
    setError(null);
    try {
      await approve(request);
      haptic("success");
      toast("Freigegeben", { tone: "success" });
      goBack();
    } catch (problem) {
      haptic("error");
      setError(problem instanceof Error ? problem.message : "Die Freigabe hat nicht geklappt.");
    } finally {
      setBusy(false);
    }
  };

  const refuse = () => {
    if (!decline(request)) {
      setError("Dein PC ist nicht erreichbar. Ohne deine Antwort verfällt die Freigabe von selbst, NOVA tut dann nichts.");
      return;
    }
    haptic("select");
    toast("Abgelehnt");
    goBack();
  };

  return (
    <Screen style={{ paddingTop: insets.top + space.md, paddingBottom: insets.bottom + space.lg }}>
      <View style={styles.bar}>
        <Text variant="callout" style={[styles.fill, { color: high ? tint.fg : colors.warning }]}>
          NOVA braucht dein Ja
        </Text>
        <IconButton icon="x" label="Schließen, ohne zu antworten" onPress={goBack} />
      </View>
      <ScrollView contentContainerStyle={styles.page} showsVerticalScrollIndicator={false} fadingEdgeLength={28}>
        <View style={styles.hero}>
          {/* The time left as a ring that empties: the approval's two minutes at a glance. */}
          <View accessible accessibilityLabel={`Noch ${left} Sekunden`}>
            <Ring size={ring} share={left / LIFETIME_S} color={high || left < 30 ? colors.alarm : colors.confirm}>
              <BigNumber value={clockText(left)} size={ring / 3.1} />
            </Ring>
          </View>
          <Text variant="display" center accessibilityRole="header" style={styles.title}>
            {request.title}
          </Text>
        </View>

        <Card danger={high} style={styles.card}>
          <View style={styles.riskTop}>
            <Icon name={risk.icon} size={20} color={tint.fg} />
            <Text variant="headline" style={[styles.fill, { color: tint.fg }]}>
              {risk.title}
            </Text>
            {/* Three bars, as many filled as the level: readable without colour. */}
            <View style={styles.meter} accessible accessibilityLabel={`Gefahrenstufe ${risk.level} von 3`}>
              {[1, 2, 3].map((step) => (
                <View key={step} style={[styles.meterBar, { backgroundColor: step <= risk.level ? tint.fg : colors.surfaceHigh }]} />
              ))}
            </View>
          </View>
          <Text variant="callout">{risk.text}</Text>
        </Card>

        {request.detail ? (
          <Card style={styles.card}>
            <Text variant="caption">Im Einzelnen</Text>
            <Text>{request.detail}</Text>
          </Card>
        ) : null}

        <Text variant="footnote" center tone={left < 30 ? "warning" : "muted"} accessibilityLiveRegion="none">
          Bis du antwortest, tut NOVA nichts. Ohne Antwort verfällt die Freigabe.
        </Text>

        {!online && <OfflineBanner />}
        {error ? (
          <Text variant="callout" tone="warning" accessibilityLiveRegion="assertive">
            {error}
          </Text>
        ) : null}
      </ScrollView>
      <View style={styles.footer}>
        <Button label={`Mit ${biometric} freigeben`} icon="fingerprint" kind="confirm" busy={busy} disabled={!online} haptic={false} onPress={() => void confirm()} />
        <Button label="Ablehnen" kind="secondary" disabled={busy} haptic={false} onPress={refuse} />
      </View>
    </Screen>
  );
}

const useStyles = themed(({ design, radius }) => ({
  fill: { flex: 1 },
  gone: { flex: 1, paddingHorizontal: space.page, justifyContent: "center", gap: space.lg },
  bar: { flexDirection: "row", alignItems: "center", paddingHorizontal: space.page, gap: space.md },
  page: { paddingHorizontal: space.page, paddingBottom: space.lg, gap: space.md },
  hero: { alignItems: "center", gap: space.xl, paddingTop: space.sm, paddingBottom: space.lg },
  title: design.plain ? { fontSize: 26, lineHeight: 32 } : { fontSize: 28, lineHeight: 35, letterSpacing: -0.8 },
  card: { gap: space.sm + 2 },
  riskTop: { flexDirection: "row", alignItems: "center", gap: space.sm + 2 },
  meter: { flexDirection: "row", gap: 4 },
  meterBar: { width: 14, height: 5, borderRadius: radius.pill },
  footer: { paddingHorizontal: space.page, paddingTop: space.sm, gap: space.sm + 2 },
}));
