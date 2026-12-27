import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { bendOf, pointAdded, pointBent, pointMoved, pointRemoved } from "../src/effect-edit/curves.ts";

const curve = (points, side, own = [0.5, 3]) => ({
  keys: points.map(([x, y]) => ({ x, y, slope_in: own[0], slope_out: own[1] })),
  tangents: points.map(() => [`CURVE_TANGENT_${side}`, `CURVE_TANGENT_${side}`]),
  min: [0, -10],
  max: [1, 10],
});
const HILL = [[0, 0], [0.5, 4], [1, 2]];
const slopes = (c) => c.keys.map((k) => [k.slope_in, k.slope_out]);
/** The game's curve between its points. */
const at = (c, x) => {
  const i = Math.max(1, c.keys.findIndex((k) => k.x >= x));
  const [a, b] = [c.keys[i - 1], c.keys[i]];
  const [dx, dy, m0, m1, t] = [b.x - a.x, b.y - a.y, a.slope_out, b.slope_in, (x - a.x) / (b.x - a.x)];
  return ((((m0 + m1) * dx - 2 * dy) * t + (-m1 - 2 * m0) * dx + 3 * dy) * t + m0 * dx) * t + a.y;
};
const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-9, `${a} is not ${b}`);

test("points get the slopes the game gives them", () => {
  const same = (side) => slopes(pointMoved(curve(HILL, side), 1, {}));
  // The toolkit measured these on the engine.
  assert.deepEqual(same("LINEAR"), [[0, 8], [8, -4], [-4, 0]]);
  assert.deepEqual(same("SPLINE"), [[8, 8], [2, 2], [-4, -4]]);
  assert.deepEqual(same("FREE"), [[0.5, 3], [0.5, 3], [0.5, 3]]);
  assert.deepEqual(same("FLAT"), [[0, 0], [0, 0], [0, 0]]);
});

test("a moved point leaves the others as they bend", () => {
  const c = pointMoved(curve(HILL, "SPLINE"), 1, { y: 12 });
  assert.deepEqual([c.keys.map((k) => k.y), c.tangents[1][0], c.max], [[0, 12, 2], "CURVE_TANGENT_SPLINE", [1, 12]]);
  const later = pointMoved(curve(HILL, "LINEAR"), 0, { x: 0.8 });
  assert.deepEqual([later.keys.map((k) => k.x), later.min[0]], [[0.5, 0.8, 1], 0.5]);
});

test("a new point does not change the shape", () => {
  for (const side of ["LINEAR", "SPLINE", "FREE", "FLAT", "MIRROR", "SINE"]) {
    const c = pointMoved(curve([[0, 0], [0.7, 4], [1, 2]], side), 0, {});
    const more = pointAdded(c);
    assert.equal(more.keys.length, 4);
    near(more.keys[1].x, 0.35);
    // As the game would load it again.
    const again = pointMoved(more, 0, {});
    for (let x = 0; x <= 1; x += 0.05) near(at(again, x), at(c, x));
  }
});

/** The same with the bounds. */
const cut = (c, x) => Math.min(c.max[1], Math.max(c.min[1], at(c, x)));

test("a new point does not show what the game cuts off", () => {
  const c = { ...pointMoved(curve([[0, -1], [0.159, -1], [0.2, 0]], "SPLINE"), 0, {}), min: [0, -1], max: [0.2, 0] };
  const more = pointAdded(c);
  assert.deepEqual([more.min, more.max], [[0, -1], [0.2, 0]]);
  assert.ok(more.keys[1].y < -1);
  for (let x = 0; x <= 0.2; x += 0.01) near(cut(more, x), cut(c, x));
  // A value the creator writes is not cut off.
  assert.equal(pointMoved(more, 1, { y: -2 }).min[1], -2);
});

test("a new point between straight ends keeps the bends beside it", () => {
  const c = curve([[0, 0], [0.1, 3], [0.8, 1], [1, 4]], "SPLINE");
  c.tangents[1][1] = c.tangents[2][0] = "CURVE_TANGENT_LINEAR";
  const before = pointMoved(c, 0, {});
  const after = pointMoved(pointAdded(before), 0, {});
  assert.deepEqual(after.tangents[2], ["CURVE_TANGENT_LINEAR", "CURVE_TANGENT_LINEAR"]);
  for (let x = 0; x <= 1; x += 0.05) near(at(after, x), at(before, x));
});

// The list comes from the game test `curves_of_the_game_are_listed`.
const listed = process.env.GAME_CURVES;
test("a new point changes no curve of the game", { skip: !listed && "needs GAME_CURVES" }, () => {
  const curves = JSON.parse(readFileSync(listed, "utf8")).filter((c) => c.keys.length > 1);
  // The game keeps points 0.0001 apart, so some have no room for one more.
  const room = (c) => c.keys.some((k, i) => i > 0 && k.x - c.keys[i - 1].x > 0.0002);
  const changed = curves.filter(room).filter((stored) => {
    const c = pointMoved(stored, 0, {});
    const more = pointMoved(pointAdded(c), 0, {});
    const [from, to] = [c.keys[0].x, c.keys[c.keys.length - 1].x];
    const xs = Array.from({ length: 201 }, (_, i) => from + ((to - from) * i) / 200);
    const ys = xs.map((x) => cut(c, x));
    const high = Math.max(...ys.map(Math.abs), 1e-6);
    return xs.some((x, i) => Math.abs(cut(more, x) - ys[i]) > high * 1e-6);
  });
  assert.ok(curves.length > 5000);
  assert.ok(curves.filter((c) => !room(c)).length < 5);
  assert.equal(changed.length, 0, JSON.stringify(changed[0]));
});

test("a point can be bent another way and taken out", () => {
  const c = pointBent(curve(HILL, "FREE"), 1, "CURVE_TANGENT_FLAT");
  assert.deepEqual([bendOf(c, 0), bendOf(c, 1), slopes(c)[1]], ["", "CURVE_TANGENT_FLAT", [0, 0]]);
  const less = pointRemoved(c, 2);
  assert.deepEqual([less.keys.length, less.tangents.length, less.max[0]], [2, 2, 0.5]);
  assert.equal(pointAdded({ keys: [], tangents: [], min: [0, 0], max: [1, 1] }).keys.length, 1);
});
