export interface Shortcut {
  id: "palette" | "sidebar" | "settings";
  keys: readonly string[];
  description: string;
}

/** Global keyboard shortcuts; displayed in Settings and the command palette. */
export const SHORTCUTS: readonly Shortcut[] = [
  { id: "palette", keys: ["Strg", "K"], description: "Befehlspalette öffnen" },
  { id: "sidebar", keys: ["Strg", "B"], description: "Seitenleiste ein- oder ausklappen" },
  { id: "settings", keys: ["Strg", ","], description: "Einstellungen öffnen" },
];

export function shortcutKeys(id: Shortcut["id"]): readonly string[] {
  return SHORTCUTS.find((s) => s.id === id)?.keys ?? [];
}
