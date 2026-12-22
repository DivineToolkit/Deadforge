import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fieldName, isNamed, NAMED, plainName, plainWhat } from "../src/effects/classes.ts";
import { cssGradient, curvePath, lineOf, textureIndex, unitOf } from "../src/effects/settings.ts";

test("every class the simulation runs has a plain name", () => {
  const rust = readFileSync(new URL("../crates/dl-effect/src/points.rs", import.meta.url), "utf8");
  const runs = [...new Set(rust.split("#[cfg(test)]")[0].match(/"C_(?:OP|INIT)_\w+"/g))].map((c) => c.slice(1, -1));
  assert.ok(runs.length >= 38, String(runs.length));
  assert.deepEqual(runs.filter((c) => !isNamed(c)), []);
  for (const c of NAMED) assert.ok(plainWhat(c).length < 80 && !/\.$/.test(plainWhat(c)), c);
  assert.equal(plainName("C_OP_NobodyKnows"), "NobodyKnows");
});

test("a field's name loses its prefix", () => {
  const all = { m_flRadiusMin: "Radius min", m_nControlPointNumber: "Control point number", m_bNormalizedInput: "Normalized input", m_LocalVelocity: "Local velocity", m_flUVScale: "UV scale", m_vecCP1Pos: "CP1 pos", m_x: "X" };
  for (const [field, name] of Object.entries(all)) assert.equal(fieldName(field), name);
  assert.equal(fieldName("m_nOutputField"), "Sets");
});

test("values are read out with what they are measured in", () => {
  const random = { kind: "random", min: [0.1], max: [0.2] };
  const lifetime = [{ field: "m_nOutputField", value: { kind: "text", text: "lifetime" } }, { field: "m_InputValue", value: random }];
  assert.equal(lineOf(random, unitOf("m_InputValue", lifetime)), "0.1 to 0.2 s, random");
  assert.equal(unitOf("m_InputValue", lifetime.slice(1)), "in", "the radius is the usual one");
  assert.equal(unitOf("m_InputValue", [{ field: "m_InputValue", value: { kind: "vector", value: [1, 1, 1] } }]), "");
  assert.equal(lineOf({ kind: "number", value: 90 }, "°"), "90°");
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
});

test("gradients and textures", () => {
  assert.equal(cssGradient([[0, [255, 0, 0, 255]], [0.5, [0, 0, 0, 0]]]), "linear-gradient(to right, rgb(255 0 0 / 1) 0%, rgb(0 0 0 / 0) 50%)");
  assert.equal(textureIndex("Materials\\A.vtex", [{ name: "b.vtex_c" }, { name: "materials/a.vtex_c" }]), 1);
});
