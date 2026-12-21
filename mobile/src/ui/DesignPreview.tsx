import type { ReactNode } from "react";
import { StyleSheet, View } from "react-native";
import { type Theme, themed, useTheme } from "../theme";
import { BigNumber } from "./graphics";

/** Where words would be. */
function Line({ width, height, color, opacity = 1 }: { width: number; height: number; color: string; opacity?: number }) {
  return <View style={{ width, height, borderRadius: height / 2, backgroundColor: color, opacity }} />;
}

/**
 * The start screen in small, drawn from a theme: what a design does to ground, glass,
 * accent, corners and the amber of an approval, without any words.
 */
export function DesignPreview({ theme, width, height }: { theme: Theme; width: number; height: number }) {
  const styles = useStyles();
  const { colors, design } = theme;
  const unit = width / 128;
  const s = (value: number) => value * unit;
  const corner = (base: number) => s(Math.min(base * 1.4, base * (design.corners / 100)));
  const pane = { backgroundColor: colors.surface, backgroundImage: colors.sheen, borderWidth: StyleSheet.hairlineWidth * 2, borderColor: colors.border, borderTopColor: colors.borderTop };
  const pill = (size: number) => (design.corners >= 100 ? size / 2 : corner(size / 2.6));
  return (
    <View style={[styles.frame, { width, height, backgroundColor: colors.background, backgroundImage: colors.backdrop, padding: s(11), gap: s(8) }]} accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
      <View style={[styles.row, { gap: s(4), marginTop: s(2) }]}>
        <View style={{ width: s(5), height: s(5), borderRadius: s(3), backgroundColor: colors.success }} />
        <Line width={s(34)} height={s(4)} color={colors.muted} opacity={0.75} />
      </View>
      <View style={{ gap: s(5) }}>
        <Line width={s(66)} height={s(design.plain ? 8 : 6)} color={colors.text} />
        <Line width={s(44)} height={s(design.plain ? 8 : 6)} color={colors.text} opacity={0.55} />
      </View>
      <View style={[styles.row, pane, { height: s(24), borderRadius: pill(s(24)), paddingHorizontal: s(5), gap: s(6), borderColor: colors.border }]}>
        <View style={{ width: s(14), height: s(14), borderRadius: s(7), backgroundColor: "#06070a", backgroundImage: `radial-gradient(ellipse 80% 50% at 50% 60%, ${colors.accent} 0%, ${colors.accent}00 100%)` }} />
        <Line width={s(42)} height={s(4)} color={colors.muted} opacity={0.6} />
      </View>
      <View style={[styles.row, { gap: s(6) }]}>
        {[0, 1, 2].map((i) => (
          <View key={i} style={[pane, styles.tile, { height: s(30), borderRadius: corner(11) }]}>
            <View style={{ width: s(9), height: s(9), borderRadius: corner(3.5), backgroundColor: i === 0 ? colors.accentText : colors.muted, opacity: i === 0 ? 1 : 0.55 }} />
          </View>
        ))}
      </View>
      <View style={[pane, { flex: 1, borderRadius: corner(15), padding: s(9), justifyContent: "space-between" }]}>
        <BigNumber value="12" size={s(25)} color={colors.text} numerals={design.numerals} />
        <View style={{ height: s(16), borderRadius: pill(s(16)), backgroundColor: colors.primary, alignItems: "center", justifyContent: "center" }}>
          <Line width={s(34)} height={s(4)} color={colors.onPrimary} opacity={0.85} />
        </View>
      </View>
    </View>
  );
}

/** The preview in its ring, as one choice of several. */
export function PreviewFrame({ selected, children, radius }: { selected: boolean; children: ReactNode; radius: number }) {
  const { colors } = useTheme();
  return <View style={{ padding: 4, borderRadius: radius, borderWidth: 2, borderColor: selected ? colors.accentText : "transparent" }}>{children}</View>;
}

const useStyles = themed(() => ({
  frame: { borderRadius: 22, overflow: "hidden" },
  row: { flexDirection: "row", alignItems: "center" },
  tile: { flex: 1, alignItems: "center", justifyContent: "center" },
}));
