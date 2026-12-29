// Control points the creator places in the game's stead.
import type { Placed } from "./api";
import { digits } from "./settings.ts";
import type { Playable, PointUse, Vec3 } from "./info";

/** Places set by hand, by control point. */
export type Hand = Record<number, Vec3>;
/** The engine has this many. */
export const POINTS = 64;

const ADDED: Omit<PointUse, "point"> = { is_place: true, is_value: false, classes: [], start: [0, 0, 0], from: "open", filed: null, code: null, hint: null, attach: null, follows: false };

type Pointed = Pick<Playable, "points" | "stand">;
export type PointRow = PointUse & { at: Vec3; byHand: boolean };
/** The effect's own place, the points it reads, and those only added by hand. */
export function pointRows({ stand, points }: Pointed, hand: Hand): PointRow[] {
  const known = [stand, ...points];
  const added = Object.keys(hand).map(Number).filter((n) => !known.some((u) => u.point === n));
  return [...known, ...added.map((point) => ({ ...ADDED, point }))].sort((a, b) => a.point - b.point).map((u) => ({ ...u, at: hand[u.point] ?? u.start, byHand: u.point in hand }));
}

/** What the simulation is told; it knows where the others begin. */
export const placedPoints = (hand: Hand): Placed[] => Object.entries(hand).map(([point, at]) => ({ point: Number(point), at }));

/** Where a point is and who says so. */
export function pointSource(r: PointRow, hero = false, unstarted = false): string {
  const here = hero ? "here the hero stays in one place" : "there is no hero here, so it stands as if the hero were at the origin";
  const follows = r.attach ? ` In the game it ${r.attach}; ${here}.` : "";
  if (r.byHand) return `Your placement.${follows}`;
  if (r.point === 0 && r.from !== "code") return `The game puts this where the ability happens.${follows}`;
  if (r.from === "file") return r.code ? `The game's code sets this over the file: ${r.code.what}. Here it stands where the file has it.` : `From the effect file.${follows}`;
  if (r.from === "code") {
    if (r.code && !r.code.what) return `${r.code.sure ? "Nothing in the game's code sets this" : "No code was found that sets this"}, so it stays at 0. You can still move it here.`;
    const file = r.filed ? ` The file has ${r.filed.map(digits).join(", ")}${r.code?.sure || r.code?.chosen ? ", which counts for nothing in the game" : ""}.` : "";
    if (r.code?.chosen) return `This changes in play, and here you see one case of it: ${r.code.what}. Move it to see others.${r.code.known ? "" : " Not all of its numbers are known here."}${file}${follows}`;
    return `${r.code?.sure ? "The game sets this" : "Worked out, not read from the game, so it can be wrong"}: ${r.code?.what}.${r.code?.known ? "" : " Not all of its numbers are known here."}${file}${follows}`;
  }
  if (unstarted && !r.code) return "Nothing was found that sets this, so it stays at 0.";
  return `The game sets this; value unknown.${r.code ? ` It is ${r.code.what}.` : ""}`;
}

export const nextPoint = (uses: Pointed, hand: Hand): number | null => {
  const taken = new Set(pointRows(uses, hand).map((r) => r.point));
  for (let i = 1; i < POINTS; i++) if (!taken.has(i)) return i;
  return null;
};
