import { Text as NativeText, type TextProps as NativeTextProps } from "react-native";
import { BIG_FONT_SCALE, type Palette, type TypeVariant, useTheme } from "../theme";

export type Tone = "text" | "muted" | "subtle" | "accent" | "success" | "warning" | "danger" | "onAccent";

export function toneColor(colors: Palette, tone: Tone): string {
  return tone === "accent" ? colors.accentText : colors[tone];
}

const DEFAULT_TONE: Record<TypeVariant, Tone> = { number: "text", display: "text", title: "text", headline: "text", body: "text", bodyStrong: "text", callout: "muted", footnote: "muted", caption: "muted" };

export interface TextProps extends NativeTextProps {
  variant?: TypeVariant;
  tone?: Tone;
  center?: boolean;
}

/** Text in the design's type scale and colours. Scales with the system font size; what is big already, a little less. */
export function Text({ variant = "body", tone, center, style, ...rest }: TextProps) {
  const { colors, type } = useTheme();
  const big = variant === "display" || variant === "number";
  return <NativeText maxFontSizeMultiplier={big ? BIG_FONT_SCALE : undefined} {...rest} style={[type[variant], { color: toneColor(colors, tone ?? DEFAULT_TONE[variant]) }, center && { textAlign: "center" }, style]} />;
}
