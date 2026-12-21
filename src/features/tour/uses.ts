import { BriefcaseBusiness, CodeXml, Flower2, GraduationCap, type LucideIcon, Palette } from "lucide-react";
import { GamesIcon } from "@/components/icons";
import { DESIGN_PRESETS, type DesignPreset } from "@/design/design";
import { type Arrangement, ARRANGEMENTS } from "@/features/desktop/arrangements";
import { widgetsOfSet } from "@/features/dock/widgets/sets";
import type { DockWidget } from "@/features/dock/types";
import type { PcUse } from "@/stores/settings";

export interface UseChoice {
  id: PcUse;
  label: string;
  hint: string;
  icon: LucideIcon;
  /** Designs that suit it, the best first. */
  designs: readonly string[];
  /** The dock's ready-made set of widgets for it. */
  widgets: string;
  /** The ready-made desktop for it. */
  desktop: string;
}

export const USES: readonly UseChoice[] = [
  { id: "games", label: "Zocken", hint: "Spiele, Discord, Clips", icon: GamesIcon, designs: ["kiln", "aurora", "graphit"], widgets: "gamer", desktop: "line" },
  { id: "study", label: "Schule und Studium", hint: "Lernen, Termine, Notizen", icon: GraduationCap, designs: ["nebelglas", "nova2", "aurora"], widgets: "study", desktop: "desk" },
  { id: "work", label: "Arbeit", hint: "Mails, Dokumente, Meetings", icon: BriefcaseBusiness, designs: ["graphit", "nova2", "nebelglas"], widgets: "office", desktop: "day" },
  { id: "code", label: "Programmieren", hint: "Editor, Terminal, Fokus", icon: CodeXml, designs: ["graphit", "kiln", "nova2"], widgets: "dev", desktop: "kiln" },
  { id: "create", label: "Kreatives", hint: "Bilder, Videos, Musik", icon: Palette, designs: ["aurora", "kiln", "nebelglas"], widgets: "creative", desktop: "music" },
  { id: "beauty", label: "Einfach schön haben", hint: "Es soll mir gefallen", icon: Flower2, designs: ["nebelglas", "aurora", "nova2"], widgets: "cozy", desktop: "center" },
];

const chosen = (uses: readonly PcUse[]) => USES.filter((use) => uses.includes(use.id));

/** What is shown to those who said nothing: the new look first. */
const ANYONE = ["nova2", "nebelglas", "graphit", "aurora", "kiln"];
const SUGGESTED = 4;

/** The designs that suit the most of what was chosen, the best first. NOVA's old look isn't a suggestion. */
export function suggestedDesigns(uses: readonly PcUse[]): readonly DesignPreset[] {
  const points = (id: string) => chosen(uses).reduce((sum, use) => sum + (use.designs.includes(id) ? 3 - use.designs.indexOf(id) : 0), 0);
  return DESIGN_PRESETS.filter((preset) => ANYONE.includes(preset.id))
    .sort((a, b) => points(b.id) - points(a.id) || ANYONE.indexOf(a.id) - ANYONE.indexOf(b.id))
    .slice(0, SUGGESTED);
}

const MOST_WIDGETS = 5;
/** It keeps what is copied: whoever wants that puts it in the dock knowingly. */
const NEVER = new Set(["clipboard"]);

/** Widgets for the dock: from each chosen use in turn, so every one of them finds something. */
export function suggestedWidgets(uses: readonly PcUse[]): DockWidget[] {
  const sets = (uses.length > 0 ? chosen(uses).map((use) => use.widgets) : ["calm"]).map((id) => widgetsOfSet(id).filter((widget) => !NEVER.has(widget.kind)));
  const picked: DockWidget[] = [];
  for (let i = 0; i < Math.max(...sets.map((set) => set.length)); i++) {
    for (const set of sets) {
      const widget = set[i];
      if (widget && picked.length < MOST_WIDGETS && !picked.some((other) => other.kind === widget.kind)) picked.push(widget);
    }
  }
  return picked;
}

/** The desktop for it; two uses that want different things get the plain big clock. */
export function suggestedDesktop(uses: readonly PcUse[]): Arrangement {
  const id = uses.length === 1 ? chosen(uses)[0]!.desktop : "center";
  return ARRANGEMENTS.find((arrangement) => arrangement.id === id) ?? ARRANGEMENTS[0]!;
}
