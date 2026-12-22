import test from "node:test";
import assert from "node:assert/strict";
import { nextPoint, placedPoints, pointRows } from "../src/effects/points.ts";

const use = (point, start) => ({ point, is_place: true, is_value: false, classes: [], start, from_file: false });

test("points stand where the file or the hand put them", () => {
  const uses = [use(1, [80, 0, 0]), use(4, [80, 60, 0])];
  assert.deepEqual(placedPoints(uses, {}), [{ point: 1, at: [80, 0, 0] }, { point: 4, at: [80, 60, 0] }], "the effect's own place is left alone");
  const hand = { 4: [1, 2, 3], 9: [0, 0, 5] };
  assert.deepEqual(pointRows(uses, hand).map((r) => [r.point, r.at, r.byHand]), [[0, [0, 0, 0], false], [1, [80, 0, 0], false], [4, [1, 2, 3], true], [9, [0, 0, 5], true]]);
  assert.deepEqual(placedPoints(uses, { 0: [0, 0, 9] })[0], { point: 0, at: [0, 0, 9] });
  assert.equal(nextPoint(uses, { 2: [0, 0, 0] }), 3);
});
