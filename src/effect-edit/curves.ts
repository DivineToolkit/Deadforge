// Changing a curve point by point. The game works the slopes out from what each point is said to be, so that is kept.
import type { Curve, CurveKey } from "./model";

type Sides = [string, string];
/** A point with what it is on its left and on its right. */
type Point = CurveKey & { sides: Sides };

const LINEAR = "CURVE_TANGENT_LINEAR";
const FREE = "CURVE_TANGENT_FREE";
/** What a point can be, in a creator's words. */
export const BENDS: [string, string][] = [
  [LINEAR, "Straight"],
  ["CURVE_TANGENT_SPLINE", "Smooth"],
  ["CURVE_TANGENT_FLAT", "Level"],
];
/** What a point is, or "" for all else. */
export const bendOf = (c: Curve, i: number) => (c.tangents[i]?.[0] === c.tangents[i]?.[1] && BENDS.find(([b]) => b === c.tangents[i]?.[0])?.[0]) || "";

const rise = (a: CurveKey, b: CurveKey) => (b.y - a.y) / (b.x - a.x);

/** The slopes the game gives these points when it loads them. */
function sloped(all: Point[]): Point[] {
  const p = all.map((k) => ({ ...k }));
  for (let i = 1; i < p.length; i++) p[i].x = Math.max(p[i].x, p[i - 1].x + 0.0001);
  return p.map((k, i) => {
    const [before, after] = [p[i - 1], p[i + 1]];
    const [last, next] = [before ? rise(before, k) : 0, after ? rise(k, after) : 0];
    const smooth = before && after ? rise(before, after) : before ? last : next;
    const slope = (side: string, own: number, straight: number, other: CurveKey | undefined, out: boolean): number => {
      switch (side) {
        case LINEAR:
          return straight;
        case "CURVE_TANGENT_SPLINE":
          return smooth;
        case FREE:
          return own;
        case "CURVE_TANGENT_SINE": {
          const per = other ? 1 / Math.abs(other.x - k.x) : 1;
          const up = other ? (out ? other.y - k.y : k.y - other.y) : 0;
          return (out ? (up <= 0 ? 0.0413377 : 1.60305) : up <= 0 ? -1.60305 : -0.0413377) * per;
        }
        default:
          return 0;
      }
    };
    const [left, right] = k.sides;
    const into = slope(left, k.slope_in, last, before, false);
    const out = right === "CURVE_TANGENT_MIRROR" ? into : slope(right, k.slope_out, next, after, true);
    return { ...k, slope_in: left === "CURVE_TANGENT_MIRROR" ? out : into, slope_out: out };
  });
}

const pointsOf = (c: Curve): Point[] => c.keys.map((k, i) => ({ ...k, sides: c.tangents[i] ?? [LINEAR, LINEAR] }));

/** The curve `was` through other points. The game cuts it at its bounds, so they grow only to hold `reach`. */
function through(was: Curve, points: Point[], ...reach: number[]): Curve {
  const p = sloped([...points].sort((a, b) => a.x - b.x));
  const [first, last] = [was.keys[0], was.keys[was.keys.length - 1]];
  // Its length goes with the ends when it was as long as the points reach.
  const from = first && first.x === was.min[0] ? p[0].x : Math.min(was.min[0], p[0].x);
  const to = last && last.x === was.max[0] ? p[p.length - 1].x : Math.max(was.max[0], p[p.length - 1].x);
  return {
    keys: p.map(({ sides: _, ...k }) => k),
    tangents: p.map((k) => k.sides),
    min: [from, Math.min(was.min[1], ...reach)],
    max: [to, Math.max(was.max[1], ...reach)],
  };
}

export const pointMoved = (c: Curve, i: number, to: Partial<Pick<CurveKey, "x" | "y">>) => through(c, pointsOf(c).map((k, n) => (n === i ? { ...k, ...to } : k)), ...(to.y === undefined ? [] : [to.y]));
export const pointRemoved = (c: Curve, i: number) => through(c, pointsOf(c).filter((_, n) => n !== i));
export const pointBent = (c: Curve, i: number, bend: string) => through(c, pointsOf(c).map((k, n) => (n === i ? { ...k, sides: [bend, bend] as Sides } : k)));

/** One point more in the widest gap, on the curve, which keeps its shape. */
export function pointAdded(c: Curve): Curve {
  const p = sloped(pointsOf(c));
  if (p.length < 2) {
    const [one] = p;
    return through(c, [...p, { x: one ? one.x + 1 : 0, y: one?.y ?? 0, slope_in: 0, slope_out: 0, sides: [LINEAR, LINEAR] }]);
  }
  let i = 1;
  for (let k = 2; k < p.length; k++) if (p[k].x - p[k - 1].x > p[i].x - p[i - 1].x) i = k;
  const [a, b] = [p[i - 1], p[i]];
  const [dx, dy, m0, m1] = [b.x - a.x, b.y - a.y, a.slope_out, b.slope_in];
  const middle = { x: a.x + dx / 2, y: (a.y + b.y) / 2 + ((m0 - m1) * dx) / 8 };
  if (a.sides[1] === LINEAR && b.sides[0] === LINEAR) return through(c, [...p, { ...middle, slope_in: 0, slope_out: 0, sides: [LINEAR, LINEAR] }]);
  const slope = (1.5 * dy) / dx - (m0 + m1) / 4;
  // The neighbours would get other slopes beside a new point; these keep theirs.
  const kept = (side: string) => (/_(MIRROR|SPLINE)$/.test(side) ? FREE : side);
  p[i - 1] = { ...a, sides: [kept(a.sides[0]), FREE] };
  p[i] = { ...b, sides: [FREE, kept(b.sides[1])] };
  return through(c, [...p, { ...middle, slope_in: slope, slope_out: slope, sides: [FREE, FREE] }]);
}
