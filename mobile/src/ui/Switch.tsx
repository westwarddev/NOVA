import { useEffect } from "react";
import { Pressable, View } from "react-native";
import Animated, { useAnimatedStyle, useReducedMotion, useSharedValue, withSpring } from "react-native-reanimated";
import { haptic } from "../haptics";
import { themed, TOUCH, useTheme } from "../theme";

const WIDTH = 50;
const HEIGHT = 30;
const THUMB = 24;
const TRAVEL = WIDTH - THUMB - 6;

export interface SwitchProps {
  value: boolean;
  onChange: (on: boolean) => void;
  /** What the switch turns on, for screen readers. */
  label: string;
  disabled?: boolean;
}

/** On and off, with a thumb that slides across. */
export function Switch({ value, onChange, label, disabled }: SwitchProps) {
  const styles = useStyles();
  const { motion } = useTheme();
  const reduced = useReducedMotion();
  const on = useSharedValue(value ? 1 : 0);

  useEffect(() => {
    on.value = reduced ? (value ? 1 : 0) : withSpring(value ? 1 : 0, motion.spring);
  }, [value, reduced, on, motion]);

  const thumb = useAnimatedStyle(() => ({ transform: [{ translateX: on.value * TRAVEL }] }));
  const fill = useAnimatedStyle(() => ({ opacity: on.value }));

  return (
    <Pressable
      accessibilityRole="switch"
      accessibilityLabel={label}
      accessibilityState={{ checked: value, disabled: Boolean(disabled) }}
      disabled={disabled}
      // The track is 30 high; the touch target reaches what a finger needs.
      hitSlop={{ top: (TOUCH - HEIGHT) / 2, bottom: (TOUCH - HEIGHT) / 2, left: 10, right: 10 }}
      onPress={() => {
        haptic("select");
        onChange(!value);
      }}
      style={disabled && styles.disabled}
    >
      <View style={styles.track}>
        <Animated.View style={[styles.fill, fill]} />
        <Animated.View style={[styles.thumb, { backgroundColor: value ? styles.on.color : "#FFFFFF" }, thumb]} />
      </View>
    </Pressable>
  );
}

const useStyles = themed(({ colors }) => ({
  track: { width: WIDTH, height: HEIGHT, borderRadius: HEIGHT / 2, backgroundColor: colors.scheme === "dark" ? colors.surfaceHigh : "rgba(20,23,29,0.18)", justifyContent: "center", paddingHorizontal: 3, overflow: "hidden" },
  fill: { position: "absolute", top: 0, bottom: 0, left: 0, right: 0, backgroundColor: colors.accent },
  thumb: { width: THUMB, height: THUMB, borderRadius: THUMB / 2 },
  // On a pale accent a white thumb would vanish: it takes the colour text has there.
  on: { color: colors.onAccent },
  disabled: { opacity: 0.42 },
}));
