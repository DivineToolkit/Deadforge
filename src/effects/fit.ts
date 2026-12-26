// How far the view has to stand back to show places that were set by hand.
import type { PointUse, Vec3 } from "./info";

/** Places seen from a control point. */
export type Fit = { at: Vec3[]; point: number };

/** Half the height of the view is not quite half its distance; the rest is room for the sprites. */
const ROOM = 3;
export function farthest({ at, point }: Fit, points: Pick<PointUse, "point" | "start">[]): number {
  const from = points.find((p) => p.point === point)?.start ?? [0, 0, 0];
  // The point may be turned, so only how far they are counts.
  return ROOM * (Math.hypot(...from) + Math.max(0, ...at.map((p) => Math.hypot(...p))));
}
