// Ready-made physics for each kind of part. The chain numbers of the kinds Valve's own heroes
// have (hair, ponytails, skirts, capes, coats, scarves, sleeves, straps, chains, tails, ears,
// wings) were measured from the game's models; the rest are tuned by hand from those.
import type { AddChain, PhysSettings } from "./PhysicsViewer";
import { along, asMade, COLUMNS, goalOf, GRAVITY, valueOf, type JointKey, type Model, type NumberKey } from "../lib/joints.ts";

export type ChainSet = Pick<AddChain, "stiff_top" | "stiff_tip" | "gravity" | "bend" | "radius" | "radius_tip" | "friction">;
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
// ---- Presets on joints -------------------------------------------------------------------------

/** Values for joints, as `putJoints` takes them; undefined = back to what the model has. */
export type JointValues = [i: number, key: JointKey, value: number | undefined][];

const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
const tidy = (v: number) => +v.toFixed(4);

/** A kind's numbers for the joints of a part the model already has, from its top to its tip. */
export function kindValues(m: Model, nodes: readonly number[], p: KindPreset): JointValues {
  const t = along(m.info, nodes);
  return nodes.flatMap((i): JointValues => {
    const own = (key: JointKey) => asMade(m, i, key);
    const at = t.get(i)!;
    // Thicker or rougher than the part was made can throw it off the body.
    const atMost = (key: JointKey, v: number) => Math.min(v, Number(own(key) ?? 0));
    return [
      [i, "goal_strength", tidy(lerp(p.set.stiff_top, p.set.stiff_tip, at))],
      [i, "goal_damping", undefined],
      [i, "gravity", p.set.gravity],
      [i, "mass", undefined],
      [i, "radius", tidy(atMost("radius", lerp(p.set.radius, p.set.radius_tip ?? p.set.radius, at)))],
      [i, "friction", atMost("friction", p.set.friction)],
      ...(own("bend") === null ? [] : ([[i, "bend", p.set.bend]] as JointValues)),
    ];
  });
}

/** How a part should feel, next to how Valve (or the mod's author) made it. */
export type Feel = { id: string; name: string; hint: string; pull: number; gravity: number; mass: number; friction: number };
export const FEELS: Feel[] = [
  { id: "own", name: "As made", hint: "The model's own physics", pull: 1, gravity: 1, mass: 1, friction: 1 },
  { id: "stiff", name: "Stiff", hint: "Keeps its shape, small moves", pull: 2.5, gravity: 1, mass: 1, friction: 1 },
  { id: "loose", name: "Loose", hint: "Swings more", pull: 0.4, gravity: 1, mass: 1, friction: 1 },
  { id: "floppy", name: "Floppy", hint: "Hardly held at all", pull: 0.1, gravity: 1.2, mass: 1, friction: 0.5 },
  { id: "heavy", name: "Heavy", hint: "Hangs down and swings slowly", pull: 0.6, gravity: 1.8, mass: 2, friction: 1 },
  { id: "floaty", name: "Floaty", hint: "Like under water", pull: 0.4, gravity: 0.25, mass: 1.5, friction: 0.5 },
];

/** A feel, from what each joint was made with. Only "As made" sets the collision size, any other leaves each joint its own. */
export function feelValues(m: Model, nodes: readonly number[], f: Pick<Feel, "pull" | "gravity" | "mass" | "friction">): JointValues {
  const back = [f.pull, f.gravity, f.mass, f.friction].every((x) => x === 1) ? (["radius"] as const) : [];
  return nodes.flatMap((i): JointValues => {
    const n = m.info.nodes[i];
    const to = goalOf(Math.min(1, n.anim_force * f.pull), Math.min(1, n.anim_vertex * f.pull));
    const far = m.stray.get(i);
    return [
      [i, "goal_strength", f.pull === 1 ? undefined : tidy(to.strength)],
      [i, "goal_damping", f.pull === 1 ? undefined : tidy(to.damping)],
      [i, "gravity", f.gravity === 1 ? undefined : tidy((n.gravity / GRAVITY) * f.gravity)],
      [i, "mass", f.mass === 1 ? undefined : f.mass],
      [i, "friction", f.friction === 1 ? undefined : tidy(n.friction * f.friction)],
      ...(far === undefined ? [] : ([[i, "stray", f.pull < 1 ? tidy(far / Math.max(0.1, f.pull)) : undefined]] as JointValues)),
      ...([...back, "stretch", "bend", "torsion"] as const).filter((k) => asMade(m, i, k) !== null).map((k): JointValues[number] => [i, k, undefined]),
    ];
  });
}

