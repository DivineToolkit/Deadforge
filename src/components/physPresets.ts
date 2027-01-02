// Ready-made physics for each kind of part. The chain numbers of the kinds Valve's own heroes
// have (hair, ponytails, skirts, capes, coats, scarves, sleeves, straps, chains, tails, ears,
// wings) were measured from the game's models; the rest are tuned by hand from those.
import type { AddChain, GroupSetting, PhysNode } from "./PhysicsViewer";

type ChainSet = Pick<AddChain, "stiff_top" | "stiff_tip" | "gravity" | "bend" | "radius" | "radius_tip" | "friction">;
export type KindPreset = { id: string; name: string; hint: string; cat: "Hair" | "Clothes" | "Dangling" | "Body parts"; /** Bone names it suits. */ match: RegExp; set: ChainSet };

const k = (id: string, name: string, cat: KindPreset["cat"], match: RegExp, hint: string, [stiff_top, stiff_tip, gravity, bend, radius, radius_tip, friction]: number[]): KindPreset => ({
  id,
  name,
  hint,
  cat,
  match,
  // Keep built-in padding modest. Manual thickness controls retain their full range.
  set: { stiff_top, stiff_tip, gravity, bend, radius: Math.min(radius, 0.6), radius_tip: Math.min(radius_tip, 1), friction },
});

/** Most specific first: the first whose names fit is the one suggested. */
export const KINDS: KindPreset[] = [
  // ------------------------------------------------------------- top, tip, grav, fold, r, r tip, friction
  k("bangs", "Bangs", "Hair", /bangs?(_|\d|$)|fringe/i, "Stays in shape, only the ends move", [0.8, 0.55, 0.8, 1, 0.3, 0.3, 0.1]),
  k("ponytail", "Ponytail", "Hair", /pony|pig_?tail/i, "Like Wraith's: swings a lot toward the end", [0.4, 0.1, 1, 1, 2, 1, 0]),
  k("braid", "Braid", "Hair", /braid|dread/i, "Heavy rope of hair: slow, with some weight", [0.35, 0.1, 1.3, 0.6, 1, 1, 0.1]),
  k("beard", "Beard", "Hair", /beard|mustache|moustache/i, "Barely moves, sways at the end", [0.8, 0.5, 1, 1, 0.3, 0.5, 0.1]),
  k("fur", "Fur collar", "Hair", /(^|_)fur(_|\d|$)|mane/i, "Short and springy", [0.75, 0.5, 0.6, 1, 0.4, 0.6, 0.1]),
  k("hair_short", "Short hair", "Hair", /short_?hair/i, "Keeps its style, the ends move", [0.5, 0.4, 1, 1, 0.4, 0.4, 0.1]),
  k("hair", "Medium hair", "Hair", /hair/i, "Like Valve's own hair", [0.65, 0.3, 1, 1, 0.5, 1, 0.1]),
  k("hair_long", "Long hair", "Hair", /long_?hair/i, "Loose hair down the back", [0.4, 0.1, 1, 1, 2, 1, 0]),

  k("cape", "Cape / cloak", "Clothes", /cape|cloak/i, "Holds at the shoulders, flows behind", [0.6, 0.15, 1, 0.5, 1.5, 4, 0.1]),
  k("dress", "Long dress", "Clothes", /dress|gown/i, "Heavy hem, swings wide, stays off the legs", [0.75, 0.3, 1.1, 0.55, 0.5, 4, 0.3]),
  k("skirt", "Skirt", "Clothes", /skirt/i, "Like Valve's own: the waist holds, the hem swings and stays off the legs", [0.8, 0.45, 1, 0.65, 0.5, 4, 0.3]),
  k("coat", "Coat tails", "Clothes", /coat|jacket|robe|lapel/i, "Open at the front, long and loose", [0.5, 0.25, 1, 0.6, 0.5, 2.5, 0.2]),
  k("sleeve", "Wide sleeve", "Clothes", /sleeve|cuff/i, "Hangs off the arm", [0.3, 0.1, 1, 0.6, 0.1, 0.5, 0]),
  k("scarf", "Scarf", "Clothes", /scarf|shawl/i, "Soft, with a lazy swing", [0.6, 0.3, 1, 0.6, 1, 2, 0.1]),
  k("tie", "Tie", "Clothes", /(^|_)(neck)?tie(_|\d|$)/i, "Hangs on the chest", [0.65, 0.35, 1, 0.8, 1, 2, 0.1]),
  k("ribbon", "Ribbon / bow", "Clothes", /ribbon|bow_?tie|(^|_)bow(_|\d|$)|sash|(^|_)lace|veil/i, "Very light, flutters", [0.45, 0.15, 0.6, 0.5, 0.3, 0.5, 0]),
  k("hood", "Hood", "Clothes", /hood/i, "Mostly keeps its shape", [0.8, 0.6, 1, 1, 1, 1, 0.1]),
  k("cloth", "Loose cloth", "Clothes", /cloth|flap|apron|(^|_)rag|banner|flag/i, "Flaps and aprons", [0.6, 0.1, 1, 0.5, 0.5, 0.5, 0.1]),

  k("earring", "Earring", "Dangling", /earring|ear_ring/i, "Small and light, dangles freely", [0.1, 0, 1, 0, 0.3, 0.3, 0]),
  k("chain", "Chain / necklace", "Dangling", /chain|necklace|pendant|charm|(^|_)bell(_|\d|$)/i, "Just hangs, with weight", [0.1, 0, 1.3, 0, 0.5, 0.5, 0.1]),
  k("rope", "Rope / cable", "Dangling", /rope|cord|cable|wire|hose/i, "Hangs but keeps a bend", [0.2, 0.1, 1, 0.5, 0.5, 0.5, 0.1]),
  k("tassel", "Tassel", "Dangling", /tassel|fringe_/i, "Light and swingy", [0.2, 0, 1, 0.2, 0.3, 0.3, 0]),
  k("strap", "Strap / belt", "Dangling", /strap|belt/i, "Stiff leather, small swings", [0.5, 0.25, 1, 0.8, 0.5, 0.5, 0.1]),
  k("pouch", "Pouch / bag", "Dangling", /pouch|purse|bag|holster/i, "Heavy, knocks against the hip", [0.5, 0.3, 1.5, 0.9, 1, 2, 0.4]),

  k("tail", "Tail", "Body parts", /tail/i, "Like Valve's own tails", [0.6, 0.2, 0.8, 0.5, 1, 2, 0]),
  k("ear", "Animal ears", "Body parts", /(^|_)ears?(_|\d|$)/i, "Flick and spring back", [0.6, 0.45, 0.5, 1, 0.5, 0.5, 0]),
  k("wing", "Wing / feather", "Body parts", /wing|feather/i, "Stiff, bounces at the end", [0.8, 0.55, 0.5, 1, 1, 1, 0]),
  k("tentacle", "Tentacle", "Body parts", /tentacle|tongue/i, "Floats and curls: no gravity", [0.7, 0.1, 0, 0.3, 0.5, 0.5, 0]),
  k("antenna", "Antenna", "Body parts", /antenna/i, "Thin and whippy", [0.75, 0.3, 0.3, 1, 0.3, 0.3, 0]),
];

