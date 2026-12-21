import type { ApprovalMode } from "@nova/companion-protocol";
import { liveApprovals } from "@nova/companion-protocol/state";
import { router } from "expo-router";
import { FlatList, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useCompanion } from "../../src/store";
import { space, TAB_BAR_ROOM, themed } from "../../src/theme";
import { ApprovalCard, EmptyState, ListGroup, ListRow, OfflineBanner, ScreenHeader, TabScene, useNow } from "../../src/ui";

const MODE: Record<ApprovalMode, string> = {
  manual: "Manuell: NOVA fragt vor jeder Änderung.",
  balanced: "Ausgewogen: Ansehen und Anlegen gehen ohne Frage.",
  auto: "Auto: Nur bei PowerShell, Mails, Herunterfahren und Neustarten fragt NOVA weiter.",
};

export default function ApprovalsScreen() {
  const styles = useStyles();
  const insets = useSafeAreaInsets();
  const approvals = useCompanion((s) => s.approvals);
  const offset = useCompanion((s) => s.clockOffset);
  const mode = useCompanion((s) => s.mode);
  // The PC's clock decides when an approval expires, so the countdown runs on it too.
  const now = useNow(1000) + offset;
  const open = liveApprovals(approvals, now);

  return (
    <TabScene>
      <FlatList
        data={open}
        keyExtractor={(item) => item.requestId}
        contentContainerStyle={[styles.page, { paddingTop: insets.top + 18, paddingBottom: TAB_BAR_ROOM + insets.bottom }]}
        ListHeaderComponent={
          <View style={styles.head}>
            <ScreenHeader title="Freigaben" />
            <OfflineBanner />
          </View>
        }
        ListEmptyComponent={<EmptyState icon="shield" title="Nichts freizugeben" text="Will NOVA etwas an deinem PC ändern, fragt sie hier. Ohne dich passiert nichts." />}
        ListFooterComponent={
          <View style={styles.foot}>
            <ListGroup>
              <ListRow icon="fingerprint" title="Wann NOVA fragt" subtitle={MODE[mode ?? "manual"]} onPress={() => router.push({ pathname: "/settings", params: { section: "approvals" } })} />
            </ListGroup>
          </View>
        }
        renderItem={({ item }) => <ApprovalCard request={item} />}
      />
    </TabScene>
  );
}

const useStyles = themed(() => ({
  page: { paddingHorizontal: space.page, gap: space.md },
  head: { gap: space.md },
  foot: { marginTop: space.sm },
}));
