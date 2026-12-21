import { View } from "react-native";
import { space, themed, type TintName } from "../theme";
import { Button } from "./Button";
import { type IconName, IconTile } from "./Icon";
import { Text } from "./Text";

export interface StateAction {
  label: string;
  onPress: () => void;
  icon?: IconName;
}

/** Nothing here yet: a quiet sign, what would be here, and the way to get it. */
export function EmptyState({ icon, title, text, action, tint = "neutral" }: { icon: IconName; title: string; text: string; action?: StateAction; tint?: TintName }) {
  const styles = useStyles();
  return (
    <View style={styles.state}>
      <IconTile name={icon} size={64} tint={tint} />
      <Text variant="title" center style={styles.title}>
        {title}
      </Text>
      <Text variant="callout" center style={styles.text}>
        {text}
      </Text>
      {action && (
        <View style={styles.action}>
          <Button label={action.label} icon={action.icon} kind="secondary" size="sm" stretch={false} onPress={action.onPress} />
        </View>
      )}
    </View>
  );
}

/** Something went wrong: what, in words the user can act on, and "Erneut versuchen". */
export function ErrorState({ title = "Das hat nicht geklappt", text, onRetry, retryLabel = "Erneut versuchen" }: { title?: string; text: string; onRetry?: () => void; retryLabel?: string }) {
  return <EmptyState icon="alert" tint="amber" title={title} text={text} action={onRetry ? { label: retryLabel, onPress: onRetry, icon: "refresh" } : undefined} />;
}

const useStyles = themed(() => ({
  state: { alignItems: "center", gap: space.sm, paddingVertical: 44, paddingHorizontal: space.xl },
  title: { marginTop: space.md },
  text: { maxWidth: 310 },
  action: { marginTop: space.md },
}));
