// What waits for the user's yes, wherever it shows up: amber, or red if it can't easily be
// undone, with the time left as the biggest thing on it.
import type { ApprovalRequest } from "@nova/companion-protocol";
import { liveApprovals } from "@nova/companion-protocol/state";
import { router } from "expo-router";
import { View } from "react-native";
import { RISK } from "../risk";
import { useCompanion } from "../store";
import { fonts, space, themed, useTheme } from "../theme";
import { Badge } from "./Badge";
import { Card } from "./Card";
import { BigNumber } from "./graphics";
import { useNow } from "./hooks";
import { Icon } from "./Icon";
import { Press } from "./Press";
import { Text } from "./Text";

/** "1:42" */
export function clockText(seconds: number): string {
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

/** Seconds until `until`, ticking. The PC's clock decides when an approval expires, so it runs on that. */
export function useSecondsLeft(until: number): number {
  const offset = useCompanion((s) => s.clockOffset);
  const now = useNow(1000);
  return Math.max(0, Math.round((until - (now + offset)) / 1000));
}

const open = (request: ApprovalRequest) => router.push({ pathname: "/approval/[id]", params: { id: request.requestId } });

/** One open approval, large: on the start screen and in the list. */
export function ApprovalCard({ request, more = 0 }: { request: ApprovalRequest; more?: number }) {
  const styles = useStyles();
  const { colors } = useTheme();
  const left = useSecondsLeft(request.expiresAt);
  const risk = RISK[request.risk];
  const high = request.risk === "high";
  const ink = high ? colors.tints.red.fg : colors.warning;
  return (
    <Card warning={!high} danger={high} label={`Freigabe nötig: ${request.title}. ${risk.short}. Noch ${left} Sekunden.`} onPress={() => open(request)} style={styles.card}>
      <View style={styles.top}>
        <Text variant="caption" style={[styles.text, { color: ink }]}>
          {more > 0 ? `NOVA braucht dein Ja · ${more} weitere` : "NOVA braucht dein Ja"}
        </Text>
        <BigNumber value={clockText(left)} size={40} color={left < 30 ? ink : colors.text} />
      </View>
      {/* The full width, whatever the font size: what is to be allowed has to be readable here already. */}
      <Text variant="title" numberOfLines={4}>
        {request.title}
      </Text>
      <View style={styles.bottom}>
        <Badge label={risk.short} tint={risk.tint} />
        <View style={[styles.look, { backgroundColor: high ? colors.alarm : colors.confirm }]} pointerEvents="none">
          <Text variant="callout" style={[styles.lookText, { color: high ? colors.onAlarm : colors.onConfirm }]}>
            Ansehen
          </Text>
        </View>
      </View>
    </Card>
  );
}

/** The same in one line, for screens about something else. Renders nothing while there is nothing to approve. */
export function ApprovalBanner() {
  const approvals = useCompanion((s) => s.approvals);
  const offset = useCompanion((s) => s.clockOffset);
  const now = useNow(1000) + offset;
  const request = liveApprovals(approvals, now)[0];
  return request ? <ApprovalLine request={request} /> : null;
}

function ApprovalLine({ request }: { request: ApprovalRequest }) {
  const styles = useStyles();
  const { colors } = useTheme();
  const left = useSecondsLeft(request.expiresAt);
  const high = request.risk === "high";
  const ink = high ? colors.tints.red.fg : colors.warning;
  return (
    <Press label={`Freigabe nötig: ${request.title}. Noch ${left} Sekunden.`} onPress={() => open(request)} style={[styles.line, { backgroundColor: colors.raised, borderColor: high ? colors.alarm : colors.confirm }]}>
      <Icon name="shield" size={19} color={ink} />
      <View style={styles.text}>
        <Text variant="callout" tone="text" style={styles.lineTitle} numberOfLines={1}>
          {request.title}
        </Text>
        <Text variant="footnote" style={{ color: ink }}>
          NOVA braucht dein Ja · {clockText(left)}
        </Text>
      </View>
      <Icon name="chevron" size={17} color={ink} />
    </Press>
  );
}

const useStyles = themed(({ radius }) => ({
  card: { padding: space.xl, paddingTop: space.lg },
  top: { flexDirection: "row", alignItems: "center", gap: space.md },
  text: { flex: 1, gap: 3 },
  bottom: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: space.md, marginTop: space.lg },
  look: { minHeight: 44, paddingHorizontal: space.xl, borderRadius: radius.control, alignItems: "center", justifyContent: "center" },
  lookText: { fontFamily: fonts.semibold },
  line: { flexDirection: "row", alignItems: "center", gap: space.md, minHeight: 60, borderRadius: radius.lg, borderWidth: 1, paddingHorizontal: space.lg, paddingVertical: space.sm },
  lineTitle: { fontFamily: fonts.medium },
}));
