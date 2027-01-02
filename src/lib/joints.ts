// The values of single joints, as Valve's ModelDoc shows them in the table of a cloth chain: what the
// model was made with, what the user set over it, and how that compiles (dl-model's phys_joints.rs does
// the same to the file).
import type { AddChain, GroupSetting, PhysInfo, PhysSettings } from "../components/PhysicsViewer";

/** What the user set for a joint; what is left out stays as the model has it. */
export type JointSetting = {
  simulate?: boolean;
  /** 0 to 1. */
  goal_strength?: number;
  goal_damping?: number;
  /** 1 = normal. */
  gravity?: number;
  /** Times the joint's own. */
  mass?: number;
  /** Inches. */
  radius?: number;
  friction?: number;
  /** The link to the joint above, to the one above that, and to the third. */
  stretch?: number;
  bend?: number;
  torsion?: number;
  /** Inches. */
  stray?: number;
};
export type JointKey = keyof JointSetting;
export type NumberKey = Exclude<JointKey, "simulate">;
/** null = the joint has no such value. */
export type JointValue = number | boolean | null;

export type Column = { key: JointKey; name: string; /** In a narrow column. */ short: string; tip: string; max: number; /** For the slider: the usual range. */ from: number; to: number; step: number; places: number; unit?: string; tint?: "stretch" | "bend" | "torsion" };
const n = (key: NumberKey, name: string, short: string, tip: string, from: number, to: number, step: number, more: Partial<Column> = {}): Column => ({ key, name, short, tip, from, to, step, places: step < 0.05 ? 2 : step < 1 ? 2 : 0, max: to, ...more });

/** The columns in ModelDoc's order. */
export const COLUMNS: Column[] = [
  { key: "simulate", name: "Simulate", short: "Sim", tip: "On: this joint moves by itself. Off: it follows the animation exactly.", from: 0, to: 1, max: 1, step: 1, places: 0 },
  n("stretch", "Stretch Stiffness", "Stretch", "How firmly the joint keeps its distance to the joint above it.", 0, 1, 0.01, { tint: "stretch" }),
  n("bend", "Bend Stiffness", "Bend", "How much the chain resists folding here. It ties the joint to the second one above it.", 0, 1, 0.01, { tint: "bend" }),
  n("torsion", "Torsion Stiffness", "Torsion", "How much the chain resists twisting here. It ties the joint to the third one above it.", 0, 1, 0.01, { tint: "torsion" }),
  n("goal_strength", "Goal Strength", "Goal", "How hard the joint is pulled to where the animation has it. 0 hangs freely, 1 does not move by itself. This is the one that makes a part loose or stiff.", 0, 1, 0.01),
  n("goal_damping", "Goal Damping", "Damping", "How much of its swing the joint loses on the way back. Small numbers do a lot: 0.005 is usual.", 0, 1, 0.005, { places: 3 }),
  n("mass", "Mass", "Mass", "How heavy the joint is next to its neighbours, times what it was made with.", 0.1, 10, 0.1, { max: 1000, unit: "×" }),
  n("gravity", "Gravity", "Gravity", "1 is normal, 0 floats, below 0 falls up.", -2, 4, 0.05, { max: 100 }),
  n("radius", "Collision Radius", "Radius", "How thick the joint is when it touches the body, in inches.", 0, 8, 0.1, { max: 100, unit: "in" }),
  n("stray", "Stray Radius", "Stray", "The furthest the joint may get from where the animation has it, in inches.", 0, 40, 0.5, { max: 1000, unit: "in" }),
  n("friction", "Friction", "Friction", "How much the joint drags when it rubs on the body.", 0, 1, 0.01),
];
export const columnOf = (key: JointKey) => COLUMNS.find((c) => c.key === key)!;
/** The smallest and biggest number a cell takes. */
export const limit = (c: Column, v: number) => Math.min(c.max, Math.max(c.key === "gravity" ? -c.max : c.key === "mass" ? 0.01 : 0, v));
export const shown = (c: Column, v: number) => String(+v.toFixed(c.places));

