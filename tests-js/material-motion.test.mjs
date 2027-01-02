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
  near(valueAt([0.4, -0.2, "float2", "time", "*", "frac"], 3), 0.2);
  near(valueAt([0.4, -0.2, "float2", "time", "*", "frac", "swizzle 85"], 3), 0.4);
  // A range without width is a step.
  const step = v => valueAt([v, 1, 1, 7, 10, "RemapVal"], 0);
  assert.deepEqual([step(0.5), step(1), step(2)], [7, 10, 10]);
});

test("a formula branches, calls and ends", () => {
  const code = ["time", 3, "<", "if 4 6", 1, "go 7", 2, 10, "*"];
  assert.deepEqual([0, 5].map(t => valueAt(code, t)), [10, 20]);
  assert.equal(valueAt(["call 3", 1, "go 6", "time", 2, "return", "+", "+"], 5), 8);
  // One that never ends is left.
  assert.equal(valueAt([1, "go 1"], 0), 0);
});

test("every function of the game's formulas gives what the game's code says", () => {
  const is = (want, ...code) => near(valueAt(code, 0), want, 1e-5);
  is(1, 5, 3, "%", 2, "-", 1, "+");
  is(3, -1, 4, "%");
  is(1, 0, 2, "|"); is(0, 0, 2, "&"); is(1, 0, "!"); is(1, 2, 2, "=="); is(0, 2, 2, "!=");
  is(0, 2, 2, ">"); is(1, 2, 2, ">="); is(0, 2, 2, "<"); is(1, 2, 2, "<=");
  is(1.557408, 1, "tan"); is(2, 1.2, "ceil"); is(1, Math.E, "log"); is(3, 8, "log2"); is(2, 100, "log10"); is(Math.E, 1, "exp"); is(8, 3, "exp2");
  is(3, 9, "sqrt"); is(0.5, 4, "rsqrt"); is(-1, -3, "sign"); is(8, 2, 3, "pow"); is(1, 2, 2, "step"); is(0, 1, 2, "step"); is(0.5, 0, 4, 2, "smoothstep"); is(9, 3, "sqr");
  const v = [1, 2, 3, 4, "float4"];
  is(30, ...v, ...v, "dot4"); is(14, ...v, ...v, "dot3"); is(5, ...v, ...v, "dot2"); is(Math.sqrt(14), ...v, "length"); is(1 / Math.sqrt(14), ...v, "normalize");
  is(4, ...v, "swizzle 255"); is(3, 1, 2, 3, "float3", "swizzle 170"); is(0, 1, 2, 3, "float3", "swizzle 255");
  is(1, 0, "normalize_safe", "swizzle 170"); is(0, 0, "normalize", "swizzle 170");
  is(0.735357, 0.5, "SrgbLinearToGamma"); is(0.214041, 0.5, "SrgbGammaToLinear");
  is(-1, Math.PI / 2, "rotation2d", "swizzle 85"); is(-2, 1, 2, "float2", Math.PI / 2, "rotate2d"); is(0, 0, "sincos"); is(0.5, 1, 3, "float2", "Remap01ScaleOffset");
  is(Math.PI, 180, "radians"); is(180, Math.PI, "degrees"); is(10, 5, 0, 1, 0, 10, "RemapValClamped"); is(50, 5, 0, 1, 0, 10, "RemapVal");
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

test("an offset that follows the clock never stops and stays small", () => {
  // The glow of the sapphire shrine.
  const shift = [["time", -0.1, "*"], ["time", 0.4, "*"]];
  const at = time => new Vector3(0, 0, 1).applyMatrix3(place({ shift }, time, new Matrix3()));
  near(at(2).x, -0.2);
  near(at(2).y, 0.8);
  for (const time of [60, 3600]) {
    const [a, b] = [at(time), at(time + 0.5)];
    near(a.x - b.x, 0.05);
    near(b.y - a.y, 0.2);
    assert.ok([a.x, a.y, b.x, b.y].every(v => Math.abs(v) <= 1));
  }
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
