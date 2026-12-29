import { AudioLines, Box, Braces, File, FileText, Film, Image, Layers, Sparkles, Map as MapIcon, type LucideIcon } from "lucide-react";
import { grouped } from "../lib/numbers.ts";

/** How a file type is shown: an icon, a short name and a color family (see .ft-* in styles.css). */
export type FileKind = { id: string; label: string; icon: LucideIcon; tone: string };

const KINDS: Record<string, FileKind> = {
  texture: { id: "texture", label: "Texture", icon: Image, tone: "teal" },
  model: { id: "model", label: "Model", icon: Box, tone: "amber" },
  effect: { id: "effect", label: "Effect", icon: Sparkles, tone: "purple" },
  sound: { id: "sound", label: "Sound", icon: AudioLines, tone: "green" },
  material: { id: "material", label: "Material", icon: Layers, tone: "pink" },
  anim: { id: "anim", label: "Animation", icon: Film, tone: "blue" },
  map: { id: "map", label: "Map", icon: MapIcon, tone: "blue" },
  ui: { id: "ui", label: "UI / script", icon: Braces, tone: "slate" },
  text: { id: "text", label: "Text / data", icon: FileText, tone: "slate" },
  other: { id: "other", label: "Other", icon: File, tone: "slate" },
};

const BY_EXT: Record<string, string> = {
  vtex_c: "texture",
  png: "texture",
  tga: "texture",
  vmdl_c: "model",
  vmesh_c: "model",
  vphys_c: "model",
  vpcf_c: "effect",
  vsnd_c: "sound",
  vsndevts_c: "sound",
  wav: "sound",
  mp3: "sound",
  vmat_c: "material",
  vanim_c: "anim",
  vanmgrph_c: "anim",
  vseq_c: "anim",
  vmap_c: "map",
  vwrld_c: "map",
  vjs_c: "ui",
  vxml_c: "ui",
  vcss_c: "ui",
  vts_c: "ui",
  vdata_c: "text",
  txt: "text",
  vtxt_c: "text",
  kv3: "text",
  json: "text",
};

export function fileKind(ext: string): FileKind {
  return KINDS[BY_EXT[ext.toLowerCase()] ?? "other"];
}

/** Order of the filter chips. */
export const KIND_ORDER = ["texture", "model", "material", "effect", "sound", "anim", "map", "ui", "text", "other"].map((k) => KINDS[k]);

export const fileCount = (n: number) => `${grouped(n)} file${n === 1 ? "" : "s"}`;

export function fmtSize(n: number) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(1)} GB`;
}
