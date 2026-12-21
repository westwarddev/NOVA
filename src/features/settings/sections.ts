import { Ear, type LucideIcon } from "lucide-react";
import {
  ChipIcon,
  FinderIcon,
  GamesIcon,
  GaugeIcon,
  KeyIcon,
  KeysIcon,
  LayersIcon,
  MemoryIcon,
  NovaGlyph,
  PersonIcon,
  PlugIcon,
  PointerIcon,
  PowerIcon,
  PronounceIcon,
  RemoteIcon,
  SettingsIcon,
  ShieldIcon,
  SidebarIcon,
  StartIcon,
  StyleIcon,
  SystemIcon,
  TalkIcon,
  type TileTone,
  UpdateIcon,
  VoiceIcon,
} from "@/components/icons";

export interface SectionLook {
  icon: LucideIcon;
  /** The colour of its tile: one per group, so the list reads in blocks. */
  tone: TileTone;
}

/** How each section of Settings looks in the list, on the tiles and in its own header. */
export const SECTION_LOOKS: Record<string, SectionLook> = {
  overview: { icon: SettingsIcon, tone: "graphite" },
  // Du
  you: { icon: PersonIcon, tone: "accent" },
  appearance: { icon: StyleIcon, tone: "accent" },
  profiles: { icon: LayersIcon, tone: "accent" },
  navigation: { icon: SidebarIcon, tone: "accent" },
  dashboard: { icon: StartIcon, tone: "accent" },
  // NOVA AI
  "assistant-brain": { icon: VoiceIcon, tone: "cool" },
  wake: { icon: Ear, tone: "cool" },
  memory: { icon: MemoryIcon, tone: "cool" },
  games: { icon: GamesIcon, tone: "cool" },
  assistant: { icon: TalkIcon, tone: "cool" },
  finder: { icon: FinderIcon, tone: "cool" },
  ai: { icon: KeyIcon, tone: "cool" },
  "local-ai": { icon: ChipIcon, tone: "cool" },
  pronunciation: { icon: PronounceIcon, tone: "cool" },
  // Dieser PC
  startup: { icon: PowerIcon, tone: "graphite" },
  updates: { icon: UpdateIcon, tone: "graphite" },
  integrations: { icon: PlugIcon, tone: "graphite" },
  system: { icon: SystemIcon, tone: "graphite" },
  performance: { icon: GaugeIcon, tone: "graphite" },
  control: { icon: PointerIcon, tone: "graphite" },
  remote: { icon: RemoteIcon, tone: "graphite" },
  shortcuts: { icon: KeysIcon, tone: "graphite" },
  // NOVA
  privacy: { icon: ShieldIcon, tone: "safe" },
  about: { icon: NovaGlyph, tone: "accent" },
};
