// Taking an emitter from another effect: what the sheet says before it is copied.
import { fieldName, plainName } from "../effects/classes.ts";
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
  /** The emitter above it sets the point where it comes from. */
  was_set: boolean;
  /** Points of the new effect it can take. */
  others: number[];
  fixed: [number, number, number] | null;
  best: Fix;
};
export type CopyPlan = { files: string[]; uses: string[]; delay: number; end_cap: boolean; needs: CopyNeed[]; reads_parent: boolean; on_model: boolean; draws_nothing: boolean };

/** What a point is to the emitter. */
export function needText(n: CopyNeed): string {
  const what = n.is_color ? "a colour" : n.is_value ? "a number" : "a place";
  // A number says little without the setting it is for.
  const by = [...new Set(n.by.map(([c, f]) => (n.is_value && !n.is_color ? `${fieldName(f.split(".").pop()!)}” of “${plainName(c)}` : plainName(c))))];
  return `${what}${by.length ? `, for ${by.slice(0, 2).map((b) => `“${b}”`).join(" and ")}${by.length > 2 ? ` and ${by.length - 2} more` : ""}` : ""}`;
}

/** What will happen with it; `into` is the new effect's name. */
export function fixText(n: CopyNeed, fix: Fix, into: string): { text: string; ok: boolean } {
  if (fix.fix === "fixed") return { ok: true, text: n.is_value ? "The copy always uses these numbers." : "Forward, left and up from the effect, in inches. It moves and turns with the effect." };
  if (fix.fix === "renumber") return { ok: true, text: fix.to === 0 ? `It follows the place of “${into}”.` : `It follows control point ${fix.to} of “${into}”.` };
  if (n.host === "set") return { ok: true, text: `“${into}” sets this point.` };
  if (n.host === "given") return { ok: true, text: `“${into}” uses this point as well, so it has one in the game.` };
  const was = n.was_set ? "Where it comes from, the emitter above it sets this point." : n.code ? `The game often sets it to ${n.code}.` : "An ability's code sets it where it comes from.";
  return { ok: false, text: `Nothing in “${into}” sets this point. ${was} In the game the copy may be missing or in the wrong place.` };
}

/** The choices for a point, the likely ones first. */
export function choicesOf(n: CopyNeed): { id: string; label: string; fix: Fix }[] {
  return [
    { id: "same", label: `Control point ${n.point}, as it is`, fix: { fix: "same" } },
    ...(n.fixed ? [{ id: "fixed", label: n.is_color ? "Always this colour" : n.is_value ? "Always these numbers" : "A fixed place", fix: { fix: "fixed", value: n.fixed } as Fix }] : []),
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

/** What else to know before it is copied. */
export function remarksOf(p: CopyPlan, into: string): string[] {
  return [
    p.delay > 0 && `It starts ${Number(p.delay.toFixed(2))} s after “${into}”, as it did.`,
    p.end_cap && `It starts only when “${into}” ends, as it did.`,
    p.reads_parent && `It works with the particles of the emitter that starts it. Under “${into}” it takes those, so it can look different.`,
    p.on_model && "It asks for bones or hitboxes of a hero's model. On another hero they may have other names.",
    p.draws_nothing && "It draws nothing itself. It only steers others.",
  ].filter((t): t is string => !!t);
}
