import { type ReactNode, useEffect, useState } from "react";
import { type StyleProp, View, type ViewStyle } from "react-native";
import { type Link, useCompanion } from "../store";
import { space, themed, useTheme } from "../theme";
import { Button } from "./Button";
import { Backdrop } from "./graphics";
import { Icon } from "./Icon";
import { Text } from "./Text";

/** The frame of every screen: the design's ground with its light behind the content. */
export function Screen({ children, style }: { children: ReactNode; style?: StyleProp<ViewStyle> }) {
  const styles = useStyles();
  return (
    <View style={[styles.screen, style]}>
      <Backdrop />
      {children}
    </View>
  );
}

/** A large, light page title under the status bar, with something on the right. */
export function ScreenHeader({ eyebrow, title, right, left }: { eyebrow?: string; title: string; right?: ReactNode; left?: ReactNode }) {
  const styles = useStyles();
  return (
    <View style={styles.header}>
      {left}
      <View style={styles.headerText}>
        {eyebrow ? <Text variant="footnote">{eyebrow}</Text> : null}
        <Text variant="display" accessibilityRole="header" numberOfLines={2} adjustsFontSizeToFit minimumFontScale={0.7}>
          {title}
        </Text>
      </View>
      {right}
    </View>
  );
}

export function SectionHeader({ title, action }: { title: string; action?: ReactNode }) {
  const styles = useStyles();
  return (
    <View style={styles.section}>
      <Text variant="caption" accessibilityRole="header" style={styles.sectionTitle}>
        {title}
      </Text>
      {action}
    </View>
  );
}

const LINK_TEXT: Record<Link, string> = { unpaired: "Nicht gekoppelt", connecting: "Verbinde …", online: "Verbunden", offline: "Nicht erreichbar" };

export function linkText(link: Link): string {
  return LINK_TEXT[link];
}

/** The colour that goes with a connection state, for dots and badges. */
export function useLinkColor(link: Link): string {
  const { colors } = useTheme();
  return link === "online" ? colors.success : link === "connecting" ? colors.warning : link === "offline" ? colors.danger : colors.subtle;
}

/** What the app does about a PC it can't reach: when it tries again, and what waits meanwhile. */
export function useReconnect(): { status: string; queued: string | null } {
  const link = useCompanion((s) => s.link);
  const retryAt = useCompanion((s) => s.retryAt);
  const waiting = useCompanion((s) => s.outbox.length);
  const [now, setNow] = useState(Date.now());

  useEffect(() => {
    if (link !== "offline" || !retryAt) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [link, retryAt]);

  const seconds = retryAt ? Math.max(1, Math.ceil((retryAt - now) / 1000)) : null;
  return {
    status: link === "connecting" ? "Ich suche deinen PC …" : seconds ? `Nächster Versuch in ${seconds} s.` : "Tippe, um es noch einmal zu versuchen.",
    queued: waiting === 0 ? null : waiting === 1 ? "1 Auftrag wartet." : `${waiting} Aufträge warten.`,
  };
}

/**
 * The offline state every screen but the start shares: says the PC can't be reached, when
 * the app tries again, and lets the user try now. Renders nothing while connected or
 * unpaired. Its shape stays the same while the app tries, so nothing below it jumps.
 */
export function OfflineBanner() {
  const styles = useStyles();
  const { colors } = useTheme();
  const link = useCompanion((s) => s.link);
  const refresh = useCompanion((s) => s.refresh);
  const { status, queued } = useReconnect();
  if (link !== "offline" && link !== "connecting") return null;

  return (
    <View style={styles.banner} accessibilityRole="alert" accessibilityLiveRegion="polite">
      <Icon name="wifi" size={18} color={link === "connecting" ? colors.warning : colors.danger} />
      <View style={styles.bannerText}>
        <Text variant="callout" tone="text">
          {link === "connecting" ? "Verbinde mit deinem PC" : "PC nicht erreichbar"}
        </Text>
        <Text variant="footnote">{status}</Text>
        {queued && <Text variant="footnote">{queued}</Text>}
      </View>
      <Button label="Verbinden" kind="secondary" size="sm" stretch={false} disabled={link === "connecting"} onPress={() => void refresh()} />
    </View>
  );
}

const useStyles = themed(({ colors, radius }) => ({
  screen: { flex: 1, backgroundColor: colors.background },
  header: { flexDirection: "row", alignItems: "center", gap: space.md, marginBottom: space.sm },
  headerText: { flex: 1, gap: 2 },
  section: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", marginTop: space.lg, paddingHorizontal: space.xs, minHeight: 20 },
  sectionTitle: { flex: 1 },
  banner: { flexDirection: "row", alignItems: "center", gap: space.md, backgroundColor: colors.surface, backgroundImage: colors.sheen, borderRadius: radius.lg, borderWidth: 1, borderColor: colors.border, borderTopColor: colors.borderTop, paddingLeft: space.lg, paddingRight: space.sm + 2, paddingVertical: space.sm + 2 },
  bannerText: { flex: 1, gap: 1 },
}));
