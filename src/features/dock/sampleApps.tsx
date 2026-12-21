import { Code2, FolderOpen, Gamepad2, Globe, type LucideIcon, Mail, MessageCircle, Music2, NotebookPen } from "lucide-react";
import type { DockApp, DockModules, DockSystem } from "./types";

/** An app icon drawn for pictures: a rounded tile in two tones with a symbol. */
function Tile({ icon: Icon, from, to }: { icon: LucideIcon; from: string; to: string }) {
  return (
    <span
      style={{
        display: "grid",
        placeItems: "center",
        borderRadius: "24%",
        background: `linear-gradient(160deg, ${from}, ${to})`,
        boxShadow: "inset 0 1px 0 rgb(255 255 255 / 0.35), inset 0 -1px 0 rgb(0 0 0 / 0.25)",
        color: "white",
      }}
    >
      <Icon style={{ width: "54%", height: "54%" }} strokeWidth={2} aria-hidden />
    </span>
  );
}

/** Apps for the Design Studio's stage until the real ones are known: some open, one in front. */
export const SAMPLE_DOCK_APPS: readonly DockApp[] = [
  { id: "browser", name: "Browser", icon: <Tile icon={Globe} from="#5aa9ff" to="#2457d6" />, running: true, active: true, pinned: true },
  { id: "files", name: "Dateien", icon: <Tile icon={FolderOpen} from="#ffd56a" to="#e39a1c" />, running: false, pinned: true },
  { id: "music", name: "Musik", icon: <Tile icon={Music2} from="#5ee6a0" to="#139a5a" />, running: true, pinned: true },
  { id: "code", name: "Code", icon: <Tile icon={Code2} from="#5fd4ff" to="#1679b8" />, running: false, pinned: true },
  { id: "games", name: "Spiele", icon: <Tile icon={Gamepad2} from="#ff7a8a" to="#c3253f" />, running: false, pinned: true },
  { id: "mail", name: "Mail", icon: <Tile icon={Mail} from="#7fc1ff" to="#3a78d8" />, running: false, pinned: true },
  { id: "notes", name: "Notizen", icon: <Tile icon={NotebookPen} from="#ffe08a" to="#d8a830" />, running: false, pinned: true },
  { id: "chat", name: "Chat", icon: <Tile icon={MessageCircle} from="#9b8cff" to="#5a3fe0" />, running: true, pinned: false },
];

/** The system corner for pictures: Wi-Fi with a good signal, the volume at 60 %, no battery. */
export const SAMPLE_DOCK_SYSTEM: DockSystem = {
  network: { kind: "wifi", name: "Zuhause", bars: 4, internet: true },
  volume: { level: 0.6, muted: false },
  battery: null,
};

/** The modules for pictures: music playing, mild weather, a few things in the recycle bin. */
export const SAMPLE_DOCK_MODULES: DockModules = {
  music: { title: "Nachtflug", artist: "Aurora Lane", artwork: null, playing: true, canNext: true },
  weather: { temperature: 18, unit: "°C", code: 2, isDay: true, place: "Zuhause" },
  downloads: { items: [] },
  trash: { items: 3 },
};
