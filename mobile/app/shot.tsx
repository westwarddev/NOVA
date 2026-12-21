// A screenshot from the PC, full screen: two fingers zoom in where they are, one finger
// moves the picture, a double tap zooms in on the spot or back out. With several
// displays the chips on top switch between them.

import type { Screenshot } from "@nova/companion-protocol";
import { Image } from "expo-image";
import { useLocalSearchParams } from "expo-router";
import { StatusBar } from "expo-status-bar";
import { useState } from "react";
import { type LayoutChangeEvent, View } from "react-native";
import { Gesture, GestureDetector } from "react-native-gesture-handler";
import Animated, { useAnimatedStyle, useSharedValue, withTiming } from "react-native-reanimated";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { displayName, screenshotsOf } from "../src/logic";
import { useCompanion } from "../src/store";
import { space, themed, TOUCH } from "../src/theme";
import { EmptyState, goBack, Icon, IconButton, Press, Screen, Text } from "../src/ui";

/** About eight times is a Full HD screenshot pixel for pixel on a phone. */
const MAX_SCALE = 8;
const DOUBLE_TAP_SCALE = 3;

function clamp(value: number, min: number, max: number): number {
  "worklet";
  return Math.min(max, Math.max(min, value));
}

function ZoomableShot({ shot, label }: { shot: Screenshot; label: string }) {
  const styles = useStyles();
  const imageWidth = shot.width;
  const imageHeight = shot.height;
  const box = useSharedValue({ width: 0, height: 0 });
  const scale = useSharedValue(1);
  const x = useSharedValue(0);
  const y = useSharedValue(0);
  // Where a pinch started: zoom, offset and the point between the fingers (from the middle).
  const pinchStart = useSharedValue({ scale: 1, x: 0, y: 0, fx: 0, fy: 0 });
  const panStart = useSharedValue({ x: 0, y: 0 });

  /** How far the picture may move at zoom `s`: up to its edges, never past them. */
  const limits = (s: number) => {
    "worklet";
    const { width, height } = box.value;
    const fit = width && height ? Math.min(width / imageWidth, height / imageHeight) : 0;
    return { x: Math.max(0, (imageWidth * fit * s - width) / 2), y: Math.max(0, (imageHeight * fit * s - height) / 2) };
  };

  const settle = () => {
    "worklet";
    if (scale.value < 1.05) {
      scale.value = withTiming(1);
      x.value = withTiming(0);
      y.value = withTiming(0);
    }
  };

  const pinch = Gesture.Pinch()
    .onStart((event) => {
      "worklet";
      pinchStart.value = { scale: scale.value, x: x.value, y: y.value, fx: event.focalX - box.value.width / 2, fy: event.focalY - box.value.height / 2 };
    })
    .onUpdate((event) => {
      "worklet";
      const start = pinchStart.value;
      const next = clamp(start.scale * event.scale, 1, MAX_SCALE);
      const ratio = next / start.scale;
      const limit = limits(next);
      // The spot that was under the fingers stays under them, also while they move.
      const fx = event.focalX - box.value.width / 2;
      const fy = event.focalY - box.value.height / 2;
      scale.value = next;
      x.value = clamp(fx - (start.fx - start.x) * ratio, -limit.x, limit.x);
      y.value = clamp(fy - (start.fy - start.y) * ratio, -limit.y, limit.y);
    })
    .onEnd(() => {
      "worklet";
      settle();
    });

  const pan = Gesture.Pan()
    .maxPointers(1)
    .onStart(() => {
      "worklet";
      panStart.value = { x: x.value, y: y.value };
    })
    .onUpdate((event) => {
      "worklet";
      const limit = limits(scale.value);
      x.value = clamp(panStart.value.x + event.translationX, -limit.x, limit.x);
      y.value = clamp(panStart.value.y + event.translationY, -limit.y, limit.y);
    });

  const doubleTap = Gesture.Tap()
    .numberOfTaps(2)
    .onEnd((event) => {
      "worklet";
      if (scale.value > 1.05) {
        scale.value = withTiming(1);
        x.value = withTiming(0);
        y.value = withTiming(0);
        return;
      }
      const limit = limits(DOUBLE_TAP_SCALE);
      const fx = event.x - box.value.width / 2;
      const fy = event.y - box.value.height / 2;
      scale.value = withTiming(DOUBLE_TAP_SCALE);
      x.value = withTiming(clamp(-fx * (DOUBLE_TAP_SCALE - 1), -limit.x, limit.x));
      y.value = withTiming(clamp(-fy * (DOUBLE_TAP_SCALE - 1), -limit.y, limit.y));
    });

  const gesture = Gesture.Race(doubleTap, Gesture.Simultaneous(pinch, pan));
  const moved = useAnimatedStyle(() => ({ transform: [{ translateX: x.value }, { translateY: y.value }, { scale: scale.value }] }));

  const measure = (event: LayoutChangeEvent) => {
    const { width, height } = event.nativeEvent.layout;
    box.value = { width, height };
  };

  return (
    <GestureDetector gesture={gesture}>
      <View style={styles.stage} onLayout={measure} collapsable={false}>
        <Animated.View style={[styles.fill, moved]}>
          <Image accessibilityLabel={`Screenshot: ${label}`} source={{ uri: `data:${shot.mime};base64,${shot.data}` }} style={styles.fill} contentFit="contain" />
        </Animated.View>
      </View>
    </GestureDetector>
  );
}