const byId = (id: string) => KINDS.find((x) => x.id === id)!;

/** The kind some bones look like, going by their names (null = can't tell). */
export function kindGuess(bones: string[]): KindPreset | null {
  const hit = KINDS.find((p) => bones.some((b) => p.match.test(b)));
  if (!hit) return null;
  if (hit.id === "hair") return byId(bones.length <= 3 ? "hair_short" : bones.length <= 6 ? "hair" : "hair_long");
  return hit;
}
export const presetOr = (bones: string[]): KindPreset => kindGuess(bones) ?? byId("tail");

// ---- Jiggle ---------------------------------------------------------------------------------

type JiggleSet = Required<Pick<AddChain, "spring" | "damping" | "angle" | "sag" | "bounce" | "bounce_damping" | "bounce_max">> & { spring2: number | null; damping2: number | null };
export type JigglePreset = { id: string; name: string; hint: string; match?: RegExp; set: JiggleSet };
const j = (id: string, name: string, hint: string, v: [number, number, number | null, number | null, number, number, number, number, number], match?: RegExp): JigglePreset => ({
  id,
  name,
  hint,
  match,
  set: { spring: v[0], damping: v[1], spring2: v[2], damping2: v[3], angle: v[4], sag: v[5], bounce: v[6], bounce_damping: v[7], bounce_max: v[8] },
});
export const JIGGLES: JigglePreset[] = [
  // ------------------------ spring, settle, other way ×2, angle, sag, bounce, its settling, its reach
  j("chest", "Chest", "Bounces up and down more than side to side", [160, 5, 100, 4, 18, 0, 140, 6, 0.8], /breast|boob|chest_fat|bust|(^|_)tit/i),
  j("butt", "Butt", "Firm, short wobble", [200, 8, 150, 6, 14, 0, 220, 9, 0.6], /butt|glute|booty|ass_|_ass/i),
  j("belly", "Belly", "Slow and heavy", [70, 4, 60, 4, 16, 30, 80, 5, 0.8], /belly|gut|stomach|(^|_)fat/i),
  j("thigh", "Thigh / cheek", "A small ripple", [260, 10, 260, 10, 8, 0, 260, 12, 0.3], /thigh|cheek|calf/i),
  j("ear", "Ear / horn tip", "Flicks and springs back", [220, 4, null, null, 30, 0, 0, 5, 1], /(^|_)ears?(_|\d|$)|horn/i),
  j("earring", "Earring / charm", "Dangles freely", [35, 1, null, null, 60, 60, 0, 5, 1], /earring|charm|pendant|(^|_)bell(_|\d|$)/i),
  j("antenna", "Antenna", "Thin, wobbles for a while", [300, 1, null, null, 35, 0, 0, 5, 1], /antenna/i),
  j("hair", "Hair tuft", "A lock of hair on one bone", [90, 4, null, null, 25, 10, 0, 5, 1], /hair|bang|tuft/i),
  j("pouch", "Pouch / holster", "Heavy, stops quickly", [80, 7, null, null, 20, 40, 0, 5, 1], /pouch|bag|purse|holster|strap|belt/i),
  j("firm", "Firm", "Hardly moves", [320, 14, null, null, 10, 0, 0, 5, 1]),
  j("soft", "Soft", "Gentle wobble", [100, 4, null, null, 25, 0, 0, 5, 1]),
  j("bouncy", "Bouncy", "Cartoon bounce", [90, 1.5, null, null, 40, 0, 90, 2, 1.6]),
  j("jelly", "Jelly", "Wobbles every way for ages", [60, 0.8, null, null, 45, 0, 60, 1.2, 1.4]),
];
export const jiggleGuess = (bone: string) => JIGGLES.find((p) => p.match?.test(bone)) ?? JIGGLES.find((p) => p.id === "soft")!;
// ---- The model's own parts --------------------------------------------------------------------

