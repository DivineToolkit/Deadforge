// Control points the creator places in the game's stead.
import type { Placed } from "./api";
import type { Playable, PointUse, Vec3 } from "./info";

/** Places set by hand, by control point. */
export type Hand = Record<number, Vec3>;
/** The engine has this many. */
export const POINTS = 64;

const ADDED: Omit<PointUse, "point"> = { is_place: true, is_value: false, classes: [], start: [0, 0, 0], from: "guess", attach: null, follows: false };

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
export function pointSource(r: PointRow): string {
  const follows = r.attach ? ` In the game it ${r.attach}; there is no hero here, so it stands as if the hero were at the origin.` : "";
  if (r.byHand) return `Your placement.${follows}`;
  if (r.point === 0) return `The game puts this where the ability happens.${follows}`;
  if (r.from === "file") return `From the effect file.${follows}`;
  return r.from === "child" ? "From the file of a system it starts, which the game does not follow. An ability sets this." : "A guess of this preview: the file does not say. An ability sets this.";
}

export const nextPoint = (uses: Pointed, hand: Hand): number | null => {
  const taken = new Set(pointRows(uses, hand).map((r) => r.point));
  for (let i = 1; i < POINTS; i++) if (!taken.has(i)) return i;
  return null;
};
