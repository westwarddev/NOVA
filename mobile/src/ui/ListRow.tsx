import { Children, isValidElement, type ReactNode } from "react";
import { StyleSheet, View } from "react-native";
import { space, themed, type TintName, useTheme } from "../theme";
import { Icon, type IconName, IconTile } from "./Icon";
import { Press } from "./Press";
import { Switch } from "./Switch";
import { Text } from "./Text";

/** A group of rows on one pane of glass, a hairline between them. */
export function ListGroup({ children }: { children: ReactNode }) {
  const styles = useStyles();
  const rows = Children.toArray(children).filter(isValidElement);
  return (
    <View style={styles.group}>
      {rows.map((row, i) => (
        <View key={row.key ?? i} style={i > 0 && styles.line}>
          {row}
        </View>
      ))}
    </View>
  );
}

export interface ListRowProps {
  icon?: IconName;
  tint?: TintName;
  title: string;
  subtitle?: string;
  /** Short text on the right, e.g. "12 ms". */
  value?: string;
  /** Tapping the row does this; a chevron shows it. Not together with `toggle`. */
  onPress?: () => void;
  toggle?: { value: boolean; onChange: (on: boolean) => void; disabled?: boolean };
  /** Anything else on the right (a badge, a button). */
  right?: ReactNode;
  danger?: boolean;
  disabled?: boolean;
}

/** One line in a grouped list: icon, text, and a switch, a value or a chevron. */
export function ListRow({ icon, tint = "neutral", title, subtitle, value, onPress, toggle, right, danger, disabled }: ListRowProps) {
  const styles = useStyles();
  const { colors } = useTheme();
  const body = (
    <View style={styles.row}>
      {icon && <IconTile name={icon} tint={danger ? "red" : tint} size={36} />}
      <View style={styles.text}>
        <Text variant="body" tone={danger ? "danger" : "text"}>
          {title}
        </Text>
        {subtitle ? <Text variant="footnote">{subtitle}</Text> : null}
      </View>
      {value ? (
        <Text variant="callout" style={styles.value} numberOfLines={1}>
          {value}
        </Text>
      ) : null}
      {right ? <View>{right}</View> : null}
      {toggle && <Switch label={title} value={toggle.value} disabled={toggle.disabled} onChange={toggle.onChange} />}
      {onPress && !toggle && <Icon name="chevron" size={17} color={colors.subtle} />}
    </View>
  );
  if (!onPress || toggle) return body;
  return (
    <Press label={subtitle ? `${title}. ${subtitle}` : title} onPress={onPress} disabled={disabled} haptic={false}>
      {body}
    </Press>
  );
}

const useStyles = themed(({ colors, radius }) => ({
  group: { backgroundColor: colors.surface, backgroundImage: colors.sheen, borderColor: colors.border, borderTopColor: colors.borderTop, borderWidth: 1, borderRadius: radius.xl, paddingHorizontal: space.lg, paddingVertical: space.xs },
  row: { flexDirection: "row", alignItems: "center", gap: space.md + 1, paddingVertical: space.md, minHeight: 60 },
  line: { borderTopWidth: StyleSheet.hairlineWidth, borderTopColor: colors.border },
  text: { flex: 1, gap: 2 },
  value: { maxWidth: "45%" },
}));
