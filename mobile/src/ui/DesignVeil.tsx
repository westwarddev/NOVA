import { useEffect, useState } from "react";
import { StyleSheet } from "react-native";
import Animated, { useAnimatedStyle, useReducedMotion, useSharedValue, withTiming } from "react-native-reanimated";
import { type Look, setVeil, showWanted, useAppearance } from "../appearance";
import { themeFor, useScheme } from "../theme";

const COVER_MS = 170;
const REVEAL_MS = 340;

/**
 * Softens the change to another design: the new ground fades in over everything, the app
 * changes underneath, and the ground fades away. Changing hundreds of colours at once can
 * take a mid-range phone a few frames; nobody sees them here. The moments are timed, not
 * tied to an animation's end, so a design always arrives. With reduced motion it changes
 * at once. Rendered once, in the root layout.
 */
export function DesignVeil() {
  const reduced = useReducedMotion();
  const mode = useAppearance((s) => s.wanted.mode);
  const scheme = useScheme(mode);
  const [look, setLook] = useState<Look | null>(null);
  const cover = useSharedValue(0);

  useEffect(() => {
    if (reduced) return;
    let timers: ReturnType<typeof setTimeout>[] = [];
    const clear = () => {
      for (const timer of timers) clearTimeout(timer);
      timers = [];
    };
    setVeil((next) => {
      clear();
      setLook(next);
      cover.value = withTiming(1, { duration: COVER_MS });
      timers = [
        setTimeout(showWanted, COVER_MS + 20),
        // A moment for the new screens to be drawn before they show.
        setTimeout(() => {
          cover.value = withTiming(0, { duration: REVEAL_MS });
        }, COVER_MS + 90),
        setTimeout(() => setLook(null), COVER_MS + REVEAL_MS + 160),
      ];
    });
    return () => {
      setVeil(null);
      clear();
      showWanted();
    };
  }, [reduced, cover]);

  const fade = useAnimatedStyle(() => ({ opacity: cover.value }));
  if (!look) return null;
  return <Animated.View pointerEvents="none" style={[StyleSheet.absoluteFill, { backgroundColor: themeFor(look, scheme).colors.background }, fade]} />;
}
