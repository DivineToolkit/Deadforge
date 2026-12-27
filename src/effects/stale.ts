// Which pictures of effects an edit makes old.
import type { Known } from "./tree";

/** Files the edits hold, each with a number of what is in it. */
export type Edited = Record<string, number>;

export const changedFiles = (before: Edited, now: Edited): string[] => [...new Set([...Object.keys(before), ...Object.keys(now)])].filter((p) => before[p] !== now[p]);

/** The effects that look different after `changed` files did, with all that start them; null when it can be any. */
export function touched(changed: Iterable<string>, known: Map<string, Pick<Known, "parents">> | null): Set<string> | null {
  const all = new Set(changed);
  // A picture may use a texture, material or model by many ways.
  if (!known || [...all].some((p) => /\.(vtex|vmat|vmdl|vmesh|vsnap)_c$/.test(p))) return null;
  // Sounds, clips and scripts are in no picture.
  const out = new Set([...all].filter((p) => p.endsWith(".vpcf_c")));
  for (const p of out) known.get(p)?.parents.forEach((up) => out.add(up));
  return out;
}

/** Which of these, the oldest first, go so that `most` stay; none that is in use. */
export function overLimit(all: string[], most: number, inUse: (key: string) => boolean): string[] {
  const over = all.length - most;
  return over > 0 ? all.filter((k) => !inUse(k)).slice(0, over) : [];
}