// ---- how ModelDoc compiles a goal ----

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const vertexOf = (force: number, damping: number) => {
  if (force < 1e-4) return 0;
  if (force >= 1) return damping;
  const z = damping / Math.sqrt(force * (1 - force));
  return 1 - (1 - force) * (Math.sqrt(1 + z * z) - z) ** 2;
};
/** The compiled pull and swing loss of a goal strength and damping. */
export const goal = (strength: number, damping: number): [force: number, vertex: number] => {
  const force = clamp01(strength) ** 3;
  return [force, vertexOf(force, clamp01(damping))];
};
/** The goal strength and damping that compile to a pull and a swing loss. */
export function goalOf(force: number, vertex: number): { strength: number; damping: number } {
  const strength = Math.cbrt(clamp01(force));
  if (force < 1e-4) return { strength, damping: 0 };
  if (force >= 1) return { strength: 1, damping: clamp01(vertex) };
  const t = Math.max(Math.sqrt(Math.max(1 - vertex, 0) / (1 - force)), 1e-6);
  return { strength, damping: clamp01(((1 / t - t) / 2) * Math.sqrt(force * (1 - force))) };
}

// ---- what a model has ----

/** Gravity of 1, as it is compiled. */
export const GRAVITY = 360;
const round = (v: number) => +v.toFixed(5);

export type Model = {
  info: PhysInfo;
  /** Per joint: how firm its links to the first, second and third joint above are; null = no such link. */
  links: (number | null)[][];
  /** Per joint: how far it may stray, in inches. */
  stray: Map<number, number>;
  /** Per link of the file: the joint it belongs to and how many joints up the other one is. */
  rods: ([joint: number, up: number] | null)[];
};

/** `added`: the physics given to bones that had none; their links are there as soon as they are asked for. */
export function modelOf(info: PhysInfo, added: readonly AddChain[] = []): Model {
  const up = (from: number, to: number) => {
    for (let i = 1, at = from; i <= 3; i++) {
      at = info.nodes[at]?.parent ?? -1;
      if (at < 0) return 0;
      if (at === to) return i;
    }
    return 0;
  };
  const links = info.nodes.map((): (number | null)[] => [null, null, null]);
  const rods = info.rods.map(([a, b, , , relax]): [number, number] | null => {
    const ab = up(b, a);
    const of: [number, number] | null = ab ? [b, ab] : ((ba) => (ba ? [a, ba] : null))(up(a, b));
    if (of && links[of[0]]) links[of[0]][of[1] - 1] = relax;
    return of;
  });
  if (added.length) {
    const at = new Map(info.nodes.map((n, i) => [n.name, i]));
    for (const c of added)
      c.bones.forEach((b, k) => {
        const of = links[at.get(b) ?? -1];
        if (!of || c.bones.length < 2) return;
        if (k >= 2) of[1] = Math.min(1, c.bend);
        if (k >= 3) of[2] = Math.min(1, c.torsion ?? 0);
      });
  }
  return { info, links, rods, stray: new Map(info.strays.map(([i, dist]) => [i, dist])) };
}

/** How firm link `k` of the file is now. */
export function linkOf(m: Model, joints: PhysSettings["joints"], k: number): number {
  const own = m.info.rods[k][4];
  const of = m.rods[k];
  if (!of) return own;
  const key = LINKS[of[1] - 1];
  return joints[m.info.nodes[of[0]].name]?.[key] ?? m.links[of[0]][of[1] - 1] ?? own;
}

const LINKS = ["stretch", "bend", "torsion"] as const;
const STEPS: Partial<Record<JointKey, number>> = { stretch: 0, bend: 1, torsion: 2 };

/** What joint `i` was made with. */
export function asMade(m: Model, i: number, key: JointKey): JointValue {
  const node = m.info.nodes[i];
  if (!node || node.pinned) return null;
  switch (key) {
    case "simulate":
      return !(node.anim_force >= 1 && node.anim_vertex >= 1);
    case "goal_strength":
      return round(goalOf(node.anim_force, node.anim_vertex).strength);
    case "goal_damping":
      return round(goalOf(node.anim_force, node.anim_vertex).damping);
    case "gravity":
      return round(node.gravity / GRAVITY);
    case "mass":
      return node.inv_mass > 0 ? 1 : null;
    case "radius":
      return round(node.radius);
    case "friction":
      return round(node.friction);
    case "stray":
      return m.stray.has(i) ? round(m.stray.get(i)!) : null;
    default: {
      const v = m.links[i][STEPS[key]!];
      return v == null ? null : round(v);
    }
  }
}

