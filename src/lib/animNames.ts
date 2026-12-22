// Animation graphs and clips in plain words.

/** What each graph drives (the rest show their file name). */
const GRAPHS: Record<string, string> = {
  hero: "Main (in a match)",
  hero_ui: "Menus & hero select",
  hero_locomotion: "Moving around",
  hero_melee: "Melee",
  hero_aim: "Aiming",
  hero_weapon: "Weapon",
  hero_abilities: "Abilities",
  hero_emotes: "Emotes",
};
const VARIANTS: [RegExp, string][] = [
  [/^wip/, "unfinished version"],
  [/^(out_of_combat|ooc)/, "out of combat"],
  [/^hideout/, "in the hideout"],
  [/^invis(ible)?/, "while invisible"],
  [/^item/, "using an item"],
];

export const words = (s: string) => s.replace(/[_-]+/g, " ").replace(/\s+/g, " ").trim();
export const clipName = (clip: string) => (clip.split("/").pop() ?? clip).replace(/\.vnmclip$/, "");

/** "wip_out_of_combat" -> "unfinished version, out of combat". */
function variant(s: string): string {
  const out: string[] = [];
  for (let rest = s.toLowerCase(); rest; ) {
    const hit = VARIANTS.find(([r]) => r.test(rest));
    if (!hit) return [...out, words(rest)].join(", ");
    out.push(hit[1]);
    rest = rest.replace(hit[0], "").replace(/^_/, "");
  }
  return out.join(", ");
}

/** "hero_aim (wip)" -> "Aiming (unfinished version)". */
export function graphLabel(name: string): string {
  const [base, extra] = name.split(" (");
  const nice = GRAPHS[base] ?? words(base);
  return extra ? `${nice} (${variant(extra.replace(/\)$/, ""))})` : nice;
}

/** "Hero_UI/Hero_Select/ui_hero_select" -> "Hero Select" (the state that plays the clip). */
export function screenOf(node: string): string {
  const parts = node.split("/");
  return words(parts.length > 1 ? parts[parts.length - 2] : parts[0]);
}

/** "models/heroes_staging/gen_man/clips/x.vnmclip" -> "gen_man". */
export const clipFolder = (clip: string) => clip.split("/")[2] ?? "";

/** The character folder holding most of a skeleton's clips: the rest are shared ones. */
export function homeFolder(clips: { clip: string }[]): string {
  const count = new Map<string, number>();
  for (const c of clips) count.set(clipFolder(c.clip), (count.get(clipFolder(c.clip)) ?? 0) + 1);
  return [...count].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "";
}
