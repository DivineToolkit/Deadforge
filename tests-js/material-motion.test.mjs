import { test } from "node:test";
import assert from "node:assert/strict";
import { Matrix3, Vector3 } from "three";
import { moves, place, valueAt } from "../src/components/materialMotion.ts";

const near = (a, b, by = 1e-6) => assert.ok(Math.abs(a - b) < by, `${a}, not ${b}`);

test("a number stays, a formula follows the clock", () => {
  assert.equal(valueAt(3, 7), 3);
  // 4 + 2 sin(10 t)
  const code = [4, 2, "time", 10, "*", "sin", "*", "+"];
  near(valueAt(code, 0.3), 4 + 2 * Math.sin(3));
  // Registers, and the game's own remap of -1..1 to 7..10.
  const remap = [7, "store0", 10, "store1", 2, "time", "*", "sin", -1, 1, "load0", "load1", "RemapVal"];
  near(valueAt(remap, 1), 7 + (Math.sin(2) + 1) / 2 * 3);
  near(valueAt([50, 0, 10, "clamp"], 0), 10);
  near(valueAt([1, 3, 0.25, "lerp"], 0), 1.5);
  near(valueAt([-2.25, "frac"], 0), 0.75);
  // Of a pair the page gets a formula for each number.
  near(valueAt([0.4, -0.2, "first", "time", "*", "frac"], 3), 0.2);
  near(valueAt([0.4, -0.2, "second", "time", "*", "frac"], 3), 0.4);
  // A range without width is a step.
  const step = v => valueAt([v, 1, 1, 7, 10, "RemapVal"], 0);
  assert.deepEqual([step(0.5), step(1), step(2)], [7, 10, 10]);
});

test("a texture scrolls by the clock, in steps when the material says so", () => {
  const at = (flow, time, u = 0, v = 0) => new Vector3(u, v, 1).applyMatrix3(place(flow, time, new Matrix3()));
  const plain = at({ speed: [0.5, -0.25] }, 3);
  near(plain.x, 0.5);
  near(plain.y, 0.25);
  // Every half second: 1.2 rounds to 1, 1.3 to 1.5.
  near(at({ speed: [0.5, 0], every: 0.5 }, 1.2).x, 0.5);
  near(at({ speed: [0.5, 0], every: 0.5 }, 1.3).x, 0.75);
  // Halves go to the even step: 2.5 to 2, 3.5 to 4.
  near(at({ speed: [0.5, 0], every: 0.5 }, 1.25).x, 0.5);
  near(at({ speed: [0.3, 0], every: 0.5 }, 1.75).x, 0.6);
});

test("a texture turns and grows around its middle, after the scroll", () => {
  const at = (flow, time, u, v) => new Vector3(u, v, 1).applyMatrix3(place(flow, time, new Matrix3()));
  const middle = at({ scale: [2, 3], angle: 30 }, 0, 0.5, 0.5);
  near(middle.x, 0.5);
  near(middle.y, 0.5);
  const quarter = at({ angle: 90 }, 0, 1, 0.5);
  near(quarter.x, 0.5);
  near(quarter.y, 1);
  // The scroll is scaled with the rest.
  near(at({ scale: [2, 1], speed: [0.1, 0], shift: [0.3, 0] }, 1, 0.5, 0.5).x, 0.5 + 0.2 + 0.3);
  // As the game: whole rounds go off before the scale, so another than a whole one jumps.
  near(at({ scale: [1.5, 1], speed: [1.25, 0] }, 1, 0.5, 0.5).x, 0.5 + 1.5 * 0.25);
});

test("an offset that follows the clock stops where the engine holds it", () => {
  const at = time => new Vector3(0, 0, 1).applyMatrix3(place({ shift: [["time", -0.03, "*", -1, 1, "clamp"], 0.25] }, time, new Matrix3()));
  near(at(10).x, -0.3);
  near(at(10).y, 0.25);
  near(at(100).x, -1);
});

test("a scale follows its formula, down to nothing", () => {
  const flow = { scale: [["time", 0, 8, "clamp"], 1] };
  const at = time => place(flow, time, new Matrix3()).elements;
  assert.ok([0, 2, 100].every(t => at(t).every(Number.isFinite)));
  near(at(0)[0], 0);
  near(at(2)[0], 2);
  near(at(100)[0], 8);
  assert.equal(moves(flow), true);
});

test("only a scroll or a formula needs frames", () => {
  assert.equal(moves({ scale: [2, 2] }), false);
  assert.equal(moves({ speed: [1, 0] }), true);
  assert.equal(moves({ angle: ["time", 50, "*"] }), true);
  assert.equal(moves({ shift: [0.5, 0] }), false);
  assert.equal(moves({ shift: [["time", -1, 1, "clamp"], 0] }), true);
  assert.equal(moves(undefined), false);
});
