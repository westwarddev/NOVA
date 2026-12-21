import type { ReactNode } from "react";
import { type StyleProp, View, type ViewStyle } from "react-native";
import { space, themed } from "../theme";
import { Press } from "./Press";

export interface CardProps {
  children: ReactNode;
  style?: StyleProp<ViewStyle>;
  /** Amber: it waits for the user's yes (an approval). */
  warning?: boolean;
  /** Red: what is on it can't easily be undone. */
  danger?: boolean;
  /** Makes the whole card a button. `label` is what a screen reader says for it. */
  onPress?: () => void;
  label?: string;
}

/** A pane of the design's glass: the surface every group of content lies on. Never one inside another. */
export function Card({ children, style, danger, warning, onPress, label }: CardProps) {
  const styles = useStyles();
  const shape = [styles.card, warning && styles.warning, danger && styles.danger, style];
  return onPress ? (
    <Press label={label} onPress={onPress} style={shape}>
      {children}
    </Press>
  ) : (
    <View style={shape}>{children}</View>
  );
}

const useStyles = themed(({ colors, radius }) => ({
  card: { backgroundColor: colors.surface, backgroundImage: colors.sheen, borderColor: colors.border, borderTopColor: colors.borderTop, borderWidth: 1, borderRadius: radius.xl, padding: space.lg + 2 },
  warning: { borderColor: colors.tints.amber.bg, borderTopColor: colors.confirm, backgroundImage: `linear-gradient(180deg, ${colors.confirm}2e 0%, ${colors.confirm}0d 100%)` },
  danger: { borderColor: colors.tints.red.bg, borderTopColor: colors.alarm, backgroundImage: `linear-gradient(180deg, ${colors.alarm}2e 0%, ${colors.alarm}0d 100%)` },
}));
