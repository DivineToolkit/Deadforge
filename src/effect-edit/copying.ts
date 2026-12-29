// Taking an emitter from another effect: what the sheet says before it is copied.
import { fieldName, plainName } from "../effects/classes.ts";
import { effectName } from "../effects/list.ts";
import { useName } from "../effects/look.ts";

/** Shapes of `crates/dl-effect-edit/src/copy.rs`. */
export type Fix = { fix: "same" } | { fix: "renumber"; to: number } | { fix: "fixed"; value: [number, number, number] };
export type PointFix = Fix & { point: number };
export type CopyNeed = {
  point: number;
  /** Read for numbers, such as a radius or a colour, not as a place. */
  is_value: boolean;
  is_color: boolean;
  /** Which of its three numbers are read. */
  reads: [boolean, boolean, boolean];
  /** What the game's code sets it to, as a rule. */
  code: string | null;
  /** The classes that read it, each with the field that does. */
  by: [string, string][];
  /** Whether the new effect sets the point, reads it itself, or neither. */
  host: "set" | "given" | null;
  /** The new effect has the point, for something of another kind. */
  clash: boolean;
  /** The emitter above it sets the point where it comes from. */
  was_set: boolean;
  /** Points of the new effect it can take. */
  others: number[];
  fixed: [number, number, number] | null;
  /** `fixed` is what its files say, not a guess. */
  filed: boolean;
  /** The other ends of a beam that has one here, 0 for the place of the effect. */
  ends: number[];
  /** Particles fly from one of them to the other. */
  flies: boolean;
  best: Fix;
};
/** `fade`: what lives plays out; `clear` and `cut`: it goes at once. Shape of `crates/dl-effect-edit/src/ending.rs`. */
export type End = { seconds: number; way: "fade" | "clear" | "cut" };
export type CopyPlan = { files: string[]; uses: string[]; /** Those of them that are nowhere. */ gone: string[]; delay: number; end_cap: boolean; /** When the effect it goes into is over by itself; null when it goes on until it is told to end or shows nothing by itself. */ host_ends: number | null; /** It shows something here, which tells whether it ends. */ host_known: boolean; /** It goes on long after that. */ lasts: boolean; /** When the copy is over by itself, after its own start; null when it `lasts`. */ ends: number | null; /** The end it can be given. */ end: End | null; /** Why no end could even be tried. */ end_fault?: { said: string }; needs: CopyNeed[]; reads_parent: boolean; on_model: boolean; draws_nothing: boolean; /** Some of it is from a mod's file, not the game's. */ of_mod: boolean };

/** What a point is to the emitter. */
export function needText(n: CopyNeed): string {
  const what = n.is_color ? "a color" : n.is_value ? "a number" : "a place";
  // A number says little without the setting it is for.
  const by = [...new Set(n.by.map(([c, f]) => (n.is_value && !n.is_color ? `${fieldName(f.split(".").pop()!)}” of “${plainName(c)}` : plainName(c))))];
  return `${what}${by.length ? `, for ${by.slice(0, 2).map((b) => `“${b}”`).join(" and ")}${by.length > 2 ? ` and ${by.length - 2} more` : ""}` : ""}`;
}

type Vec3 = [number, number, number];
/** Inches between the ends of a beam that cannot be seen as one, as in `copy.rs`. */
const SHORT = 20;

/** Where a point of the copy will be as seen from the effect, or null when only the game knows. */
export function placeOf(point: number, fixes: Record<number, Fix>): Vec3 | null {
  const f = fixes[point];
  if (point === 0 || (f?.fix === "renumber" && f.to === 0)) return [0, 0, 0];
  return f?.fix === "fixed" ? f.value : null;
}

/** The end that is so near that nothing of the beam is seen; null when one is far enough or not known. */
function tooNear(n: CopyNeed, here: Vec3, fixes: Record<number, Fix>): { point: number; far: number } | null {
  let nearest: { point: number; far: number } | null = null;
  for (const point of n.ends) {
    const there = placeOf(point, fixes);
    const far = there ? Math.hypot(...there.map((v, i) => v - here[i])) : Infinity;
    if (far >= SHORT) return null;
    if (!nearest || far < nearest.far) nearest = { point, far };
  }
  return nearest;
}

/** What will happen with it; `into` is the new effect's name, `fixes` what all points get. */
export function fixText(n: CopyNeed, fix: Fix, into: string, fixes: Record<number, Fix> = {}): { text: string; ok: boolean } {
  if (fix.fix === "fixed") {
    const still = !n.filed && !!n.fixed && fix.value.every((v, i) => v === n.fixed![i]);
    if (n.is_value) {
      if (still && !n.is_color) return { ok: false, text: "These numbers are a guess, as its files say none. If the copy shows nothing, try others." };
      return { ok: true, text: "The copy always uses these numbers." };
    }
    const near = tooNear(n, fix.value, fixes);
    if (near) {
      const other = near.point === 0 ? "the place of the effect" : `control point ${near.point}`;
      const where = near.far === 0 ? `This is the same place as ${other}` : `This is only ${Number(near.far.toFixed(1))} inches from ${other}`;
      const few = near.far === 0 ? "no" : "almost no";
      const so = n.flies ? `the particles that fly between them have ${few} way to go` : `the beam or chain between them has ${few} length`;
      return { ok: false, text: `${where}, so ${so} and may not show. Set one of them farther away.` };
    }
    return { ok: true, text: "Forward, left and up from the effect, in inches. It moves and turns with the effect." };
  }
  if (fix.fix === "renumber") return { ok: true, text: fix.to === 0 ? `It follows the place of “${into}”.` : `It follows control point ${fix.to} of “${into}”.` };
  if (n.host === "set") return { ok: true, text: `“${into}” sets this point.` };
  if (n.host === "given") return { ok: true, text: `“${into}” uses this point as well, so it has one in the game.` };
  if (n.clash) return { ok: false, text: `“${into}” has ${n.is_value ? "something else than numbers" : "something of another kind"} at this point, so the copy may look wrong or not show.` };
  const was = n.was_set ? "Where it comes from, the emitter above it sets this point." : n.code ? `The game often sets it to ${n.code}.` : "An ability's code sets it where it comes from.";
  return { ok: false, text: `Nothing in “${into}” sets this point. ${was} In the game the copy may be missing or in the wrong place.` };
}

