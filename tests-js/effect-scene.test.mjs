import test from "node:test";
import assert from "node:assert/strict";
import * as THREE from "three";
import { PARAMS, RECORD_BYTES, RECORD_FLOATS } from "../src/effects/packet.ts";
import { LIGHTS, SpriteLayer, Uploads } from "../src/effects/scene.ts";

const picture = (sheet = null, half = false) => ({ half, sheet, mips: [{ width: 1, height: 1, data: half ? new Uint16Array(4) : new Uint8Array(4) }] });
const use = (texture, over = {}) => ({ texture, kind: 0, channels: 1, blend_mode: 0, scatter: false, clamp: false, ...over });
const renderer = (over = {}) => ({
  index: 0, system: 0, blend: "alpha", orientation: 0, sorted: true, gamma_colors: false, animation_rate: 1, animate_in_fps: false, blend_frames: false, fade_dot: [1, 2],
  textures: [use(0)], ...over,
});
const uniforms = (layer) => layer.mesh.material.uniforms;

test("a texture is uploaded once for all that draw with it", () => {
  const up = new Uploads([picture({ sequences: 1, data: new Float32Array(256 * 16) }), picture(null, true), null]);
  const [a, b] = [new SpriteLayer(renderer(), up), new SpriteLayer(renderer({ textures: [use(0), use(1), use(2)] }), up)].map(uniforms);
  assert.ok(a.map0.value && a.map0.value === b.map0.value && a.sheet0.value === b.sheet0.value);
  assert.equal(b.map2.value, null, "one that did not arrive");
  assert.equal(up.all.size, 3);
  // Its colours are read otherwise, and past its edge it goes on otherwise.
  const c = uniforms(new SpriteLayer(renderer({ blend: "mod2x", textures: [use(0), use(0, { clamp: true }), use(1)] }), up));
  assert.deepEqual([a.map0.value.colorSpace, c.map0.value.colorSpace], [THREE.SRGBColorSpace, THREE.NoColorSpace]);
  assert.deepEqual([c.map0.value.wrapS, c.map1.value.wrapS], [THREE.RepeatWrapping, THREE.ClampToEdgeWrapping]);
  assert.equal(c.map2.value, b.map1.value, "a half float holds linear light either way");
  let gone = 0;
  up.all.forEach((t) => t.addEventListener("dispose", () => gone++));
  const many = up.all.size;
  up.dispose();
  assert.deepEqual([gone, up.all.size], [many, 0]);
});

const batch = (count, textures, params = {}) => {
  const floats = new Float32Array(count * RECORD_FLOATS);
  const all = Object.fromEntries(PARAMS.map((p) => [p, 0]));
  return { renderer: 0, params: { ...all, ...params }, textures: new Float32Array(textures), count, floats, bytes: new Uint8Array(floats.buffer) };
};

test("a batch's values arrive as the file has them", () => {
  const layer = new SpriteLayer(renderer(), new Uploads([picture()]));
  layer.show(batch(0, [0.5, 2, 0, 0.25, 0.75, 90, 1.5, 3], { selfIllum: 4, minSize: 1, endFade: 2, alphaToOne: 1 }));
  const u = uniforms(layer);
  assert.deepEqual([u.amount0, u.turn0, u.zoom0, u.distort0, u.selfIllum].map((x) => x.value), [0.5, 90, 1.5, 3, 4]);
  assert.deepEqual(u.place0.value.toArray(), [2, 1, 0.25, 0.75], "no texture is shrunk to nothing");
  assert.deepEqual([u.sizes.value.toArray(), u.alphaWindow.value.toArray()], [[1, 0, 0, 2], [0, 1]]);
});

test("far sprites are drawn first, each with its own colour", () => {
  const layer = new SpriteLayer(renderer(), new Uploads([picture()]));
  const b = batch(70, Array(8).fill(0));
  for (let i = 0; i < 70; i++) {
    b.floats[i * RECORD_FLOATS + 9] = i;
    b.bytes[i * RECORD_BYTES + 32] = i;
  }
  layer.show(b);
  const v = new THREE.Vector3();
  layer.place(new THREE.Matrix4(), v, v, v);
  const g = layer.mesh.geometry;
  assert.equal(g.instanceCount, 70, "more than it had room for");
  for (const i of [0, 30, 69]) assert.deepEqual([g.attributes.origin.getX(i), g.attributes.color.array[i * 4]], [69 - i, 69 - i]);
  layer.show(null);
  assert.equal(g.instanceCount, 0);
});

test("the light of the map is dim, and white on demand", () => {
  const layer = new SpriteLayer(renderer(), new Uploads([picture()]));
  const light = () => uniforms(layer).light.value.toArray();
  assert.deepEqual(light(), LIGHTS.map);
  assert.ok(Math.max(...LIGHTS.map) < 1.5 && LIGHTS.map[2] > LIGHTS.map[0], "bluish");
  layer.lit("white");
  assert.deepEqual(light(), [1, 1, 1]);
});