/** What joint `i` has now. */
export function valueOf(m: Model, joints: PhysSettings["joints"], i: number, key: JointKey): JointValue {
  const own = asMade(m, i, key);
  if (own === null) return null;
  return joints[m.info.nodes[i].name]?.[key] ?? own;
}

/** The numbers the solver takes for joint `i`. */
export function compiled(m: Model, joints: PhysSettings["joints"], i: number) {
  const raw = m.info.nodes[i];
  const s = joints[raw.name];
  let [force, vtx] = [raw.anim_force, raw.anim_vertex];
  if (s && s.simulate !== false && (s.goal_strength !== undefined || s.goal_damping !== undefined)) {
    const own = goalOf(force, vtx);
    [force, vtx] = goal(s.goal_strength ?? own.strength, s.goal_damping ?? own.damping);
  }
  return {
    locked: s?.simulate === false,
    force,
    vtx,
    gravity: s?.gravity !== undefined ? s.gravity * GRAVITY : raw.gravity,
    inv: raw.inv_mass > 0 && s?.mass ? raw.inv_mass / s.mass : raw.inv_mass,
    radius: s?.radius ?? raw.radius,
    friction: s?.friction ?? raw.friction,
  };
}

/** A joint's settings with some put in; what is back to what the model has is left out. */
export function withValues(m: Model, joints: PhysSettings["joints"], set: Iterable<readonly [i: number, key: JointKey, value: number | boolean | undefined]>): PhysSettings["joints"] {
  const next = { ...joints };
  for (const [i, key, value] of set) {
    const name = m.info.nodes[i]?.name;
    if (!name) continue;
    const own = asMade(m, i, key);
    const { [key]: _, ...others } = next[name] ?? {};
    const same = value === undefined || own === null || (typeof value === "number" && typeof own === "number" ? Math.abs(value - own) < 1e-5 : value === own);
    const now: JointSetting = same ? others : { ...others, [key]: value };
    if (Object.keys(now).length) next[name] = now;
    else delete next[name];
  }
  return next;
}

/** The settings with values of joints put in. A link an added chain does not have yet is given to it. */
export function putJoints(info: PhysInfo, s: PhysSettings, set: (readonly [i: number, key: JointKey, value: number | boolean | undefined])[]): PhysSettings {
  let { added, joints } = s;
  for (const [i, key, value] of set) {
    if ((key !== "bend" && key !== "torsion") || !(Number(value) > 0)) continue;
    const name = info.nodes[i]?.name;
    const from = key === "bend" ? 2 : 3;
    const chain = added.find((c) => c.bones.indexOf(name) >= from);
    if (!chain || (chain[key] ?? 0) > 0) continue;
    added = added.map((c) => (c === chain ? { ...c, [key]: value } : c));
    joints = { ...joints };
    for (const b of chain.bones.slice(from)) if (b !== name && joints[b]?.[key] === undefined) joints[b] = { ...joints[b], [key]: 0 };
  }
  return { ...s, added, joints: withValues(modelOf(info, added), joints, set) };
}