/** The choices for a point, the likely ones first. */
export function choicesOf(n: CopyNeed): { id: string; label: string; fix: Fix }[] {
  return [
    { id: "same", label: `Control point ${n.point}, as it is`, fix: { fix: "same" } },
    ...(n.fixed ? [{ id: "fixed", label: n.is_color ? "Always this color" : n.is_value ? "Always these numbers" : "A fixed place", fix: { fix: "fixed", value: n.fixed } as Fix }] : []),
    ...n.others.map((to) => ({ id: `to ${to}`, label: to === 0 ? "The place of the effect" : `Control point ${to} instead`, fix: { fix: "renumber", to } as Fix })),
  ];
}
export const idOf = (f: Fix) => (f.fix === "renumber" ? `to ${f.to}` : f.fix);

/** "3 emitters, each with a file of its own. It goes on using beam 01 and 4 more of the game." */
export function comesText({ files, uses }: Pick<CopyPlan, "files" | "uses">): string {
  const one = files.length === 1 ? "This emitter, with a file of its own." : `This emitter and ${files.length - 1} it starts, each with a file of its own.`;
  if (!uses.length) return one;
  const names = [...new Set(uses.map(useName))];
  return `${one} It keeps its textures and models: ${names.slice(0, 3).join(", ")}${names.length > 3 ? ` and ${names.length - 3} more` : ""}.`;
}

/** Seconds a copy may go on after its effect before the sheet says so. */
const LATE = 2;
/** Of a copy that ends by itself, but well after the effect it goes into. */
export function lateText(p: Pick<CopyPlan, "ends" | "host_ends" | "delay">, atEnd: boolean, into: string): string | null {
  if (p.ends === null || (!atEnd && p.host_ends === null)) return null;
  const late = atEnd ? p.ends : p.delay + p.ends - p.host_ends!;
  return late > LATE ? `It ends by itself, about ${Math.round(late)} s after “${into}” is over. Until then it still shows or plays in the game.` : null;
}

/** Of a copy without an end where none is proposed. */
export function goesOnText(p: Pick<CopyPlan, "lasts" | "host_ends" | "host_known" | "end_fault">, atEnd: boolean, into: string): string | null {
  if (!p.lasts || staysOn(p, atEnd)) return null;
  if (p.end_fault) return `${p.end_fault.said} Whether it ends by itself cannot be told.`;
  return p.host_known ? `This emitter never ends by itself, and neither does “${into}”. Both stay until the game ends them.` : `This emitter never ends by itself. “${into}” shows nothing here yet, so nobody can tell whether something ends it.`;
}

/** What else to know before it is copied. */
export function remarksOf(p: CopyPlan, into: string): string[] {
  return [
    p.gone.length > 0 && `Neither the game nor your mod has ${[...new Set(p.gone.map(useName))].join(", ")}. What draws with ${p.gone.length === 1 ? "it" : "them"} will not look right until your mod has ${p.gone.length === 1 ? "that file" : "those files"}.`,
    p.delay > 0 && `It starts ${Number(p.delay.toFixed(2))} s after “${into}”, as it did.`,
    p.reads_parent && `It works with the particles of the emitter that starts it. Under “${into}” it takes those, so it can look different or not show at all.`,
    p.on_model && "It asks for bones or hitboxes of a hero's model. On another hero they may have other names.",
    p.of_mod && "It comes from a mod, not from the game. If someone else made that mod, ask them before you share the copy.",
    p.draws_nothing && "It draws nothing itself. It only steers others.",
  ].filter((t): t is string => !!t);
}

/** Who else shows the copy, when the emitter it goes under plays elsewhere too. */
export function alsoIn(others: string[], into: string): string | null {
  if (!others.length) return null;
  const names = others.map(effectName);
  return `“${into}” also plays in ${names.slice(0, 3).join(", ")}${names.length > 3 ? ` and ${names.length - 3} more` : ""}. The copy shows there as well.`;
}

/** Whether the copy would stay when the effect is over. Nothing tells one that starts with the end to stop. */
export const staysOn = (p: Pick<CopyPlan, "lasts" | "host_ends">, atEnd: boolean) => p.lasts && (p.host_ends !== null || atEnd);
/** What becomes of a copy that would stay; `end` is the one it gets. */
export function endText(p: Pick<CopyPlan, "end" | "end_fault">, end: End | null, into: string): { text: string; ok: boolean } {
  if (!p.end && p.end_fault) return { ok: false, text: `${p.end_fault.said} In the game it may stay after “${into}” is over.` };
  if (!p.end) return { ok: false, text: `This emitter never ends, and nothing safe ends it. In the game it stays after “${into}” is over. Better take another one.` };
  if (!end) return { ok: false, text: `Without an end the copy stays in the game after “${into}” is over.` };
  return { ok: true, text: end.way === "fade" ? "Then all of the copy stops giving particles, also what would have stopped by itself later. Those there play out." : "Its particles have no end of their own, so then they all go at once, also what would have ended by itself later." };
}