export default function ShotScreen() {
  const styles = useStyles();
  const insets = useSafeAreaInsets();
  const params = useLocalSearchParams<{ task: string; index?: string }>();
  const entry = useCompanion((s) => s.chat.find((e) => e.taskId === params.task && e.role === "nova"));
  const shots = entry ? screenshotsOf(entry) : [];
  const [index, setIndex] = useState(() => clamp(Number(params.index) || 0, 0, Math.max(0, shots.length - 1)));
  const shot = shots[index] ?? shots[0];

  if (!shot) {
    return (
      <Screen>
        <View style={[styles.top, { paddingTop: insets.top + space.sm }]}>
          <IconButton icon="x" label="Schließen" onPress={goBack} />
        </View>
        <View style={styles.gone}>
          <EmptyState icon="image" title="Nicht mehr da" text="Screenshots bleiben nur für die neuesten Antworten auf dem Handy. Frag NOVA einfach noch einmal mit Screenshot." />
        </View>
      </Screen>
    );
  }

  return (
    <View style={styles.screen}>
      <StatusBar style="light" />
      <View style={[styles.top, { paddingTop: insets.top + space.sm }]}>
        <Press label="Schließen" onPress={goBack} style={styles.close}>
          <Icon name="x" size={20} color="#FFFFFF" />
        </Press>
        <View style={styles.chips}>
          {shots.length > 1 ? (
            shots.map((_, i) => (
              <Press key={i} label={displayName(i, shots.length)} state={{ selected: i === index }} onPress={() => setIndex(i)} style={[styles.chip, i === index && styles.chipOn]}>
                <Text variant="callout" style={i === index ? styles.chipTextOn : styles.chipText}>
                  {displayName(i, shots.length)}
                </Text>
              </Press>
            ))
          ) : (
            <Text variant="headline" style={styles.chipText}>
              Screenshot
            </Text>
          )}
        </View>
      </View>
      {/* A new display starts unzoomed. */}
      <ZoomableShot key={index} shot={shot} label={displayName(index, shots.length)} />
      <Text variant="footnote" style={[styles.hint, { paddingBottom: insets.bottom + space.md }]}>
        Mit zwei Fingern zoomen, doppelt tippen für die Nahansicht.
      </Text>
    </View>
  );
}

const useStyles = themed(({ radius }) => ({
  screen: { flex: 1, backgroundColor: "#000000" },
  top: { flexDirection: "row", alignItems: "center", gap: space.md, paddingHorizontal: space.lg, paddingBottom: space.sm, zIndex: 1 },
  close: { width: TOUCH, height: TOUCH, borderRadius: radius.control, alignItems: "center", justifyContent: "center", backgroundColor: "rgba(255,255,255,0.12)" },
  chips: { flex: 1, flexDirection: "row", flexWrap: "wrap", gap: space.sm, alignItems: "center" },
  // The viewer is always black, whatever the design: a screenshot needs a neutral ground.
  chip: { minHeight: TOUCH - 4, justifyContent: "center", paddingHorizontal: space.lg, borderRadius: radius.control, backgroundColor: "rgba(255,255,255,0.12)" },
  chipOn: { backgroundColor: "#FFFFFF" },
  chipTextOn: { color: "#06070A" },
  chipText: { color: "#FFFFFF" },
  stage: { flex: 1, overflow: "hidden" },
  fill: { flex: 1 },
  hint: { color: "rgba(255,255,255,0.7)", textAlign: "center", paddingTop: space.sm, paddingHorizontal: space.xl },
  gone: { flex: 1, justifyContent: "center", padding: space.xl },
}));
