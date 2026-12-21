import { ActivityIndicator } from "react-native";
import type { Haptic } from "../haptics";
import { fonts, space, themed, TOUCH, useTheme } from "../theme";
import { Icon, type IconName } from "./Icon";
import { Press } from "./Press";
import { Text } from "./Text";

export interface ButtonProps {
  label: string;
  onPress: () => void;
  /** primary: the one thing to do here. confirm: the user's yes (amber). secondary: beside it. danger: destroys or refuses. ghost: a way out. */
  kind?: "primary" | "confirm" | "secondary" | "danger" | "ghost";
  size?: "md" | "sm";
  icon?: IconName;
  disabled?: boolean;
  /** Shows a spinner and ignores taps. */
  busy?: boolean;
  haptic?: Haptic | false;
  /** Fill the row instead of hugging the label. */
  stretch?: boolean;
}

export function Button({ label, onPress, kind = "primary", size = "md", icon, disabled, busy, haptic, stretch = true }: ButtonProps) {
  const styles = useStyles();
  const { colors } = useTheme();
  // Not possible right now: plain glass with quiet text. A faded accent would look like mud.
  const off = Boolean(disabled) && !busy;
  const color = off ? colors.subtle : kind === "primary" ? colors.onPrimary : kind === "confirm" ? colors.onConfirm : kind === "danger" ? colors.tints.red.fg : colors.text;
  return (
    <Press
      label={label}
      state={{ busy: Boolean(busy) }}
      disabled={disabled || busy}
      onPress={onPress}
      haptic={haptic}
      fade={false}
      containerStyle={stretch ? styles.stretch : styles.hug}
      style={[styles.button, size === "sm" && styles.small, kind !== "ghost" && styles[off ? "off" : kind]]}
    >
      {busy ? <ActivityIndicator color={color} /> : icon ? <Icon name={icon} size={size === "sm" ? 17 : 19} color={color} /> : null}
      <Text variant={size === "sm" ? "callout" : "bodyStrong"} style={[styles.label, { color }]}>
        {label}
      </Text>
    </Press>
  );
}

export function IconButton({ icon, label, onPress, tone = "glass", disabled, size = TOUCH }: { icon: IconName; label: string; onPress: () => void; tone?: "glass" | "plain" | "accent"; disabled?: boolean; size?: number }) {
  const styles = useStyles();
  const { colors } = useTheme();
  return (
    <Press label={label} onPress={onPress} disabled={disabled} style={[styles.round, { width: size, height: size }, tone === "glass" && styles.secondary, tone === "accent" && styles.primary]}>
      <Icon name={icon} size={size > 52 ? 23 : 20} color={tone === "accent" ? colors.onPrimary : tone === "plain" ? colors.subtle : colors.text} />
    </Press>
  );
}

const useStyles = themed(({ colors, radius }) => ({
  stretch: { alignSelf: "stretch" },
  hug: { alignSelf: "flex-start" },
  // A minimum height, not a fixed one: with a large system font the label wraps and the button grows.
  button: { flexDirection: "row", gap: space.sm + 2, alignItems: "center", justifyContent: "center", minHeight: 56, paddingHorizontal: 22, paddingVertical: space.md, borderRadius: radius.control },
  small: { minHeight: TOUCH, paddingHorizontal: space.lg, paddingVertical: space.sm },
  primary: { backgroundColor: colors.primary },
  confirm: { backgroundColor: colors.confirm },
  secondary: { backgroundColor: colors.surfaceStrong, borderWidth: 1, borderColor: colors.border, borderTopColor: colors.borderTop },
  danger: { backgroundColor: colors.tints.red.bg },
  off: { backgroundColor: colors.surfaceStrong },
  label: { fontFamily: fonts.semibold, flexShrink: 1, textAlign: "center" },
  round: { alignItems: "center", justifyContent: "center", borderRadius: radius.control },
}));
