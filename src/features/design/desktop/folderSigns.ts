import { Archive, BookOpen, Briefcase, Camera, Clapperboard, CodeXml, Download, FileText, Gamepad2, GraduationCap, Heart, Image, type LucideIcon, Music, Palette, Plane, Star, Wallet } from "lucide-react";

/** The symbols a folder can carry. The ids are those of src-tauri/src/windows_look/folders/signs.rs. */
export const SIGNS: readonly { id: string; name: string; icon: LucideIcon }[] = [
  { id: "music", name: "Musik", icon: Music },
  { id: "image", name: "Bilder", icon: Image },
  { id: "film", name: "Filme", icon: Clapperboard },
  { id: "text", name: "Texte", icon: FileText },
  { id: "games", name: "Spiele", icon: Gamepad2 },
  { id: "code", name: "Code", icon: CodeXml },
  { id: "download", name: "Downloads", icon: Download },
  { id: "work", name: "Arbeit", icon: Briefcase },
  { id: "school", name: "Schule", icon: GraduationCap },
  { id: "travel", name: "Reisen", icon: Plane },
  { id: "camera", name: "Fotos", icon: Camera },
  { id: "books", name: "Bücher", icon: BookOpen },
  { id: "art", name: "Kunst", icon: Palette },
  { id: "archive", name: "Archiv", icon: Archive },
  { id: "money", name: "Geld", icon: Wallet },
  { id: "heart", name: "Lieblinge", icon: Heart },
  { id: "star", name: "Wichtig", icon: Star },
];

export const FOLDER_COLOURS: readonly { color: string; name: string }[] = [
  { color: "#5b8cff", name: "Blau" },
  { color: "#a06bff", name: "Violett" },
  { color: "#ff5c8a", name: "Himbeere" },
  { color: "#ff7a3d", name: "Orange" },
  { color: "#f5c542", name: "Sonne" },
  { color: "#3dd68c", name: "Smaragd" },
  { color: "#9aa4b8", name: "Grau" },
];
