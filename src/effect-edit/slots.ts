// Putting an effect in the place of one that an ability plays: what the sheet says.
import { effectName, type EffectFile } from "../effects/list.ts";
import type { Known } from "../effects/tree.ts";
import { KIND, type Use } from "../effects/uses.ts";
import type { End } from "./copying.ts";

/** Shape of `Slot` in `src-tauri/src/effect_build.rs`: one way an ability plays an effect. */
export type Slot = {
  path: string;
  use: Use;
  /** Code names of other abilities that play the same file. */
  others: string[];
  /** What else in the game's scripts names it: modifiers, creatures and such. */
  elsewhere: string[];
  /** Where the ability data can name another file for this ability alone. */
  alone: { field: string; class: string }[];
  /** What was put there in this mod, by name. */
  now: string | null;
  missing: boolean;
};
/** Shapes of `crates/dl-effect-edit/src/stand_in.rs`. */
export type StandIn = { points: { point: number; is_value: boolean; given: "fits" | "other" | "nothing" }[]; lasts: "alike" | "longer" | "shorter" | "unknown"; /** The end it can be given where it lasts longer. */ end: End | null; /** Why no end could even be tried. */ end_fault?: { said: string } };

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

const some = (names: string[]) => `${names.slice(0, 3).join(", ")}${names.length > 3 ? ` and ${names.length - 3} more` : ""}`;
/** The effects that start the one at `path`, copies in the mod's own folder aside; null while nobody knows. */
export const startersOf = (path: string, known: Map<string, Known> | null) => known && (known.get(path)?.parents ?? []).filter((p) => !isOwn(p));
/** Whether anything but this ability plays it, as far as is known. */
export const isShared = (s: Slot, starters: string[] | null) => s.others.length + s.elsewhere.length + (starters?.length ?? 0) > 0;
/** Who else changes with it, one line each. */
export function othersText(s: Pick<Slot, "others" | "elsewhere">, starters: string[] | null, name: (code: string) => string): string[] {
  const abilities = [...new Set(s.others.map(name))];
  return [
    abilities.length > 0 && `${some(abilities)} ${abilities.length === 1 ? "plays" : "play"} the same file.`,
    s.elsewhere.length > 0 && `Something else in the game also plays it: ${some(s.elsewhere.map((e) => e.replace(/_/g, " ")))}.`,
    starters && starters.length > 0 && `${starters.length === 1 ? "Another effect starts" : "Other effects start"} it: ${some(starters.map(effectName))}.`,
    !starters && "The effects of the game are still being read, so others that start it may be missing here.",
  ].filter((t): t is string => !!t);
}

/** Whether the game tells the old effect to end, as its code reads. */
export const isEnded = (use: Use | null) => use?.ends === "full" || use?.ends === "gone";
/** What the effect gets there. `use`: how the ability plays the old one, null when nobody knows; `end`: the end it is given. */
export function standInText(c: StandIn, use: Use | null, end: End | null = null): { text: string; ok: boolean }[] {
  const out = c.points.map((p) => {
    const what = p.is_value ? "a number or color" : "a place";
    const set = use?.sets.find((s) => s.point === p.point);
    if (p.given === "fits") return { ok: true, text: `Control point ${p.point}: ${set ? `the game sets it to ${set.what}` : "the old effect gets it too"}.` };
    if (p.given === "other") return { ok: false, text: `Control point ${p.point}: yours reads ${what} there, and the old effect ${p.is_value ? "a place" : "numbers"}. That part may look wrong.` };
    return { ok: false, text: `Control point ${p.point}: yours reads ${what} there, and the game most likely sets none. That part may be missing or stand in the wrong place.` };
  });
  if (!out.length) out.push({ ok: true, text: "Yours needs nothing but the place of the effect." });
  if (c.lasts === "longer") {
    if (end) out.push({ ok: true, text: "The old effect ends by itself, and all of yours then ends too, also what would have gone on a little longer." });
    else if (isEnded(use)) out.push({ ok: true, text: "Yours has no end of its own. By the game's code, the ability tells the effect here to end." });
    else out.push({ ok: false, text: `The old effect ends by itself and yours goes on. In the game it may never go away.${c.end ? "" : c.end_fault ? ` ${c.end_fault.said}` : " Nothing safe ends it, so better use another one."}` });
  }
  if (c.lasts === "unknown") {
    if (isEnded(use)) out.push({ ok: true, text: "Yours has no end of its own. By the game's code, the ability tells the effect here to end." });
    else out.push({ ok: false, text: "Yours never ends by itself. The old effect shows nothing here, so whether the ability ends it cannot be told." });
  }
  if (c.lasts === "shorter") out.push({ ok: false, text: "The old effect goes on until the ability is over. Yours ends by itself, maybe before that." });
  return out;
}

export type Start = { from: string; hero: string; ability: string };
/** Where the choice begins: with the hero of the effect, or where it was left, for the same effect or one of no hero. */
export const startAt = (from: string, own: string | undefined, offered: string[], last: Start): Start =>
  own && offered.includes(own) && own !== last.hero && from !== last.from ? { from, hero: own, ability: "" } : { ...last, from };

/** Effects of a hero that nothing we read plays. */
export function unnamedOf(files: EffectFile[], hero: string, named: Set<string>, known: Map<string, Known>): EffectFile[] {
  const alone = (f: EffectFile) => !isOwn(f.path) && f.hero === hero && !named.has(f.path) && known.get(f.path)?.parents.length === 0;
  return files.filter(alone).sort((a, b) => effectName(a.path).localeCompare(effectName(b.path)));
}
