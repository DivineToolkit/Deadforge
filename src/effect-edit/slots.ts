// Putting an effect in the place of one that an ability plays: what the sheet says.
import { effectName, type EffectFile } from "../effects/list.ts";
import type { Known } from "../effects/tree.ts";
import { KIND, type Use } from "../effects/uses.ts";

/** Shape of `Slot` in `src-tauri/src/effect_build.rs`: one way an ability plays an effect. */
export type Slot = {
  path: string;
  use: Use;
  /** Code names of other abilities that play the same file. */
  others: string[];
  /** Where the ability data can name another file for this ability alone. */
  alone: { field: string; class: string }[];
  /** What was put there in this mod, by name. */
  now: string | null;
  missing: boolean;
};
/** Shapes of `crates/dl-effect-edit/src/stand_in.rs`. */
export type StandIn = { points: { point: number; is_value: boolean; given: "fits" | "other" | "nothing" }[]; lasts: "alike" | "longer" | "shorter" };

/** Effects a creator began from nothing. */
export const isMade = (path: string) => /^particles\/deadforge\/[^/]+\/made\//.test(path);
const isOwn = (path: string) => path.startsWith("particles/deadforge/");

/** "Hit" from "m_strHitParticle" */
const fieldWords = (field: string) =>
  field
    .replace(/^m_(str|sz)?/, "")
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/_/g, " ")
    .toLowerCase();

/** When it plays, and the field where two would read the same. */
export function slotNames(slots: Slot[]): string[] {
  const kind = slots.map((s) => KIND[s.use.kind]);
  return kind.map((k, i) => (kind.indexOf(k) === kind.lastIndexOf(k) && slots[i].use.kind !== "other" ? k : `${k} (${fieldWords(slots[i].use.field)})`));
}

/** Who else changes with it. */
export function othersText(others: string[], name: (code: string) => string): string | null {
  if (!others.length) return null;
  const names = [...new Set(others.map(name))];
  return `${names.slice(0, 3).join(", ")}${names.length > 3 ? ` and ${names.length - 3} more` : ""} ${names.length === 1 ? "plays" : "play"} the same file.`;
}

/** What the effect gets there. `use`: how the ability plays the old one; null when nobody knows. */
export function standInText(c: StandIn, use: Use | null): { text: string; ok: boolean }[] {
  const out = c.points.map((p) => {
    const what = p.is_value ? "a number or colour" : "a place";
    const set = use?.sets.find((s) => s.point === p.point);
    if (p.given === "fits") return { ok: true, text: `Control point ${p.point}: ${set ? `the game sets it to ${set.what}` : "the old effect gets it too"}.` };
    if (p.given === "other") return { ok: false, text: `Control point ${p.point}: yours reads ${what} there, and the old effect ${p.is_value ? "a place" : "numbers"}. That part may look wrong.` };
    return { ok: false, text: `Control point ${p.point}: yours reads ${what} there, and the game most likely sets none. That part may be missing or stand in the wrong place.` };
  });
  if (!out.length) out.push({ ok: true, text: "Yours needs nothing but the place of the effect." });
  if (c.lasts === "longer") {
    const ends = use?.ends === "full" || use?.ends === "gone";
    out.push(ends ? { ok: true, text: "Yours has no end of its own. The game ends it with the ability." } : { ok: false, text: "The old effect ends by itself and yours goes on. In the game it may never go away: give each stream in it a duration." });
  }
  if (c.lasts === "shorter") out.push({ ok: false, text: "The old effect goes on until the ability is over. Yours ends by itself, maybe before that." });
  return out;
}

/** Effects of a hero that nothing we read plays. */
export function unnamedOf(files: EffectFile[], hero: string, named: Set<string>, known: Map<string, Known>): EffectFile[] {
  const alone = (f: EffectFile) => !isOwn(f.path) && f.hero === hero && !named.has(f.path) && known.get(f.path)?.parents.length === 0;
  return files.filter(alone).sort((a, b) => effectName(a.path).localeCompare(effectName(b.path)));
}
