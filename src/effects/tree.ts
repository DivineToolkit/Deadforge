// The tree of an effect's systems, and what the page works out from it and from the index of all effects.
import { className } from "./classes.ts";
import type { Child, Counts } from "./info";
import type { Look } from "./look";
import { grouped } from "../lib/numbers.ts";

/** `alike`: every part as in the game. `fully`: every part is there, some only about right. */
export type Plays = "alike" | "fully" | "partly" | "nothing";
export type Node = Child & { counts: Counts & { before_end: number; after_end: number }; draws: string[]; look: Look; plays: Plays; children: Node[] };
/** `classes`, `uses`, `children` and `alike` are places in the lists of `EffectIndex`. `alike`: the first file that holds
 *  the same. The names its look uses are in `uses`. */
export type IndexRow = { path: string; classes: number[]; children: number[]; plays: Plays; look: Look; uses: number[]; alike: number };
export type EffectIndex = { classes: string[]; uses: string[]; files: IndexRow[] };
export type Ability = { code: string; name: string | null; heroes: string[]; effects: string[] };

/** The systems from the effect down to `place`; it ends early where the tree does. */
export function wayTo(root: Node, place: number[]): Node[] {
  const way = [root];
  for (const i of place) {
    const next = way[way.length - 1].children[i];
    if (!next) break;
    way.push(next);
  }
  return way;
}

export type Row = { node: Node; place: number[] };
/** Every system, each after the one that starts it. */
export function rowsOf(root: Node, place: number[] = []): Row[] {
  return [{ node: root, place }, ...root.children.flatMap((c, i) => rowsOf(c, [...place, i]))];
}

/** Whether the file draws nothing itself and starts others. */
export const onlyStarts = (n: Node) => n.draws.every((c) => /Sound|Shake|DeferredLight/.test(c)) && n.children.some((c) => !leftOut(n, [n.children.indexOf(c)]));

/** Why a system does not play with the others, or null when it does. */
export function leftOut(root: Node, place: number[]): string | null {
  let atEnd = false;
  for (const n of wayTo(root, place).slice(1)) {
    if (!n.found) return "not in the game";
    if (n.disabled) return "turned off in the file";
    if (n.end_cap && atEnd) return "waits for the end of one that starts at the end, so the game never starts it";
    atEnd ||= n.end_cap;
  }
  return null;
}

/** The effects from which the game starts one, the likeliest first: those that an ability names, then those that nothing starts. */
export function homesOf(path: string, known: Map<string, Known>, named: Set<string>): string[] {
  const [seen, homes] = [new Set([path]), [] as string[]];
  for (let below = [path]; below.length; ) {
    const above = [...new Set(below.flatMap((p) => known.get(p)?.parents ?? []))].filter((p) => !seen.has(p));
    above.forEach((p) => seen.add(p));
    homes.push(...above.filter((p) => named.has(p) || !known.get(p)?.parents.length));
    below = above;
  }
  return [...homes.filter((p) => named.has(p)), ...homes.filter((p) => !named.has(p))];
}

/** An emitter of an open effect, with what starts it there. */
export function takenAt(root: Node, place: number[]): { path: string; ways: string[][] } {
  const [path, ...way] = wayTo(root, place).map((n) => n.path).reverse();
  return { path, ways: way.length ? [way] : [] };
}

/** More are not asked for the length of a beam. */
const MOST_WAYS = 40;
/** The ways up from files that hold the same emitter, each from what starts it to the top. Every effect above is on one;
 *  those of the first file come first, and of each file those from an effect that an ability names. */
export function waysUp(paths: string[], known: Map<string, Known> | null, named: Set<string>): string[][] {
  const of = (path: string) => {
    const below = new Map<string, string | null>([[path, null]]);
    // A map also goes over what is added meanwhile.
    for (const [p] of below) for (const above of known?.get(p)?.parents ?? []) if (!below.has(above)) below.set(above, p);
    const inner = new Set(below.values());
    const tops = [...below.keys()].filter((p) => p !== path && (named.has(p) || !inner.has(p)));
    return [...tops.filter((p) => named.has(p)), ...tops.filter((p) => !named.has(p))].map((top) => {
      const way: string[] = [];
      for (let p: string | null | undefined = top; p && p !== path; p = below.get(p)) way.unshift(p);
      return way;
    });
  };
  return paths.flatMap(of).slice(0, MOST_WAYS);
}

/** Where the effect at `root` plays `path` before it is told to end; null when it does not. */
export function placeIn(root: Node, path: string): number[] | null {
  const plays = ({ node, place }: Row) => node.path === path && place.length > 0 && !leftOut(root, place) && !wayTo(root, place).some((n) => n.end_cap);
  return rowsOf(root).find(plays)?.place ?? null;
}

/** How a system draws. */
export type Kind = "sprites" | "ropes" | "trails" | "models" | "starts";
export const KINDS: Record<Kind, string> = {
  sprites: "Only sprites",
  ropes: "Has ropes",
  trails: "Has trails",
  models: "Has models",
  starts: "Only starts others",
};
export function isKind(classes: string[], kind: Kind): boolean {
  const draws = classes.filter((c) => c.startsWith("C_OP_Render"));
  if (kind === "starts") return !draws.length;
  if (kind === "sprites") return draws.length > 0 && draws.every((c) => c === "C_OP_RenderSprites");
  return draws.includes({ ropes: "C_OP_RenderRopes", trails: "C_OP_RenderTrails", models: "C_OP_RenderModels" }[kind]);
}

/** " 4,200 of 18,022", or nothing before the first word. */
export const readText = (read: [number, number] | null) => (read ? ` ${grouped(read[0])} of ${grouped(read[1])}` : "");

/** `alike`: the first file that holds the same. */
export type Known = { classes: string[]; plays: Plays; parents: string[]; look: Look; alike: string; /** Itself, or the first below it that draws. */ shows?: string };
/** What the index says about each effect, by path. */
export function readIndex(index: EffectIndex): Map<string, Known> {
  const known = new Map<string, Known>(index.files.map((f) => [f.path, { classes: f.classes.map((c) => index.classes[c]), plays: f.plays, parents: [], look: { ...f.look, uses: f.uses.map((u) => index.uses[u]) }, alike: index.files[f.alike].path }]));
  for (const f of index.files)
    for (const c of new Set(f.children)) {
      const child = index.files[c];
      if (child && child !== f) known.get(child.path)!.parents.push(f.path);
    }
  const seen = new Map<number, string | undefined>();
  const shows = (i: number): string | undefined => {
    const f = index.files[i];
    if (!f || seen.has(i)) return seen.get(i);
    seen.set(i, undefined);
    if (f.look.kinds.some((k) => k !== "lights" && k !== "look")) seen.set(i, f.path);
    else for (const c of f.children) if (!seen.get(i)) seen.set(i, shows(c));
    return seen.get(i);
  };
  index.files.forEach((f, i) => (known.get(f.path)!.shows = shows(i)));
  return known;
}

/** Whether a word of a search names one of the classes: whole, or the start of its full name. */
export const namesClass = (word: string, classes: string[]) => classes.some((c) => (word.startsWith("c_") ? c.toLowerCase().includes(word) : className(c).toLowerCase() === word));
