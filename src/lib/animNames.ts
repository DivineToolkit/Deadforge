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

/** The button that softens a clip's neck twist. */
export const softenLabel = (headTurn: number | null | undefined) => (headTurn == null ? "Soften neck" : `Soften neck (${Math.round(headTurn)}°)`);
/** Said above the buttons: one click changes the mod. */
export const SOFTEN_HELP =
  "“Soften neck” changes that clip in your mod at once, for this hero only: it spreads a head turn over the neck and upper back, and the head still faces the same way. The number is how far the head turns against the neck. “softened ×” puts the clip back.";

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

/** What the states of the shared graphs mean to a creator, under its heading and in the order shown. */
const ROLES: Record<string, Record<string, string>> = {
  Menus: { Menu: "Menus & hero select" },
  Standing: { Idle: "Standing", Turns: "Turning on the spot", Sleep_Shop: "Sleeping & shopping" },
  Moving: {
    HasPath: "Walking & running", GroundDash: "Dashing", InAir: "Jumping & in the air", Slide: "Sliding", Mantle: "Climbing ledges",
    Zipline: "Zipline", "Rope Climb": "Climbing ropes", SHARED_Leans: "Leaning into turns", MotionAdditive: "Added to every move",
  },
  "Abilities & items": { AbilityMask: "Abilities", HERO_AbilityAdditive: "Added during abilities", Cast: "Using items", Throw: "Throwing" },
  Fighting: { HERO_Shoot: "Shooting", AimAdditive: "Aiming", Reload: "Reloading", Melee: "Melee", Parry: "Parrying" },
  "Getting hit": { Flinch: "Flinching", Knockdown: "Knocked down", Lift: "Lifted up" },
  Other: { PlayerControl: "Main", Emote: "Emotes", HERO_MaskLayer: "Extra layer", HERO_Overlay: "Extra layer", HERO_AdditiveLayer: "Extra layer" },
};
const KNOWN = Object.entries(ROLES).flatMap(([title, roles]) => Object.entries(roles).map(([role, label]) => ({ title, role, label })));
/** Nearly every move plays this one. */
const UPPER_BODY = { title: "Moving", role: "", label: "Upper body during moves" };

type Graph = { name: string; roles: string[]; helper: boolean };

/** A hero's graphs under plain headings, each with a name of its own. */
export function graphGroups<G extends Graph>(graphs: G[]): { title: string; list: (G & { label: string })[] }[] {
  const rows = graphs.map((g) => {
    const [base, extra] = g.name.split(" (");
    const plays = g.helper ? [] : /upper_?body/.test(base) ? [UPPER_BODY] : KNOWN.filter((r) => g.roles.includes(r.role));
    const says = plays.map((r, i) => (i ? r.label.toLowerCase() : r.label)).join(", ");
    const label = !says ? graphLabel(g.name) : extra ? `${says} (${variant(extra.replace(/\)$/, ""))})` : says;
    return { title: g.helper ? "Helpers" : plays[0]?.title ?? "Other", order: plays[0] === UPPER_BODY ? KNOWN.length : KNOWN.indexOf(plays[0]), base, row: { ...g, label } };
  });
  const groups = [...Object.keys(ROLES), "Helpers"].map((title) => {
    const own = rows.filter((r) => r.title === title).sort((a, b) => a.order - b.order);
    const twice = new Set(own.map((r) => r.row.label).filter((l, i, all) => all.indexOf(l) !== i));
    return { title, list: own.map((r) => (twice.has(r.row.label) ? { ...r.row, label: `${r.row.label}: ${words(r.base)}` } : r.row)) };
  });
  return groups.filter((g) => g.list.length);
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