const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
const mean = (v: number[]) => v.reduce((a, b) => a + b, 0) / Math.max(1, v.length);

/** Multipliers that bring a part the model already has to a kind's numbers. */
export function asKind(p: KindPreset, nodes: PhysNode[]): GroupSetting {
  const moving = nodes.filter((n) => !n.pinned);
  const list = moving.length ? moving : nodes;
  const times = (want: number, have: number, max: number) => (have > 1e-6 ? Math.round(clamp(want / have, 0, max) * 20) / 20 : 1);
  // Stored as the cube of the stiffness.
  const goal = ((p.set.stiff_top + p.set.stiff_tip) / 2) ** 3;
  return {
    on: true,
    stiffness: Math.max(0.05, times(goal, mean(list.map((n) => n.anim_force)), 4)),
    gravity: times(p.set.gravity * 360, mean(list.map((n) => n.gravity)), 3),
    weight: 1,
    radius: times((p.set.radius + (p.set.radius_tip ?? p.set.radius)) / 2, mean(list.map((n) => n.radius)), 1),
    friction: times(p.set.friction, mean(list.map((n) => n.friction)), 1),
  };
}

/** How a part should feel, next to how Valve (or the mod's author) made it. */
export const FEELS: { id: string; name: string; hint: string; set: Omit<GroupSetting, "on" | "radius"> }[] = [
  { id: "own", name: "As made", hint: "The model's own physics", set: { stiffness: 1, gravity: 1, weight: 1, friction: 1 } },
  { id: "stiff", name: "Stiff", hint: "Keeps its shape, small moves", set: { stiffness: 2.5, gravity: 1, weight: 1, friction: 1 } },
  { id: "loose", name: "Loose", hint: "Swings more", set: { stiffness: 0.4, gravity: 1, weight: 1, friction: 1 } },
  { id: "floppy", name: "Floppy", hint: "Hardly held at all", set: { stiffness: 0.1, gravity: 1.2, weight: 1, friction: 0.5 } },
  { id: "heavy", name: "Heavy", hint: "Hangs down and swings slowly", set: { stiffness: 0.6, gravity: 1.8, weight: 2, friction: 1 } },
  { id: "floaty", name: "Floaty", hint: "Like under water", set: { stiffness: 0.4, gravity: 0.25, weight: 1.5, friction: 0.5 } },
];

/** What a feel changes: only "As made" sets the collision size, any other leaves each part its own. */
export const feelSet = (f: (typeof FEELS)[number]): Partial<GroupSetting> => (f.id === "own" ? { ...f.set, radius: 1 } : f.set);

/** `groups` with `to` written to these parts; one not in it starts from `plain`. */
export const withChange = (groups: Record<string, GroupSetting>, ids: string[], to: Partial<GroupSetting>, plain: GroupSetting): Record<string, GroupSetting> => ({
  ...groups,
  ...Object.fromEntries(ids.map((id) => [id, { ...(groups[id] ?? plain), ...to }])),
});
