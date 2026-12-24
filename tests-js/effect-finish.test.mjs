// The last steps of a picture, run on numbers: each picture here has one colour everywhere.
import test from "node:test";
import assert from "node:assert/strict";
import { Finish } from "../src/effects/finish.ts";
import { beforeCurve, BLOOM_WEIGHTS, OUTPUT_FRAGMENT } from "../src/effects/shaders.ts";
import { run } from "./glsl.mjs";

const flat = (v) => () => [v, v, v, 1];
const byte = (frame, bloom = 0, exposure = 1) => Math.round(run(OUTPUT_FRAGMENT, { map: flat(frame), bloom: flat(bloom), exposure, uv: [0, 0] }).shown[0] * 255);

const linear = (v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);

test("the curve gives the bytes measured in the game", () => {
  // Greys of a control point, 0.05 apart up to 0.75, then 0.8, 0.9 and 1.
  const seen = [0, 12, 26, 40, 58, 78, 97, 118, 138, 156, 173, 186, 198, 208, 216, 223, 228, 237, 242];
  const greys = seen.map((_, i) => (i < 16 ? i / 20 : [0.8, 0.9, 1][i - 16]));
  const off = greys.map((v, i) => byte(linear(v)) - seen[i]);
  assert.ok(off.every((d) => Math.abs(d) <= 1), `${off}`);
  assert.ok(Math.hypot(...off) / Math.sqrt(off.length) < 0.7, `${off}`);
  for (const [bright, seen] of [[1.5, 249], [2, 252], [3, 255], [9, 255], [Infinity, 255]]) assert.ok(Math.abs(byte(bright) - seen) <= 1, `${bright} gives ${byte(bright)}`);
  assert.equal(byte(0.05, 0, 2), byte(0.1), "the brightness slider works before the curve");
});

test("a backdrop is seen in the colour it was given", () => {
  for (const b of [0, 10, 0x6e, 0xe6]) assert.equal(byte(beforeCurve(linear(b / 255))), b);
});

/** Plays the passes; what is drawn into a target is what its texture gives later. */
function shown(frame, glow) {
  const f = new Finish();
  f.setSize(640, 360);
  const holds = new Map([[f.frame.texture, [frame, frame, frame, 1]], [f.glow.texture, [glow, glow, glow, 1]]]);
  let [to, out, bloom] = [null, null, null];
  f.show({
    setRenderTarget: (t) => (to = t),
    render: ({ material }) => {
      const value = (v) => (v?.isTexture ? (assert.notEqual(v, to?.texture, "reads what it draws into"), assert.ok(holds.has(v)), () => holds.get(v)) : (v?.toArray?.() ?? v));
      const uniforms = Object.fromEntries(Object.entries(material.uniforms).map(([k, u]) => [k, value(u.value)]));
      const r = run(material.fragmentShader, { ...uniforms, uv: [0.5, 0.5] }).shown;
      if (to) holds.set(to.texture, r);
      else [out, bloom] = [r, holds.get(material.uniforms.bloom.value)];
    },
  });
  return { out: out[0], bloom: bloom[0] };
}

test("only what is brighter than white glows, and what is drawn for the glow alone", () => {
  const all = BLOOM_WEIGHTS.reduce((a, b) => a + b);
  const near = (a, b) => assert.ok(Math.abs(a - b) < 1e-3, `${a} is not ${b}`);
  near(shown(0.9, 0).bloom, 0);
  near(shown(3, 0).bloom, 3 * all);
  near(shown(0, 0.02).bloom, 0.02 * all);
  assert.ok(shown(0, 0.02).out > 0.05, "it is seen");
  assert.ok(Number.isFinite(shown(Infinity, 0).bloom), "too bright for the picture's numbers");
});
