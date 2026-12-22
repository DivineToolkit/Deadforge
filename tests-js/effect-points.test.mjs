import test from "node:test";
import assert from "node:assert/strict";
import { nextPoint, placedPoints, pointRows, pointSource } from "../src/effects/points.ts";

const use = (point, start, more = {}) => ({ point, is_place: true, is_value: false, classes: [], start, from: "guess", attach: null, ...more });

test("points stand where the file or the hand put them", () => {
  const uses = { stand: use(0, [0, 0, 2]), points: [use(1, [80, 0, 0]), use(4, [80, 60, 0])] };
  assert.deepEqual(placedPoints({}), [], "the simulation knows where they begin");
  const hand = { 4: [1, 2, 3], 9: [0, 0, 5] };
  assert.deepEqual(placedPoints(hand), [{ point: 4, at: [1, 2, 3] }, { point: 9, at: [0, 0, 5] }]);
  assert.deepEqual(pointRows(uses, hand).map((r) => [r.point, r.at, r.byHand]), [[0, [0, 0, 2], false], [1, [80, 0, 0], false], [4, [1, 2, 3], true], [9, [0, 0, 5], true]]);
  assert.equal(nextPoint(uses, { 2: [0, 0, 0] }), 3);
});

test("each point says who put it there", () => {
  const of = (u, hand = {}) => pointSource(pointRows({ stand: use(0, [0, 0, 0]), points: [u] }, hand)[1]);
  assert.equal(of(use(1, [0, 0, 0], { from: "file" })), "From the effect file.");
  assert.match(of(use(1, [0, 0, 0], { from: "file", attach: "follows the eyes of the hero" })), /^From the effect file\. In the game it follows the eyes of the hero; there is no hero here/);
  assert.match(of(use(1, [0, 0, 0], { from: "child" })), /system it starts/);
  assert.match(of(use(1, [0, 0, 0])), /guess/);
  assert.equal(of(use(1, [0, 0, 0]), { 1: [1, 1, 1] }), "Your placement.");
  assert.match(pointSource(pointRows({ stand: use(0, [0, 0, 0]), points: [] }, {})[0]), /where the ability happens/);
});
