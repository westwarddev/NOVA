import { useState } from "react";
import { View } from "react-native";
import { Gesture, GestureDetector } from "react-native-gesture-handler";
import { haptic } from "../haptics";
import { themed, TOUCH, useTheme } from "../theme";
import { Text } from "./Text";

const THUMB = 28;

export interface SliderProps {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  /** While the finger moves. */
  onChange: (value: number) => void;
  /** When it lifts: the moment to keep the value. */
  onDone: (value: number) => void;
  /** How the value reads, for the eye and for a screen reader: "100 %". */
  text: (value: number) => string;
  /** Hides the number beside the label where it would say nothing (a hue). */
  quiet?: boolean;
  /** What the track shows instead of the filled line, as a CSS gradient. */
  track?: string;
  /** The thumb's colour. */
  thumb?: string;
}

/** A value between two ends. Ticks at every step; a screen reader moves it with its own gesture. */
export function Slider({ label, value, min, max, step, onChange, onDone, text, quiet, track, thumb }: SliderProps) {
  const styles = useStyles();
  const { colors } = useTheme();
  const [width, setWidth] = useState(0);
  const share = (value - min) / (max - min);
  const reach = Math.max(0, width - THUMB);

  const at = (x: number) => {
    const raw = min + Math.max(0, Math.min(1, reach ? (x - THUMB / 2) / reach : 0)) * (max - min);
    return Math.round(raw / step) * step;
  };
  const move = (x: number) => {
    const next = at(x);
    if (next === value) return;
    // A hue has hundreds of steps: there the ticks would be a buzz.
    if ((max - min) / step < 40) haptic("select");
    onChange(next);
  };
  const nudge = (by: number) => {
    const next = Math.max(min, Math.min(max, value + by));
    onChange(next);
    onDone(next);
  };

  // On the JS side: it only moves a thumb and a small preview, and the page still scrolls
  // when the finger goes up or down.
  const drag = Gesture.Pan()
    .runOnJS(true)
    .activeOffsetX([-4, 4])
    .failOffsetY([-14, 14])
    .onUpdate((event) => move(event.x))
    .onEnd((event) => onDone(at(event.x)));
  const tap = Gesture.Tap()
    .runOnJS(true)
    .onEnd((event) => {
      move(event.x);
      onDone(at(event.x));
    });

  return (
    <View style={styles.wrap}>
      <View style={styles.labels}>
        <Text variant="body" style={styles.label}>
          {label}
        </Text>
        {!quiet && <Text variant="callout">{text(value)}</Text>}
      </View>
      <GestureDetector gesture={Gesture.Race(drag, tap)}>
        <View
          style={styles.touch}
          onLayout={(event) => setWidth(event.nativeEvent.layout.width)}
          accessible
          accessibilityRole="adjustable"
          accessibilityLabel={label}
          accessibilityValue={{ min, max, now: value, text: text(value) }}
          accessibilityActions={[{ name: "increment" }, { name: "decrement" }]}
          onAccessibilityAction={(event) => nudge(event.nativeEvent.actionName === "increment" ? step * 2 : -step * 2)}
        >
          <View style={[styles.track, track ? { height: 14, borderRadius: 7, backgroundImage: track } : null]}>{!track && <View style={[styles.fill, { width: share * reach + THUMB / 2 }]} />}</View>
          <View style={[styles.thumb, { left: share * reach, backgroundColor: thumb ?? colors.accent }]} />
        </View>
      </GestureDetector>
    </View>
  );
}

const useStyles = themed(({ colors }) => ({
  wrap: { gap: 2 },
  labels: { flexDirection: "row", alignItems: "center", gap: 12 },
  label: { flex: 1 },
  touch: { height: TOUCH, justifyContent: "center" },
  track: { height: 5, borderRadius: 3, backgroundColor: colors.surfaceHigh, overflow: "hidden" },
  fill: { height: 5, backgroundColor: colors.accent },
  thumb: { position: "absolute", width: THUMB, height: THUMB, borderRadius: THUMB / 2, borderWidth: 3, borderColor: colors.scheme === "dark" ? "#FFFFFF" : colors.raised, boxShadow: "0 2px 8px rgba(0,0,0,0.35)" },
}));
