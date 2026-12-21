import type { TileStyle, TintFrom } from "./icons";

/** The glass NOVA can make, for icons and folders alike. */
export const STYLES: readonly { value: TileStyle; label: string; mood: string }[] = [
  { value: "fog", label: "Nebelglas", mood: "Weich" },
  { value: "clear", label: "Klarglas", mood: "Luftig" },
  { value: "milk", label: "Milchglas", mood: "Hell" },
  { value: "graphite", label: "Graphit", mood: "Ruhig" },
  { value: "color", label: "Farbglas", mood: "Kräftig" },
  { value: "kiln", label: "Kiln", mood: "Glühend" },
];

export const TINTS: readonly { value: TintFrom; label: string }[] = [
  { value: "logo", label: "Logo" },
  { value: "accent", label: "NOVA" },
  { value: "wallpaper", label: "Hintergrund" },
  { value: "none", label: "Keine" },
];