const usual = (g: GroupSetting) => g.on && g.stiffness === 1 && g.gravity === 1 && g.radius === 1 && g.weight === 1 && g.friction === 1;
/** Older settings gave a whole part multipliers: the same as values of its joints. */
export function groupsAsJoints(m: Model, s: PhysSettings): PhysSettings {
  const set: [number, JointKey, number | boolean][] = [];
  const by = new Map(m.info.groups.map((g) => [g.id, g]));
  const left: PhysSettings["groups"] = {};
  for (const [id, gs] of Object.entries(s.groups)) {
    const g = by.get(id);
    if (!g) {
      left[id] = gs;
      continue;
    }
    if (usual(gs)) continue;
    for (const i of g.nodes) {
      const raw = m.info.nodes[i];
      const own = s.joints[raw?.name];
      if (!raw) continue;
      const put = (key: JointKey, v: number | boolean) => own?.[key] === undefined && set.push([i, key, v]);
      if (!gs.on) put("simulate", false);
      if (gs.stiffness !== 1) {
        const to = goalOf(clamp01(raw.anim_force * gs.stiffness), clamp01(raw.anim_vertex * gs.stiffness));
        put("goal_strength", round(to.strength));
        put("goal_damping", round(to.damping));
        if (gs.on && gs.stiffness < 0.999 && m.stray.has(i)) put("stray", round(m.stray.get(i)! / Math.max(0.1, gs.stiffness)));
      }
      if (gs.gravity !== 1) put("gravity", round((raw.gravity / GRAVITY) * gs.gravity));
      if (gs.weight !== 1 && gs.weight > 0) put("mass", gs.weight);
      if (gs.radius !== 1) put("radius", round(raw.radius * gs.radius));
      if (gs.friction !== 1) put("friction", round(clamp01(raw.friction * gs.friction)));
    }
  }
  return { ...s, groups: left, joints: withValues(m, s.joints, set) };
}

// ---- rows ----

/** The joints of a part, each chain from its top to its tip. */
export function inOrder(info: PhysInfo, nodes: readonly number[]): number[] {
  const mine = new Set(nodes);
  const kids = new Map<number, number[]>();
  const tops: number[] = [];
  for (const i of [...nodes].sort((a, b) => a - b)) {
    const p = info.nodes[i].parent;
    if (mine.has(p)) kids.set(p, [...(kids.get(p) ?? []), i]);
    else tops.push(i);
  }
  const out: number[] = [];
  const seen = new Set<number>();
  const walk = (i: number) => {
    if (seen.has(i)) return;
    seen.add(i);
    out.push(i);
    for (const k of kids.get(i) ?? []) walk(k);
  };
  tops.forEach(walk);
  nodes.forEach(walk);
  return out;
}

/** Where each joint of a part is between the top (0) and the tip (1) of its chain; cloth without bones goes by height. */
export function along(info: PhysInfo, nodes: readonly number[]): Map<number, number> {
  const mine = new Set(nodes);
  const deep = new Map<number, number>();
  const depth = (i: number): number => {
    const known = deep.get(i);
    if (known !== undefined) return known;
    deep.set(i, 0);
    const p = info.nodes[i].parent;
    const d = mine.has(p) ? depth(p) + 1 : 0;
    deep.set(i, d);
    return d;
  };
  nodes.forEach(depth);
  // How far down the chain each joint is on goes.
  const end = new Map<number, number>(nodes.map((i) => [i, deep.get(i)!]));
  for (const i of [...nodes].sort((a, b) => deep.get(b)! - deep.get(a)!)) {
    const p = info.nodes[i].parent;
    if (mine.has(p)) end.set(p, Math.max(end.get(p)!, end.get(i)!));
  }
  if (Math.max(0, ...deep.values()) > 0) return new Map(nodes.map((i) => [i, end.get(i) ? deep.get(i)! / end.get(i)! : 0]));
  const height = nodes.map((i) => info.nodes[i].pos[2]);
  const [low, high] = [Math.min(...height), Math.max(...height)];
  return new Map(nodes.map((i, k) => [i, high - low > 0.01 ? (high - height[k]) / (high - low) : 0]));
}

// ---- copy and paste ----

/** Cells as text a spreadsheet takes: a line per joint, tabs between the columns. */
export const asText = (rows: JointValue[][]) => rows.map((r) => r.map((v) => (v === null ? "" : typeof v === "boolean" ? (v ? "1" : "0") : String(v))).join("\t")).join("\n");
/** The same text read back; what is no number is null. */
export const fromText = (text: string): (number | null)[][] =>
  text
    .replace(/\r/g, "")
    .replace(/\n+$/, "")
    .split("\n")
    .map((l) => l.split("\t").map((c) => (/^\s*(true|yes|on)\s*$/i.test(c) ? 1 : /^\s*(false|no|off)\s*$/i.test(c) ? 0 : c.trim() === "" || !Number.isFinite(+c.replace(",", ".")) ? null : +c.replace(",", "."))));
