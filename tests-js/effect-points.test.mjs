import test from "node:test";
import assert from "node:assert/strict";
import { nextPoint, placedPoints, pointRows, pointSource } from "../src/effects/points.ts";

const use = (point, start, more = {}) => ({ point, is_place: true, is_value: false, classes: [], start, from: "open", filed: null, code: null, hint: null, attach: null, ...more });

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
  assert.match(pointSource(pointRows({ stand: use(0, [0, 0, 0]), points: [use(1, [0, 0, 0], { from: "file", attach: "follows the eyes of the hero" })] }, {})[1], true), /; here the hero stays in one place\.$/);
  assert.equal(of(use(1, [0, 0, 0], { from: "child" })), "The game sets this; value unknown.");
  assert.equal(of(use(1, [0, 0, 0])), "The game sets this; value unknown.");
  assert.match(pointSource(pointRows({ stand: use(0, [0, 0, 0]), points: [use(1, [0, 0, 0])] }, {})[1], false, true), /^Nothing was found that sets this/);
  assert.match(of(use(1, [0, 0, 0], { from: "code", code: { what: "", sure: true, known: true } })), /^Nothing in the game's code sets this, so it stays at 0/);
  assert.match(of(use(1, [0, 0, 0], { from: "code", attach: "follows \"hand\" on the hero", code: { what: "\"hand\" on who has it", sure: true, known: true } })), /In the game it follows "hand"/);
  const code = (sure) => ({ from: "code", filed: [350, 5, 1], code: { what: "the radius", sure, known: true } });
  assert.equal(of(use(1, [276, 3, 1], code(true))), "The game sets this: the radius. The file has 350, 5, 1, which counts for nothing in the game.");
  assert.equal(of(use(1, [276, 3, 1], code(false))), "Worked out, not read from the game, so it can be wrong: the radius. The file has 350, 5, 1.");
  assert.match(of(use(1, [0, 0, 0], { from: "file", code: { what: "the end of the beam", sure: true, known: false } })), /sets this over the file: the end of the beam\. Here it stands where the file has it/);
  assert.match(of(use(1, [90, 0, 0], { from: "code", code: { what: "its radii", sure: true, known: false } })), /its radii\. Not all of its numbers are known here/);
  assert.match(of(use(1, [0, 0, 0], { from: "code", code: { what: "", sure: false, known: true } })), /^No code was found that sets this, so it stays at 0/);
  const chosen = of(use(1, [196.85, 0, 0], { from: "code", code: { what: "where the other one stands", sure: false, known: true, chosen: true } }));
  assert.equal(chosen, "This changes in play, and here you see one case of it: where the other one stands. Move it to see others.");
  assert.equal(of(use(1, [0, 0, 0]), { 1: [1, 1, 1] }), "Your placement.");
  assert.match(pointSource(pointRows({ stand: use(0, [0, 0, 0]), points: [] }, {})[0]), /where the ability happens/);
});