/** Saved values: for each column, the value at places from the top (0) to the tip (1). */
export type Profile = Partial<Record<NumberKey, [t: number, value: number][]>>;

export function profileOf(m: Model, joints: PhysSettings["joints"], nodes: readonly number[]): Profile {
  const t = along(m.info, nodes);
  const out: Profile = {};
  for (const { key } of COLUMNS) {
    if (key === "simulate") continue;
    const at = new Map<number, number[]>();
    for (const i of nodes) {
      const v = valueOf(m, joints, i, key);
      if (typeof v === "number") at.set(t.get(i)!, [...(at.get(t.get(i)!) ?? []), v]);
    }
    if (at.size) out[key] = [...at].sort(([a], [b]) => a - b).map(([x, v]) => [+x.toFixed(6), tidy(v.reduce((a, b) => a + b, 0) / v.length)]);
  }
  return out;
}

export function profileValues(m: Model, nodes: readonly number[], p: Profile): JointValues {
  const t = along(m.info, nodes);
  const read = (points: [number, number][], x: number) => {
    const k = points.findIndex(([at]) => at >= x);
    if (k < 0) return points[points.length - 1][1];
    if (k === 0) return points[0][1];
    const [[a, va], [b, vb]] = [points[k - 1], points[k]];
    return tidy(lerp(va, vb, b > a ? (x - a) / (b - a) : 0));
  };
  return nodes.flatMap((i) => (Object.entries(p) as [NumberKey, [number, number][]][]).filter(([key, points]) => points?.length && asMade(m, i, key) !== null).map(([key, points]): JointValues[number] => [i, key, read(points, t.get(i)!)]));
}

// Presets of your own, kept on this PC. The older ones held multipliers of a part or the numbers of an added chain.
export type Mine = { name: string } & ({ profile: Profile } | { feel: Pick<Feel, "pull" | "gravity" | "mass" | "friction"> } | { chain: ChainSet });
const MINE = "deadforge.physics.v2";
const OLD = { group: "deadforge.physics.v1.group", chain: "deadforge.physics.v1.chain" };

export function readMine(): Mine[] {
  const list = (key: string): { name?: unknown; set?: Record<string, number> }[] => {
    try {
      const v = JSON.parse(localStorage.getItem(key) ?? "[]");
      return Array.isArray(v) ? v.filter((x) => typeof x?.name === "string") : [];
    } catch {
      return [];
    }
  };
  const num = (v: unknown, or: number) => (Number.isFinite(v) ? Number(v) : or);
  const saved = localStorage.getItem(MINE);
  if (saved !== null) return list(MINE) as unknown as Mine[];
  return [
    ...list(OLD.group).filter((x) => x.set).map(({ name, set }): Mine => ({ name: String(name), feel: { pull: num(set!.stiffness, 1), gravity: num(set!.gravity, 1), mass: num(set!.weight, 1), friction: num(set!.friction, 1) } })),
    ...list(OLD.chain).filter((x) => x.set).map(({ name, set }): Mine => ({ name: String(name), chain: { stiff_top: num(set!.stiff_top, 0.5), stiff_tip: num(set!.stiff_tip, 0.2), gravity: num(set!.gravity, 1), bend: num(set!.bend, 0.5), radius: num(set!.radius, 0.5), radius_tip: num(set!.radius_tip, 0.5), friction: num(set!.friction, 0.1) } })),
  ];
}
/** False when this PC has no room for them. */
export function writeMine(list: Mine[]): boolean {
  try {
    localStorage.setItem(MINE, JSON.stringify(list));
    return true;
  } catch {
    return false;
  }
}
