import { type AccentSetting, DEFAULT_ACCENT, deriveAccentTokens, resolveAccentColor } from "@/design/accent";
import { isHexColor } from "@/design/color";
import { callNative, isDesktop } from "@/lib/native";

/** The two colours the overlay is drawn in: NOVA's accent and its companion hue. */
export interface PulseColors {
  accent: string;
  companion: string;
}

/**
 * Where the main window keeps its settings (`SETTINGS_STORAGE_KEY` in stores/settings; a test
 * holds the two together). Written out here so this small window doesn't load the whole store.
 */
export const SETTINGS_KEY = "nova.settings";

function tokens(setting: AccentSetting): PulseColors {
  const { accent, accentSecondary } = deriveAccentTokens(resolveAccentColor(setting));
  return { accent, companion: accentSecondary };
}

export const DEFAULT_COLORS: PulseColors = tokens(DEFAULT_ACCENT);

/** The colours for what the settings hold; anything unreadable gives NOVA's own purple. */
export function colorsOf(stored: string | null): PulseColors {
  try {
    const accent = (JSON.parse(stored ?? "null") as { state?: { accent?: AccentSetting } } | null)?.state?.accent;
    if (accent?.kind === "preset" && typeof accent.id === "string") return tokens(accent);
    if ((accent?.kind === "custom" || accent?.kind === "wallpaper") && isHexColor(accent.color)) return tokens(accent);
  } catch {
    // Not JSON: the default below.
  }
  return DEFAULT_COLORS;
}

/** The user's accent, read once when the overlay opens. Never fails: no access means the default. */
export async function loadColors(): Promise<PulseColors> {
  try {
    return colorsOf(isDesktop() ? await callNative<string | null>("settings_get", { key: SETTINGS_KEY }) : localStorage.getItem(SETTINGS_KEY));
  } catch {
    return DEFAULT_COLORS;
  }
}
