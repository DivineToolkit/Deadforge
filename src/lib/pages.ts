import { AudioLines, Clapperboard, FolderOpen, House, IdCard, Image as ImageIcon, LayoutGrid, PackageOpen, Palette, Settings as SettingsIcon, Sparkles, Wind, type LucideIcon } from "lucide-react";

export type PageId = "home" | "browser" | "voicelines" | "vfx" | "effects" | "anims" | "images" | "select" | "physics" | "extract" | "mods" | "settings";

/** A page: its name, what it is for, and whether a mod has to be open. */
export type PageInfo = { id: PageId; label: string; hint: string; icon: LucideIcon; needsVpk?: boolean; /** Its heading in the sidebar. */ group?: string };

export const PAGES: PageInfo[] = [
  { id: "home", label: "Home", hint: "Start here", icon: House },
  { id: "browser", label: "VPK Browser", hint: "Open a mod, look at its files", icon: FolderOpen, group: "Mods" },
  { id: "mods", label: "Mod Library", hint: "Add, switch on and off, and name your mods", icon: LayoutGrid, group: "Mods" },
  { id: "voicelines", label: "Voicelines", hint: "Listen to, replace or remove lines", icon: AudioLines, needsVpk: true, group: "Edit" },
  { id: "vfx", label: "Recolor", hint: "Give ability effects other colors", icon: Palette, needsVpk: true, group: "Edit" },
  { id: "effects", label: "Effects", hint: "Watch any effect, change its parts or build one", icon: Sparkles, group: "Edit" },
  { id: "anims", label: "Animations", hint: "Choose which animation plays where", icon: Clapperboard, needsVpk: true, group: "Edit" },
  { id: "images", label: "Icons & HUD", hint: "Change portraits, icons and HUD pictures", icon: ImageIcon, needsVpk: true, group: "Edit" },
  { id: "select", label: "Hero select", hint: "Change a hero's title, name and art", icon: IdCard, needsVpk: true, group: "Edit" },
  { id: "physics", label: "Physics", hint: "Change how hair and cloth move", icon: Wind, needsVpk: true, group: "Edit" },
  { id: "extract", label: "Extractor", hint: "Get the game's models, ready for Blender", icon: PackageOpen, group: "Game files" },
  { id: "settings", label: "Settings", hint: "Themes, size, preloading", icon: SettingsIcon },
];

export const pageInfo = (id: PageId) => PAGES.find((p) => p.id === id)!;

/** The lines of the GMod theme's main menu, in groups with a gap between them. */
export const MENU: PageId[][] = [
  ["mods", "browser"],
  ["voicelines", "vfx", "effects", "anims", "images", "select", "physics"],
  ["extract"],
];
