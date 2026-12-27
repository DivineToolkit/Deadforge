import { AudioLines, Clapperboard, FolderOpen, House, IdCard, Image as ImageIcon, LayoutGrid, PackageOpen, Palette, Settings as SettingsIcon, Sparkles, Wind, type LucideIcon } from "lucide-react";

export type PageId = "home" | "browser" | "voicelines" | "vfx" | "effects" | "anims" | "images" | "select" | "physics" | "extract" | "mods" | "settings";

/** A page: its name, what it is for, and whether a mod has to be open. */
export type PageInfo = { id: PageId; label: string; hint: string; icon: LucideIcon; needsVpk?: boolean };

export const PAGES: PageInfo[] = [
  { id: "home", label: "Home", hint: "Start here", icon: House },
  { id: "browser", label: "VPK Browser", hint: "Open a mod, look at its files", icon: FolderOpen },
  { id: "voicelines", label: "Voicelines", hint: "Listen, replace or mute lines", icon: AudioLines, needsVpk: true },
  { id: "vfx", label: "Recolor", hint: "Change ability effect colors", icon: Palette, needsVpk: true },
  { id: "effects", label: "Effects", hint: "Watch a game effect and see its parts", icon: Sparkles },
  { id: "anims", label: "Animations", hint: "See and swap what plays when", icon: Clapperboard, needsVpk: true },
  { id: "images", label: "Icons & HUD", hint: "Change hero icons, HUD and item images", icon: ImageIcon, needsVpk: true },
  { id: "select", label: "Hero select", hint: "Change a hero's title, name and art on the select screen", icon: IdCard, needsVpk: true },
  { id: "physics", label: "Physics", hint: "Tune hair and cloth physics with a live preview", icon: Wind, needsVpk: true },
  { id: "extract", label: "Extractor", hint: "Get game models out for Blender", icon: PackageOpen },
  { id: "mods", label: "Mod Library", hint: "Name, thumbnail and credit your mods", icon: LayoutGrid },
  { id: "settings", label: "Settings", hint: "Themes, size, memory", icon: SettingsIcon },
];

export const pageInfo = (id: PageId) => PAGES.find((p) => p.id === id)!;

/** The lines of the GMod theme's main menu, in groups with a gap between them. */
export const MENU: PageId[][] = [
  ["mods", "browser"],
  ["voicelines", "vfx", "effects", "anims", "images", "select", "physics"],
  ["extract"],
];
