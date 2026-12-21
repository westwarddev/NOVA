// NOVA's own drawings: the ground with its light, the orb that moves only while NOVA
// works, and the big numbers. Gradients are React Native's own (`backgroundImage`): they
// are painted with the view they belong to and cost no bitmap, unlike an SVG per card.
import { type ReactNode, useEffect, useId, useMemo } from "react";
import { StyleSheet, View } from "react-native";
import Animated, { cancelAnimation, Easing, useAnimatedStyle, useReducedMotion, useSharedValue, withRepeat, withTiming } from "react-native-reanimated";
import Svg, { Circle, Defs, Ellipse, G, Path, RadialGradient, Stop } from "react-native-svg";
import { fromHsl, toHsl } from "../design/color";
import { dotsFor } from "../design/dots";
import { BIG_FONT_SCALE, useTheme } from "../theme";
import { Text } from "./Text";

/** The ground every screen stands on: the design's colour with two soft lights, painted once. */
export function Backdrop() {
  const { colors } = useTheme();
  return <View style={[StyleSheet.absoluteFill, { backgroundColor: colors.background, backgroundImage: colors.backdrop }]} pointerEvents="none" />;
}

/** The colour turned by some degrees, as light as it has to be inside the orb. */
function light(color: string, turn: number): string {
  const { h, s, l } = toHsl(color);
  return fromHsl({ h: h + turn, s: Math.max(s, s > 4 ? 45 : 0), l: Math.min(82, Math.max(62, l)) });
}

/**
 * NOVA's mark: a ball of dark glass with bands of light inside. The bands turn and its
 * halo breathes while `active`; with reduced motion it just stays lit. Amber means NOVA
 * waits for the user's yes.
 */
export function Orb({ size = 40, active = false, tone = "accent" }: { size?: number; active?: boolean; tone?: "accent" | "confirm" }) {
  const { colors } = useTheme();
  const id = useId().replace(/[^a-zA-Z0-9]/g, "");
  const reduced = useReducedMotion();
  const pulse = useSharedValue(0);
  const turn = useSharedValue(0);
  const base = tone === "confirm" ? colors.confirm : colors.accent;
  const bands = useMemo(() => (tone === "confirm" ? [base, light(base, -18), light(base, 14)] : [light(base, 0), light(base, 46), light(base, -40)]), [base, tone]);

  useEffect(() => {
    if (!active || reduced) {
      cancelAnimation(pulse);
      cancelAnimation(turn);
      pulse.value = withTiming(active ? 0.6 : 0, { duration: 300 });
      return;
    }
    pulse.value = withRepeat(withTiming(1, { duration: 1300, easing: Easing.inOut(Easing.quad) }), -1, true);
    turn.value = withRepeat(withTiming(turn.value + 360, { duration: 7000, easing: Easing.linear }), -1, false);
    return () => {
      cancelAnimation(pulse);
      cancelAnimation(turn);
    };
  }, [active, reduced, pulse, turn]);

  const halo = useAnimatedStyle(() => ({ opacity: 0.4 + pulse.value * 0.5, transform: [{ scale: 0.98 + pulse.value * 0.16 }] }));
  const spin = useAnimatedStyle(() => ({ transform: [{ rotate: `${turn.value}deg` }] }));
  const ball = size * 0.8;

  return (
    <View style={{ width: size, height: size, alignItems: "center", justifyContent: "center" }} accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
      <Animated.View style={[StyleSheet.absoluteFill, { margin: -size * 0.14, backgroundImage: `radial-gradient(circle closest-side at 50% 50%, ${base}80 0%, ${base}38 58%, ${base}00 100%)` }, halo]} />
      <View style={{ width: ball, height: ball, borderRadius: ball / 2, overflow: "hidden", backgroundColor: "#06070a", backgroundImage: "radial-gradient(circle farthest-side at 36% 24%, #3a434f 0%, #12161c 55%, #040507 100%)" }}>
        <Animated.View style={[StyleSheet.absoluteFill, spin]}>
          <Svg width={ball} height={ball} viewBox="0 0 40 40">
            <Defs>
              {bands.map((color, i) => (
                <RadialGradient key={i} id={`b${id}${i}`} cx="50%" cy="50%" rx="50%" ry="50%">
                  <Stop offset="0" stopColor={color} stopOpacity={i === 0 ? 1 : 0.85} />
                  <Stop offset="0.45" stopColor={color} stopOpacity="0.38" />
                  <Stop offset="1" stopColor={color} stopOpacity="0" />
                </RadialGradient>
              ))}
            </Defs>
            <G>
              <Ellipse cx="20" cy="24" rx="19" ry="6.4" fill={`url(#b${id}0)`} transform="rotate(-14 20 20)" />
              <Ellipse cx="20" cy="17.5" rx="17" ry="4.6" fill={`url(#b${id}1)`} transform="rotate(38 20 20)" />
              <Ellipse cx="20" cy="22" rx="17" ry="4" fill={`url(#b${id}2)`} transform="rotate(-62 20 20)" />
            </G>
          </Svg>
        </Animated.View>
        <View style={[StyleSheet.absoluteFill, { borderRadius: ball / 2, borderWidth: Math.max(0.75, size / 60), borderColor: "rgba(255,255,255,0.2)", borderTopColor: "rgba(255,255,255,0.5)", backgroundImage: "radial-gradient(ellipse 46% 26% at 42% 13%, rgba(255,255,255,0.6) 0%, rgba(255,255,255,0) 100%)" }]} />
      </View>
    </View>
  );
}

/**
 * A number to be read from arm's length: "1:42", "12". Thin type, or dots like on a
 * display where the design says so (Kiln). A screen reader gets its meaning from the parent.
 */
export function BigNumber({ value, size = 46, color, numerals }: { value: string; size?: number; color?: string; numerals?: "thin" | "dots" }) {
  const { colors, design } = useTheme();
  const ink = color ?? colors.text;
  const dots = (numerals ?? design.numerals) === "dots" ? dotsFor(value) : null;
  if (!dots) {
    return (
      <Text variant="number" maxFontSizeMultiplier={BIG_FONT_SCALE} numberOfLines={1} style={{ fontSize: size, lineHeight: Math.round(size * 1.14), letterSpacing: -size * 0.04, color: ink }}>
        {value}
      </Text>
    );
  }
  const height = Math.round(size * 0.78);
  return (
    <View style={{ height: Math.round(size * 1.14), justifyContent: "center" }}>
      <Svg width={(height * dots.width) / dots.height} height={height} viewBox={`0 0 ${dots.width} ${dots.height}`} accessibilityLabel={value}>
        <Path d={dots.unlit} fill={ink} fillOpacity={0.1} />
        <Path d={dots.lit} fill={ink} />
      </Svg>
    </View>
  );
}

/** A ring that empties: the time an approval has left. `share` is 1 at the start. */
export function Ring({ size, share, color, width = 4, children }: { size: number; share: number; color: string; width?: number; children?: ReactNode }) {
  const { colors } = useTheme();
  const r = (size - width) / 2;
  const length = 2 * Math.PI * r;
  return (
    <View style={{ width: size, height: size, alignItems: "center", justifyContent: "center" }}>
      <Svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} style={[StyleSheet.absoluteFill, { transform: [{ rotate: "-90deg" }] }]}>
        <Circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke={colors.surfaceHigh} strokeWidth={width} />
        <Circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke={color} strokeWidth={width} strokeLinecap="round" strokeDasharray={length} strokeDashoffset={length * (1 - Math.max(0, Math.min(1, share)))} />
      </Svg>
      {children}
    </View>
  );
}
