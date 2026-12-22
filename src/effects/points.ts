// Control points the creator places in the game's stead.
import type { Placed } from "./api";
import type { PointUse, Vec3 } from "./info";

/** Places set by hand, by control point. */
export type Hand = Record<number, Vec3>;
/** The engine has this many. */
export const POINTS = 64;

const STAND: PointUse = { point: 0, is_place: true, is_value: false, classes: [], start: [0, 0, 0], from_file: false };

export type PointRow = PointUse & { at: Vec3; byHand: boolean };
/** The effect's own place, the points it reads, and those only added by hand. */
export function pointRows(uses: PointUse[], hand: Hand): PointRow[] {
  const known = [...(uses.some((u) => u.point === 0) ? [] : [STAND]), ...uses];
  const added = Object.keys(hand).map(Number).filter((n) => !known.some((u) => u.point === n));
  return [...known, ...added.map((point) => ({ ...STAND, point }))].sort((a, b) => a.point - b.point).map((u) => ({ ...u, at: hand[u.point] ?? u.start, byHand: u.point in hand }));
}

/** What the simulation is told: every point that is not where the effect stands. */
export const placedPoints = (uses: PointUse[], hand: Hand): Placed[] => pointRows(uses, hand).filter((r) => r.point !== 0 || r.byHand).map(({ point, at }) => ({ point, at }));

export const nextPoint = (uses: PointUse[], hand: Hand): number | null => {
  const taken = new Set(pointRows(uses, hand).map((r) => r.point));
  for (let i = 1; i < POINTS; i++) if (!taken.has(i)) return i;
  return null;
};
