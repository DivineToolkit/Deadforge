import test from "node:test";
import assert from "node:assert/strict";
import { fieldName, NAMED, plainName, plainWhat } from "../src/effects/classes.ts";
import { cssGradient, curvePath, lineOf, measured, textureIndex } from "../src/effects/settings.ts";

test("a plain line is short and has no full stop", () => {
  for (const c of NAMED) assert.ok(plainWhat(c).length < 80 && !/\.$/.test(plainWhat(c)), c);
  assert.equal(plainName("C_OP_NobodyKnows"), "NobodyKnows");
});

test("a field's name loses its prefix", () => {
  const all = { m_flRadiusMin: "Radius min", m_nControlPointNumber: "Control point number", m_bNormalizedInput: "Normalized input", m_LocalVelocity: "Local velocity", m_flUVScale: "UV scale", m_vecCP1Pos: "Control point 1 pos", m_nOutputCP: "Output control point", m_nCPEndPnt: "Control point end point", m_nCPPnt: "Control point", m_bUseRandomCPs: "Use random control points", m_nCPSnapshot: "Snapshot at control point", m_x: "X" };
  for (const [field, name] of Object.entries(all)) assert.equal(fieldName(field), name);
  assert.equal(fieldName("m_nOutputField"), "Sets");
});

test("values are read out with what they are measured in", () => {
  const random = { kind: "random", min: [0.1], max: [0.2] };
  assert.equal(lineOf(random, "seconds"), "0.1 to 0.2 s, random");
  assert.equal(lineOf(random, "life"), "10 to 20% of its life, random");
  assert.equal(lineOf({ kind: "number", value: 0.75 }, "life"), "75% of its life");
  assert.equal(lineOf({ kind: "number", value: 1000 }, "life"), "1000 times its life");
  assert.equal(lineOf({ kind: "number", value: 90 }, "degrees"), "90°");
  assert.equal(lineOf({ kind: "number", value: 120 }, "spin"), "120, turns 754° a second");
  assert.equal(lineOf({ kind: "vector", value: [0, 0, -9] }, "pull"), "0, 0, -9 in/s²");
  assert.equal(measured([[1], [2]]), "1 to 2");
  assert.equal(lineOf({ kind: "number", value: 0.1 + 0.2 }), "0.3");
  assert.equal(lineOf({ kind: "input", from: "control point 1, x", map: "times 2", curve: null }), "control point 1, x, times 2");
  assert.equal(lineOf({ kind: "point", point: 3, what: "place of" }), "place of control point 3");
  assert.equal(lineOf({ kind: "input", from: "noise", map: null, curve: [] }), null, "a curve is drawn");
});

test("a curve follows the slopes of its keys", () => {
  const straight = curvePath([[0, 2, 0, 1], [3, 5, 1, 0]], 30, 30);
  assert.deepEqual(straight, { path: "M0 30C10 20 20 10 30 0", x: [0, 3], y: [2, 5] });
  assert.equal(curvePath([[0, 1, 0, 0], [1, 1, 0, 0]], 30, 30).path, "M0 15C10 15 20 15 30 15", "flat");
  assert.equal(curvePath([[0.5, 1, 0, 0]], 30, 30).path, "M0 15L30 15");
  assert.equal(curvePath([], 30, 30).path, "");
  // The engine cuts it at its bounds, at its points and between them.
  const high = curvePath([[0, 0, 0, 0], [1, 4, 0, 0]], 16, 32, [0, 2]);
  assert.deepEqual([high.y, high.path.endsWith("L16 0"), high.path.includes("L8 0")], [[0, 2], true, true]);
  const hump = curvePath([[0, 1, 0, 9], [1, 1, -9, 0]], 16, 32, [0, 1]);
  assert.ok(hump.path.startsWith("M0 16L1 16L2 16"), hump.path);
  assert.equal(curvePath([[0, 2, 0, 1], [3, 5, 1, 0]], 30, 30, [0, 9]).path, straight.path, "within them it stays as it is");
});

test("gradients and textures", () => {
  assert.equal(cssGradient([[0, [255, 0, 0, 255]], [0.5, [0, 0, 0, 0]]]), "linear-gradient(to right, rgb(255 0 0 / 1) 0%, rgb(0 0 0 / 0) 50%)");
  assert.equal(textureIndex("Materials\\A.vtex", [{ name: "b.vtex_c" }, { name: "materials/a.vtex_c" }]), 1);
});
