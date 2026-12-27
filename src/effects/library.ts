// Every emitter of the game and the mod, to find one to take.
import { effectName, type EffectFile } from "./list.ts";
import { DRAWN_AS, useName, type DrawnAs, type Look } from "./look.ts";
import type { Known } from "./tree.ts";

/** One look. Files that hold the same are one entry. */
export type Emitter = {
  path: string;
  /** All files that hold it, `path` first. */
  files: string[];
  mod: boolean;
  /** Who uses it, by the names players know. */
  heroes: string[];
  /** The effects that start it. */
  parents: string[];
  /** Those that start `path` itself. */
  starters: string[];
  look: Look;
  /** What a search looks in. */
  text: string;
};

export type Wanted = {
  search: string;
  hero: string;
  drawn: DrawnAs | "";
  starts: "" | "burst" | "stream";
  glows: boolean;
  /** Needs no control point but the effect's own place. */
  anywhere: boolean;
  /** Those that draw nothing themselves too. */
  helpers: boolean;
};
export const ANY: Wanted = { search: "", hero: "", drawn: "", starts: "", glows: false, anywhere: true, helpers: false };

/** The mod's own first, then in the order of the files. */
export function emitters(files: EffectFile[], known: Map<string, Known>): Emitter[] {
  const heroOf = new Map(files.map((f) => [f.path, f.hero]));
  const same = new Map<string, EffectFile[]>();
  for (const f of files) {
    const k = known.get(f.path);
    if (!k) continue;
    const all = same.get(k.alike);
    if (all) all.push(f);
    else same.set(k.alike, [f]);
  }
  return [...same.values()].map((all) => {
    const [first] = all;
    const parents = [...new Set(all.flatMap((f) => known.get(f.path)!.parents))];
    const heroes = [...new Set([...all.map((f) => f.hero), ...parents.map((p) => heroOf.get(p))].filter((h): h is string => !!h))];
    const look = known.get(first.path)!.look;
    const text = [...all.map((f) => f.path), ...heroes, ...parents.map(effectName), ...look.uses.map(useName), ...look.kinds.map((k) => DRAWN_AS[k])].join(" ").toLowerCase();
    return { path: first.path, files: all.map((f) => f.path), mod: first.mod, heroes, parents, starters: known.get(first.path)!.parents, look, text };
  });
}

export function findEmitters(all: Emitter[], w: Wanted): Emitter[] {
  const words = w.search.toLowerCase().replace(/\\/g, "/").split(/\s+/).filter(Boolean);
  return all.filter(({ look, heroes, text }) => {
    if (!look.kinds.length && !w.helpers) return false;
    if ((w.drawn && !look.kinds.includes(w.drawn)) || (w.starts && !look[w.starts]) || (w.glows && !look.glows)) return false;
    if ((w.anywhere && look.points.length) || (w.hero && !heroes.includes(w.hero))) return false;
    return words.every((x) => text.includes(x));
  });
}

/** How many tiles stand beside each other, and which are on screen. */
export function shownTiles(count: number, width: number, tile: [number, number], top: number, height: number): { across: number; from: number; to: number; rows: number } {
  const across = Math.max(1, Math.floor(width / tile[0]));
  const rows = Math.ceil(count / across);
  const from = Math.max(0, Math.floor(top / tile[1]) - 1);
  const to = Math.min(rows, Math.ceil((top + height) / tile[1]) + 1);
  return { across, rows, from: Math.min(from * across, count), to: Math.min(to * across, count) };
}
