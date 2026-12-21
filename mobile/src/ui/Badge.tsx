import { View } from "react-native";
import { CHROME_FONT_SCALE, fonts, themed, type TintName, useTheme } from "../theme";
import { Text } from "./Text";

/** A small label, optionally with a status dot: "Verbunden", "Erteilt", "Schwer rückgängig". */
export function Badge({ label, tint = "neutral", dot }: { label: string; tint?: TintName; dot?: string }) {
  const styles = useStyles();
  const { colors } = useTheme();
  const t = colors.tints[tint];
  return (
    <View style={[styles.badge, { backgroundColor: t.bg }]}>
      {dot && <Dot color={dot} size={7} />}
      <Text variant="footnote" style={[styles.label, { color: t.fg }]}>
        {label}
      </Text>
    </View>
  );
}

/** A count on top of something else (the approvals tab). Stays small with a large system font. */
export function CountBadge({ count }: { count: number }) {
  const styles = useStyles();
  return (
    <View style={styles.count}>
      <Text variant="footnote" maxFontSizeMultiplier={CHROME_FONT_SCALE} style={styles.countText}>
        {count > 9 ? "9+" : count}
      </Text>
    </View>
  );
}

export function Dot({ color, size = 8 }: { color: string; size?: number }) {
  return <View style={{ width: size, height: size, borderRadius: size / 2, backgroundColor: color }} />;
}

const useStyles = themed(({ colors, radius }) => ({
  badge: { flexDirection: "row", alignItems: "center", gap: 6, paddingHorizontal: 10, paddingVertical: 4, borderRadius: radius.chip, alignSelf: "flex-start", flexShrink: 1 },
  label: { fontFamily: fonts.medium, flexShrink: 1 },
  count: { minWidth: 18, height: 18, paddingHorizontal: 5, borderRadius: 9, backgroundColor: colors.confirm, alignItems: "center", justifyContent: "center" },
  countText: { fontFamily: fonts.semibold, fontSize: 10.5, lineHeight: 14, color: colors.onConfirm },
}));
