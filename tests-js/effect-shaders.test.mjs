// The page's own shader text, run on numbers. What is expected is what the game's compiled sprite shader does.
import test from "node:test";
import assert from "node:assert/strict";
import { BLEND, LAMPS, ropeSteps, spriteFragment, spriteVertex, stripVertex } from "../src/effects/shaders.ts";
import { MODEL_VERTEX, modelVertex } from "../src/effects/solids.ts";
import { run } from "./glsl.mjs";

const near = (got, want, why) => got.forEach((v, i) => assert.ok(Math.abs(v - want[i]) < 2e-4, `${why ?? ""} ${got} is not ${want}`));
const ONE = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]];
const linear = (v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);

/** Seen along x from far away, so that y is left and z is up. */
const camera = { clip: ONE, eye: [-1000, 0, 0], forward: [1, 0, 0], up: [0, 0, 1], depthBias: 0 };
const none0 = [0, 0, 0, 0, 0, 0, 0];
const seeds = [4574.431, 5657.411, 1231.6704, 1542.8706, 2969.8618, 1944.3452, 2704.2253, 1.347, 1718.4362, 1271.8901];
/** `look`: `by` of each texture, `kinds`, and the cut. */
const looks = (layers, { by = [], kinds = [], cut = null, crops = true, relief = null, motion = null } = {}) => ({ textures: Array.from({ length: layers }, (_, i) => ({ kind: kinds[i] ?? 0, by: by[i] ?? none0, seeds })), cut, crops, relief, motion });
const vertex = ({ aRandom = 0, age = 0, ...over } = {}, layers = 1, look = {}) => {
  const none = {};
  for (let i = 0; i < layers; i++) Object.assign(none, { [`hasSheet${i}`]: false, [`place${i}`]: [1, 1, 0, 0], [`turn${i}`]: 0, [`scatter${i}`]: false });
  return run(spriteVertex(looks(layers, look)), {
    ...camera, corner: [1, 0], aData: [aRandom, 1.5, age, 2.5], sequence: [0, 0], color: [1, 1, 1, 1], origin: [0, 0, 0], angles: [0, 0, 0], radius: 10, normal: [0, 0, 1],
    sizes: [0, 100, 100, 200], center: [0, 0], fadeDot: [0, 0], orientation: 0, pull: 0, gammaColors: false, sheetFps: false, sheetBlend: false, sheetRate: 1, ...none, ...over,
  });
};
const at = (over) => vertex(over).gl_Position.slice(0, 3);

test("the picture's upper right is on the right and up", () => {
  near(at({}), [0, -10, 10]);
  near(at({ corner: [0, 1] }), [0, 10, -10]);
  near(at({ center: [1, 0] }), [0, -20, 10]);
});

test("a bias moves the depth to the camera, never the place", () => {
  // As far as x says, and as deep as 1 - 1 / x.
  const clip = [[0, 1, 0, 0], [0, 0, 1, 0], [1, 0, 0, -1], [1, 0, 0, 0]];
  const seen = (depthBias) => vertex({ clip, origin: [200, 0, 0], depthBias }).gl_Position;
  near(seen(0), [-10, 10, 199, 200]);
  near(seen(100), [-10, 10, 198, 200], "nearer by 100");
  near(seen(-200), [-10, 10, 199.5, 200], "farther by 200");
});

test("a sprite that moves to the camera is seen larger, not elsewhere", () => {
  const clip = [[0, 1, 0, 0], [0, 0, 1, 0], [1, 0, 0, 0], [1, 0, 0, 0]];
  const seen = (pull) => { const [x, y, , w] = vertex({ clip, eye: [0, 0, 0], origin: [200, 0, 0], pull }).gl_Position; return [x / w, y / w, w]; };
  near(seen(0), [-0.05, 0.05, 200]);
  near(seen(100), [-0.1, 0.1, 100]);
});

test("a roll turns against the clock, a yaw about the way up", () => {
  near(at({ angles: [Math.PI / 2, 0, 0] }), [0, 10, 10]);
  near(at({ corner: [1, 1], angles: [Math.PI / 6, 0, 0] }), [0, -10 * (Math.cos(Math.PI / 6) + 0.5), 10 * (0.5 - Math.cos(Math.PI / 6))]);
  near(at({ angles: [0, Math.PI / 2, 0] }), [10, 0, 10], "the right side goes away");
});

test("each way to face stands on its own axes", () => {
  near(at({ orientation: 2 }), [10, -10, 0], "flat on the ground");
  near(at({ orientation: 3, normal: [1, 0, 0] }), [0, -10, -10], "in the plane of its normal");
  near(at({ orientation: 4, normal: [0, 1, 0] }), [0, 10, -10], "its right is the normal");
});

test("only a colour that the file calls sRGB is made linear", () => {
  const color = [0.5, 0.02, 1, 0.5];
  near(vertex({ color, gammaColors: true }).tint, [linear(0.5), linear(0.02), 1, 0.5]);
  near(vertex({ color, gammaColors: false }).tint, color);
});

test("a sprite fades out near the camera and keeps to its sizes", () => {
  near(vertex({ sizes: [0, 100, 0.005, 0.015] }).tint, [0.5, 0.5, 0.5, 0.5]);
  near(vertex({ sizes: [0, 100, 0.005, 0.008] }).tint, [0, 0, 0, 0]);
  near(at({ sizes: [0.02, 100, 100, 200] }), [0, -20, 20]);
});

test("a texture without a sheet turns by degrees about its middle, then shrinks and moves", () => {
  near(vertex({ turn0: 90 }).uv0, [1, 1, 1, 1]);
  near(vertex({ turn0: 30, corner: [1, 0.5] }).uv0.slice(0, 2), [0.5 + 0.5 * Math.cos(Math.PI / 6), 0.75]);
  near(vertex({ place0: [2, 4, 0.25, 0] }).uv0.slice(0, 2), [1, 0.375]);
  near(vertex({ place0: [1, 1, 0.75, 0], corner: [0.5, 0.5] }).uv0.slice(0, 2), [0.25, 0.5], "an offset past the half begins again");
  near(vertex({ scatter0: true, aRandom: 0.5, corner: [0.5, 0.5] }).uv0.slice(0, 2), [0.5 + (859.218 % 1), 0.5 + (635.945 % 1)]);
});

/** Two sequences; the frame of the first changes at half its round. */
const sheet = Object.assign(
  ([slot, row]) => {
    const [n, k] = [Math.floor(row / 4), row % 4];
    if (k === 0) return [0.25, 0.75, 0, 2];
    if (k === 1) return n ? [0, 0, 1, 1] : [0.25, 0.25, 0.75, 0.75];
    const first = n ? [0.5, 0.5, 1, 1] : slot < 128 ? [0, 0, 0.5, 0.5] : [0.5, 0, 1, 0.5];
    return k === 2 ? first : [0, 0.5, 0.5, 1];
  },
  { size: [256, 8] },
);

test("a sheet shows its frame by age, and its rotation is how fast", () => {
  const on = { hasSheet0: true, sheet0: sheet };
  near(vertex({ ...on }).uv0, [0.5, 0, 0.5, 0.5]);
  near(at({ ...on }), [0, -5, 5], "the quad is as small as what the frame holds");
  near(vertex({ ...on, age: 0.6 }).uv0.slice(0, 2), [1, 0]);
  near(vertex({ ...on, age: 0.3 }).uv0.slice(0, 2), [0.5, 0]);
  near(vertex({ ...on, age: 0.3, turn0: 2 }).uv0.slice(0, 2), [1, 0], "twice as fast: no angle");
  near(vertex({ ...on, age: 0.6, turn0: -2 }).uv0.slice(0, 2), [0.5, 0], "never before its start");
  near(vertex({ ...on, age: 0.6, sheetFps: true }).uv0.slice(0, 2), [0.5, 0], "as many rounds a second as it says");
  near([vertex({ ...on, sheetBlend: true }).mix0, vertex(on).mix0], [0.25, 0]);
  near(vertex({ ...on, sequence: [7, 0] }).uv0.slice(0, 2), [0.5, 0], "past its end the first");
});

test("a sheet's scale and offset are within the frame, and the quad stays whole", () => {
  const v = vertex({ hasSheet0: true, sheet0: sheet, sequence: [1, 0], place0: [2, 1, 0.25, 0] });
  near(v.uv0.slice(0, 2), [0.875, 0.5]);
  near(at({ hasSheet0: true, sheet0: sheet, place0: [2, 1, 0.25, 0] }), [0, -10, 10]);
});

test("a layer without a sheet lies whole on a quad that a frame makes smaller", () => {
  const on = { hasSheet0: true, sheet0: sheet };
  near(vertex(on, 2).uv1, [1, 0, 1, 0]);
  near(vertex(on, 2).gl_Position.slice(0, 3), [0, -5, 5]);
  near(vertex(on, 2, { crops: false }).gl_Position.slice(0, 3), [0, -10, 10], "unless the file forbids it");
});

test("a map of normals lies whole on the quad, or shows the frame of its own sheet", () => {
  const bumped = (over = {}, layers = 1) => vertex({ hasReliefSheet: false, ...over }, layers, { relief: true });
  const all = bumped({ corner: [1, 0], place0: [2, 2, 0, 0] });
  near(all.reliefUv, [1, 0, 1, 0]);
  near([...all.across, ...all.over, ...all.spot], [0, -1, 0, 0, 0, 1, 0, -10, 10]);
  near(bumped({ angles: [Math.PI / 2, 0, 0] }).across, [0, 0, 1], "it turns with the quad");
  near(bumped({ angles: [0, Math.PI / 2, 0] }).across, [1, 0, 0]);
  const own = { hasReliefSheet: true, reliefSheet: sheet };
  near(bumped(own).reliefUv, vertex({ hasSheet0: true, sheet0: sheet }, 1, { crops: false }).uv0, "as a base texture with that sheet");
  near(bumped({ ...own, age: 0.6 }).reliefUv, vertex({ hasSheet0: true, sheet0: sheet, age: 0.6 }, 1, { crops: false }).uv0);
  near(bumped({ ...own, hasSheet0: true, sheet0: sheet, turn0: 2, age: 0.3 }).reliefUv, vertex({ hasSheet0: true, sheet0: sheet, turn0: 2, age: 0.3 }).uv0, "at the base texture's pace");
});

test("a texture of motion lies where the first does, in the frames of its own sheet", () => {
  const on = { hasSheet0: true, sheet0: sheet, age: 0.6, place0: [2, 1, 0.25, 0] };
  const moved = (over = {}) => vertex({ ...on, hasMotionSheet: true, motionSheet: sheet, ...over }, 1, { motion: true });
  const same = moved();
  near(same.motionUv, same.uv0);
  const turned = moved({ turn0: 2, age: 0.3 });
  near(turned.motionUv, turned.uv0, "at the first one's pace");
  near(moved({ hasMotionSheet: false, corner: [1, 0] }).motionUv.slice(0, 2), moved({ hasMotionSheet: false, corner: [1, 0] }).motionUv.slice(2), "whole without a sheet");
  const still = moved({ sheetBlend: false }), blends = moved({ sheetBlend: true });
  near([still.mix0, ...still.motionMix], [0, blends.mix0, -1], "it moves on where frames do not blend");
  assert.ok(blends.mix0 > 0);
  near(vertex({ ...on, hasSheet1: true, sheet1: sheet, hasMotionSheet: false, sheetBlend: true }, 2, { motion: true }).motionMix, [blends.mix0, blends.mix0]);
});

test("a sheet of a texture over the first goes by the second sequence number", () => {
  const on = { hasSheet1: true, sheet1: sheet };
  near(vertex({ ...on, sequence: [0, 1] }, 2).uv1.slice(0, 2), [1, 0.5]);
  near(vertex({ ...on, sequence: [1, 0] }, 2).uv1.slice(0, 2), [0.75, -0.25]);
});

const P = [0.8, 0.5, 0.25, 0.6];
const C = [0.5, 0.25, 0.125, 0.4];
const lum601 = (c) => 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
const lum709 = (c) => 0.2125 * c[0] + 0.7154 * c[1] + 0.0721 * c[2];
const screen = (v) => (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055);
const plain = { texture: 0, kind: 0, channels: 1, blend_mode: 0, scatter: false, clamp: false, by: none0, seeds };
const pixel = (textures, over = {}, blend = "alpha", cut = null, strip = false, area = false) => {
  const each = {};
  textures.forEach((_, i) => Object.assign(each, { [`map${i}`]: () => [P, C][i], [`uv${i}`]: [0.5, 0.5, 0.5, 0.5], [`mix${i}`]: 0, [`amount${i}`]: 1, [`zoom${i}`]: 0, [`distort${i}`]: 0 }));
  // In place of the lamps: how it faces.
  const text = spriteFragment({ textures: textures.map((t) => ({ ...plain, ...t })), blend, blend_frames: false, cut, motion: over.motion, relief: over.relief, refract: over.refract, outline: over.lined, soft_edges: over.soft }, strip, area);
  return run(text.replace(LAMPS, "vec3 lamps(vec3 at, vec3 n) { return n; }"), {
    light: [1, 1, 1], selfIllum: 1, diffuse: 0, overbright: 1, addSelf: 0, desaturation: 0, hsv: [0, 0, 0], blendMode: BLEND[blend], alphaWindow: [0, 1], tint: [1, 1, 1, 1], part: 0, gl_FragCoord: [0, 0, 0.5, 0.5], ...each, ...over,
  });
};
test("what bends shows what is behind it, never its own texture", () => {
  const behind = ([u, v]) => [u, v, 1];
  const look = (solid, over = {}, blend) => pixel([{}], { refract: { solid }, behind, bending: () => [1, 0, 0, 1], bends: 0.1, pixel: [0.01, 0.01], gl_FragCoord: [50, 40, 0, 1], ...over }, blend).shown;
  // P points right and nowhere up or down.
  const x = 0.5 - 2 * (P[0] - 0.5) * P[3] * 0.1;
  near(look(false), [x * P[3], 0.4 * P[3], P[3], P[3]]);
  near(look(false, { tint: [0.5, 1, 1, 0.5] }), [x * 0.15, 0.4 * 0.3, 0.3, 0.3], "its colour and alpha count");
  near(look(false, { tint: [1, 1, 1, 1] }, "add"), [x * P[3], 0.4 * P[3], P[3], 0]);
  near(look(true, { tint: [0.5, 1, 1, 0.1] }), [(0.5 - 0.1 * (0.5 - x)) * (1 - 0.18 * 0.5), 0.4, 1, 1], "one that covers all bends less where it is faint");
  near(look(false, { overbright: 2, addSelf: 1, light: [0, 0, 0] }), [4 * x * P[3], 1.6 * P[3], 4 * P[3], P[3]], "brighter as others are, whatever the light");
  near(look(true, { desaturation: 1 }).slice(0, 3), Array(3).fill(lum709([x, 0.4, 1])));
  const far = { alphaWindow: [0, 0.75], tint: [1, 1, 1, 0.5] };
  near(look(false, far), [x * 0.4, 0.4 * 0.4, 0.4, 0.4], "a window of the alpha does not bend it more");
  near(look(true, { tint: [1, 1, 1, 0.005] }).slice(3), [0.384], "the last of its edge is soft");
  // It bends to the left; the area ends at a place on the way.
  const edge = (at) => look(false, { bending: ([u]) => [u > at ? 1 : 0, 0, 0, 1] })[0] / P[3];
  const back = (steps) => 0.5 + (x - 0.5) * 0.875 ** steps;
  near([edge(0), edge((back(2) + back(3)) / 2), edge(0.4999)], [x, back(3), 0.5], "back until something that bends is seen");
  // Half is what changes nothing, and the texture is moved to it.
  const even = (steps) => (2 * P[3] * 0.1 * steps) / 256;
  const twice = (over, solid = false) => look(solid, over, "mod2x");
  near(twice({ tint: [1, 1, 1, 0.001] }), [0.5, 0.5, 0.5003, 1], "a faint edge leaves the picture as it is");
  near(twice({ overbright: 1.5 }), [1.5 * (x + even(1.5)), 1.5 * (0.4 - even(2.5)), 1.5].map((c) => P[3] * (c - 0.5) + 0.5).map((c) => Math.min(c, 1)).concat(1));
  near(twice({}, true), [x + even(1.5), 0.4 - even(2.5), 1, 1], "one that covers all shows the picture itself");
});

test("between two frames both are moved towards each other", () => {
  // The picture shows its own place; what moves points right and down in the first frame, left in the second.
  const motion = ([u]) => (u < 0.5 ? [0, 1, 0, 0.75] : [1, 0, 1, 0.5]);
  const moves = { map0: ([u, v]) => [u, v, 0, 1], uv0: [0.25, 0.5, 0.75, 0.5], motion, motionUv: [0, 0, 1, 0], motionReach: [0.2, 0.1] };
  const look = (mix0, over = {}, layers = [{}]) => pixel(layers, { ...moves, mix0, motionMix: [mix0, -1], ...over }).shown.slice(0, 2);
  near(look(0), [0.25, 0.5], "the first frame alone lies still");
  near(look(1), [0.75, 0.5]);
  near(look(0.25), [0.75 * (0.25 - 0.2 * 0.25) + 0.25 * (0.75 - 0.2 * 0.75), 0.75 * (0.5 - 0.05 * 0.25) + 0.25 * 0.5]);
  near(look(0.5, { motionReach: [-0.2, 0] }), [0.5 * (0.25 + 0.1) + 0.5 * (0.75 + 0.1), 0.5], "it can go the other way");
  near(look(0, { motionMix: [0.5, -1] }), [0.25 - 0.2 * 0.5, 0.5 - 0.05 * 0.5], "frames that do not blend move all the same");
  // The second alone is seen.
  const second = (motionMix) => look(0, { amount0: 0, map1: moves.map0, uv1: moves.uv0, mix1: 0.5, motionMix }, [{}, {}]);
  near(second([0.25, 0.5]), [0.5 * (0.25 - 0.2 * 0.5) + 0.5 * (0.75 - 0.2 * 0.5), 0.5 * (0.5 - 0.05 * 0.5) + 0.5 * 0.5], "the same way, by its own share");
  near(second([0.25, -1]), [0.5, 0.5], "one without a sheet lies still");
  near(second([-1, 0.5]), [0.5, 0.5], "only with the first");
});

test("what bends marks how near it is, at fewer pixels the clearer it is", () => {
  const mark = (over = {}, blend = "alpha") => pixel([{}], over, blend, null, false, true);
  const half = (near) => { const [v] = mark({ tint: [1, 1, 1, 9], gl_FragCoord: [0, 0, 1 - near, 1] }).shown; return [v, (new Uint32Array(Float32Array.of(v).buffer)[0] / 8192) % 2]; };
  assert.deepEqual([half(0.5), half(0.50097), half(0.50098)], [[0.5 + 2 ** -11, 1], [0.5 + 2 ** -11, 1], [0.5 + 3 * 2 ** -11, 1]], "a half float whose last bit says that it is there");
  const share = (a, blend) => {
    let n = 0;
    for (let i = 0; i < 1024; i++) n += !mark({ tint: [1, 1, 1, a / P[3]], gl_FragCoord: [i % 32, i >> 5, 0.5, 1] }, blend).discarded;
    return n / 1024;
  };
  for (const a of [0.25, 0.5, 0.75]) assert.ok(Math.abs(share(a) - a) < 0.03, `${a}: ${share(a)}`);
  assert.deepEqual([share(1), share(0), share(1, "add")], [1, 0, 0], "one that only adds is nowhere");
});

test("a sprite goes into the scene only behind something that bends", () => {
  const seen = (part, front, blend, over = {}) => !pixel([{}], { part, bending: () => [front, 0, 0, 1], pixel: [0.01, 0.01], ...over }, blend).discarded;
  const parts = (...of) => [0, 1, 2].map((part) => seen(part, ...of));
  assert.deepEqual(parts(1), [true, true, false], "behind it");
  assert.deepEqual(parts(0.5 + 2 ** -11), [true, true, false], "just behind it, or as near where a step begins");
  assert.deepEqual(seen(2, 0.6 + 2 ** -11, "alpha", { gl_FragCoord: [0, 0, 0.4, 1] }), true, "at the same place it lies over it");
  assert.deepEqual(parts(0.4), [true, false, true], "before it");
  assert.deepEqual(parts(0), [true, false, true], "beside it");
  assert.deepEqual(parts(0, "mod2x"), [true, true, true], "what multiplies is always in the scene");
  assert.deepEqual(parts(0, "alpha", { refract: { solid: false }, behind: () => [1, 1, 1], bends: 0 }), [false, false, false], "what bends is drawn only where it left its mark");
});

test("an outline paints a band of the texture's alpha", () => {
  const at = (a, over = {}, blend, cut, area) => {
    const { color, alpha, start0, start1, end0, end1 } = { color: [0.25, 0.5, 1], alpha: 0.5, start0: 0.1, start1: 0.2, end0: 0.4, end1: 0.5, ...over.lined };
    return pixel([{}], { map0: () => [0.8, 0.4, 0.2, a], outline: [...color, alpha], band: [start0, start1, end0, end1], ...over, lined: over.lined !== null }, blend, cut, false, area);
  };
  const lines = [0.05, 0.1, 0.15, 0.2, 0.3, 0.4, 0.45, 0.5, 0.6].map((a) => at(a).line);
  near(lines, [0, 0, 0.5, 1, 1, 1, 0.5, 0, 0]);
  const over = (rgb, a) => [...rgb.map((c) => c * a), a];
  near(at(0.3).shown, over([0.25, 0.5, 1], 0.5), "its own alpha");
  near(at(0.15).shown, over([0.525, 0.45, 0.6], 0.325), "half over the texture");
  near(at(0.7).shown, over([0.8, 0.4, 0.2], 0.7));
  near(at(0.3, { tint: [0, 0, 0, 0.5] }).shown, over([0.25, 0.5, 1], 0.25), "of the particle only its alpha counts");
  near(at(0.3, { overbright: 8, addSelf: 2 }, "add").shown, [3, 6, 12, 0], "as bright as the sprite");
  near(at(0.3, { alphaWindow: [0, 0.8] }).shown, over([0.25, 0.5, 1], 0.625), "the window comes after it");
  near(at(0.3, { desaturation: 1 }).shown, over(Array(3).fill(lum709([0.25, 0.5, 1])), 0.5));
  // A side without a width has no line.
  near([0.2, 0.3, 0.5].map((a) => at(a, { lined: { end0: 0.5 } }).line), [1, 0, 0]);
  near([0.2, 0.3].map((a) => at(a, { lined: { start0: 0.2 } }).line), [0, 1]);
  assert.equal(at(0, { lined: { start0: -0.1, start1: 0 } }).discarded, undefined, "what was clear is seen in it");
  const cut = { by: 0, window: 0, opaque_texture: false, opaque_particle: false };
  assert.equal(at(0.3, { cut: [0, 1], softness: 0 }, "alpha", cut).line, undefined, "none where particles cut the texture");
  const bent = { refract: { solid: false }, behind: () => [1, 1, 1], bending: () => [1, 0, 0, 1], bends: 0, pixel: [0.01, 0.01] };
  near(at(0.3, bent).shown, over([0.25, 0.5, 1], 0.5), "over the bent picture");
  assert.equal(at(0, { lined: { start0: -0.1, start1: 0 }, tint: [1, 1, 1, 9] }, "alpha", null, true).discarded, undefined, "what bends is there with it");
});

test("soft edges make a step of the texture's alpha", () => {
  const at = (a, soft, over = {}) => pixel([{}], { map0: () => [1, 1, 1, a], soft, softEdge: [soft.end, soft.start], ...over }).a;
  const soft = { start: 0.6, end: 0.4 };
  near([0.3, 0.4, 0.45, 0.5, 0.6, 0.9].map((a) => at(a, soft)), [0, 0, 0.15625, 0.5, 1, 1]);
  near([at(0.3, { start: 0.5, end: 0.5 }), at(0.3, { start: 0.4, end: 0.6 })], [0.3, 0.3], "none without a width");
  near([at(0.3, soft, { lined: true, outline: [0, 0, 0, 1], band: [0.2, 0.3, 0.4, 0.5] })], [1], "an outline goes by what the texture has");
});

test("a map of normals turns the light, and nothing is added of the sprite itself", () => {
  const bump = ([u]) => (u ? [1, 0.5, 0.5] : [0.5, 0.5, 1]);
  const look = (over, blend) => pixel([{}], { relief: bump, reliefUv: [0, 0, 0, 0], reliefMix: 0, reliefStrength: 1, eye: [100, 0, 0], spot: [0, 0, 0], across: [0, 1, 0], over: [0, 0, 1], light: [0, 0, 0], diffuse: 1, selfIllum: 0, ...over }, blend);
  const lit = (n) => [...P.slice(0, 3).map((c, i) => c * n[i] * P[3]), P[3]];
  near(look({}).shown, lit([1, 0, 0]), "a flat one faces as the quad");
  near(look({ reliefUv: [1, 0, 1, 0] }).shown, lit([0, 1, 0]));
  near(look({ reliefMix: 0.5, reliefUv: [0, 0, 1, 0], reliefStrength: 2 }).shown, lit([1, 2, 0].map((v) => v / Math.sqrt(5))), "between two frames");
  near(look({ light: [1, 1, 1] }).shown, lit([2, 1, 1]), "what faces the camera has the map's light as it is");
  near(look({ light: [1, 1, 1], over: [1, 0, 0], across: [0, 1, 0], eye: [0, 0, -100] }).shown, lit([1, 1, 0]));
  near(look({ addSelf: 1, selfIllum: 1 }).shown, lit([2, 1, 1]));
  near(look({ addSelf: 1, selfIllum: 1, diffuse: 0 }).shown, lit([1, 1, 1]), "nor of one that nothing lights");
  near(look({ selfIllum: 1, diffuse: 0 }, "mod2x").shown, P, "its own colour as it is where it multiplies");
  near(look({ selfIllum: 1, light: [1, 1, 1] }, "mod2x").shown, [1, 1, 0.5, P[3]], "and lit, up to white");
});

/** The colour of all textures together. */
const mixed = (textures, over) => pixel(textures, over).p;

test("a texture's channels go over the colour so far", () => {
  const [l, [r, g, b, a], [pr, pg, pb, pa]] = [lum601(C), C, P];
  const over = (channels, blend_mode = 2) => mixed([{}, { channels, blend_mode }]);
  const lerp = (t) => [pr + (r - pr) * t, pg + (g - pg) * t, pb + (b - pb) * t, pa];
  const want = [
    [r, g, b, pa], C, [pr, pg, pb, a], [r, g, b, pa * a], lerp(a), lerp(l), [r, g, b, l], [pr, pg, pb, l], [pr, pg, pb, l * pa],
    [r, r, r, pa], [g, g, g, pa], [b, b, b, pa], [r, r, r, r], [g, g, g, g], [b, b, b, b],
  ];
  want.forEach((w, channels) => near(over(channels), w, `channels ${channels}:`));
});

test("a texture that is taken away takes only the channels it has", () => {
  const less = (c) => P.map((v, i) => Math.max(0, v - c[i]));
  const over = (channels) => mixed([{}, { channels, blend_mode: 4 }]);
  const [r, g, b, a] = C;
  const want = { 0: [r, g, b, 0], 1: C, 2: [0, 0, 0, a], 7: [0, 0, 0, lum601(C)], 9: [r, 0, 0, 0], 10: [0, g, 0, 0], 11: [0, 0, b, 0], 12: [r, 0, 0, r], 13: [0, g, 0, g], 14: [0, 0, b, b] };
  for (const [channels, c] of Object.entries(want)) near(over(Number(channels)), less(c), `channels ${channels}:`);
});

test("the base texture's channels go over white", () => {
  const l = lum601(P);
  const want = { 0: [0.8, 0.5, 0.25, 1], 1: P, 2: [1, 1, 1, 0.6], 3: P, 4: [0.88, 0.7, 0.55, 1], 7: [1, 1, 1, l], 8: [1, 1, 1, l], 10: [0.5, 0.5, 0.5, 1], 12: [0.8, 0.8, 0.8, 0.8] };
  for (const [channels, c] of Object.entries(want)) near(mixed([{ channels: Number(channels) }]), c, `channels ${channels}:`);
});

test("every way to lay a texture over the others", () => {
  const over = (blend_mode, amount1 = 1) => mixed([{}, { blend_mode }], { amount1 });
  const of = (f) => P.map((p, i) => Math.min(1, Math.max(0, f(p, C[i]))));
  near(over(0), of((p, c) => p * c));
  near(over(1), of((p, c) => 2 * p * c));
  near(over(2), C);
  near(over(3), of((p, c) => p + c));
  near(over(4), of((p, c) => p - c));
  near(over(5), of((p, c) => (p + c) / 2));
  near(over(6), [...P.slice(0, 3).map((p) => p * lum709(C)), C[3]]);
  near(over(0, 0.25), of((p, c) => p + (p * c - p) * 0.25));
});

test("a texture that is a table takes its place from the colour under it", () => {
  let asked;
  const map1 = (uv) => ((asked = uv), C);
  const table = (channels) => mixed([{}, { kind: 2, channels, blend_mode: 2 }], { map1, uv1: [0.5, 1, 2, 4] });
  near(table(0), [...C.slice(0, 3), P[3]]);
  near(asked, [(lum709(P.slice(0, 3).map(screen)) + 0.5) / 2, 0.25]);
  near(table(1), [...C.slice(0, 3), P[3]]);
  near(asked, [(lum709(P.slice(0, 3).map((v) => screen(v * P[3]))) + 0.5) / 2, 0.25]);
  near(table(2), [...P.slice(0, 3), lum601(C)]);
  near(asked, [(screen(P[3]) + 0.5) / 2, 0.25]);
});

test("a texture that bends samples the base again", () => {
  const map0 = (uv) => [uv[0], uv[1], 0, 1];
  const [x, y] = [0.5 - (2 * screen(C[0]) - 1) * 0.125 * 2 * C[3], 0.5 - (2 * screen(C[1]) - 1) * 0.125 * 2 * C[3]];
  for (const kind of [3, 4]) near(mixed([{}, { kind, blend_mode: 2 }], { map0, distort1: 2 }), [x, y, 0, 1]);
});

test("a later texture that bends samples the one before it, at that one's place", () => {
  const map0 = () => [0.1, 0.1, 0.1, 1];
  const map1 = (uv) => [uv[0], uv[1], 0, 1];
  const map2 = () => C;
  const far = (v) => (2 * screen(v) - 1) * 0.125 * 2 * C[3];
  const all = { map0, map1, map2, uv1: [0.6, 0.7, 0.6, 0.7], distort2: 2 };
  for (const kind of [3, 4]) near(mixed([{}, { blend_mode: 2 }, { kind, blend_mode: 2 }], all), [0.6 - far(C[0]), 0.7 - far(C[1]), 0, 1]);
  near(mixed([{}, { texture: null }, { kind: 3, blend_mode: 2 }], all), map0(), "nothing to bend");
  near(mixed([{ texture: null }, { blend_mode: 2 }, { kind: 3, blend_mode: 2 }], all), [0.6 - far(C[0]), 0.7 - far(C[1]), 0, 1]);
});

test("a texture that grows is two samples, one fading into the other", () => {
  const seen = [];
  const map0 = (uv) => (seen.push(uv[0]), [uv[0], 0, 0, 1]);
  const t = 0.5 / (1 - 0.4 * 0.5);
  const [a, b] = [0.5 + 0.25 * (4 - 3 * t), 0.5 + 0.25 * (1 - 0.9375 * t)];
  near([mixed([{ kind: 1 }], { map0, uv0: [0.75, 0.5, 0, 0], zoom0: 3.5 })[0]], [Math.min(1, b + (a - b) * t * t)]);
  near(seen, [a, b]);
});

test("what is seen of a pixel", () => {
  const white = { map0: () => [1, 1, 1, 0.5], tint: [0.5, 0.25, 1, 0.5] };
  near(pixel([{}], white).shown, [0.125, 0.0625, 0.25, 0.25]);
  near(pixel([{}], white, "add").shown, [0.125, 0.0625, 0.25, 0]);
  near(pixel([{}], { ...white, overbright: 2, addSelf: 1 }).shown, [0.5, 0.25, 1, 0.25]);
  near(pixel([{}], { ...white, selfIllum: 0, diffuse: 1, light: [2, 2, 2] }).shown, [0.25, 0.125, 0.5, 0.25]);
  near(pixel([{}], { ...white, desaturation: 1 }).shown, [...Array(3).fill(lum709([0.5, 0.25, 1]) * 0.25), 0.25]);
  assert.ok(pixel([{}], { map0: () => [1, 1, 1, 0] }).discarded);
  const c = 1 - 1.5 / 256;
  near(pixel([{}], white, "mod2x").shown.slice(0, 1), [0.25 * (c * 0.5 - 0.5) * 0.5 + 0.5]);
});

test("a dark square that multiplies hardly darkens what is behind it", () => {
  const v = ((70 / 255 + 0.055) / 1.055) ** 2.4;
  const [out] = pixel([{}], { map0: () => [1, 1, 1, 1], tint: [v, v, v, 1] }, "mod2x").shown;
  // Two of the game's own pictures give 0.955 and 0.941.
  assert.ok(Math.abs(2 * out - 0.946) < 0.001, `${2 * out}`);
});

test("a control point shifts hue, saturation and value of the texture times the particle", () => {
  const of = (hsv, tint = [1, 0.5, 0.25, 1]) => pixel([{}], { map0: () => [1, 1, 1, 1], tint, hsv }).shown.slice(0, 3);
  near(of([1 / 3, 0, 0]), [0.25, 1, 0.5], "a third of a turn");
  near(of([1, 0, 0]), [1, 0.5, 0.25], "a full turn");
  near(of([0, -1, 0]), [1, 1, 1], "no saturation");
  near(of([0, 1, 0]), [1, 1 / 3, 0], "at most all of it");
  near(of([0, 0, -0.5]), [0.5, 0.25, 0.125], "half the value");
  near(of([0, 0, 1], [4, 2, 1, 1]), [4, 2, 1], "what is brighter than white stays so");
});

test("a value of the particle multiplies how a texture lies", () => {
  const of = (use, source, over = {}) => vertex({ age: 0.5, color: [1, 1, 1, 0.5], angles: [2, 3, 4], ...over }, 1, { by: [none0.map((_, i) => (i === use ? source : 0))] });
  const u = (source, over) => 0.5 / (of(1, source, over).uv0[0] - 0.5);
  // Source by source: age, the sheet's age, both extra data, alpha, radius, the angles.
  [1, 1.5, 2, 1.5, 2.5, 0.5, 10, 2, 3, 4].forEach((want, source) => near([u(source, { sheetRate: 2 })], [want], `source ${source}:`));
  const h = (0.3 * 5657.411133) % 1;
  near([u(10, { aRandom: 0.3 }), u(12, { aRandom: 0.3 })], [h, 0.5 * h + 1], "random");
  near([u(11, { aRandom: 0.3 }), u(13, { aRandom: 0.3 })], [2 * h - 1, (2 * h - 1) * 0.5 + (h < 0.5 ? -1 : 1)], "random about 0");
  near(of(2, 5, { place0: [1, 1, 0.5, 0.25] }).uv0.slice(0, 2), [0.5 + 0.75, 0.25], "u alone");
  near(of(3, 5, { place0: [1, 1, 0.5, 0.25] }).uv0.slice(0, 2), [0.5, 0.125], "v alone");
  near(of(4, 7, { turn0: 45 }).uv0, [1, 1, 1, 1], "twice as far round");
  near([...of(5, 6).by0, ...of(0, 5).by0], [10, 1, 1, 0.5], "zoom, and strength");
});

test("on a sheet only its speed is the particle's", () => {
  const on = { hasSheet0: true, sheet0: sheet, age: 0.3, turn0: 1 };
  const by = (use, source) => vertex({ ...on, angles: [2, 0, 0], place0: [2, 1, 0.25, 0] }, 1, { by: [none0.map((_, i) => (i === use ? source : 0))] }).uv0;
  near(by(1, 7), by(0, 0));
  near(by(2, 7), by(0, 0));
  near(vertex({ ...on, angles: [2, 0, 0] }, 1, { by: [[7, 0, 0, 0, 0, 7, 7]] }).by0, [1, 1], "its strength, growth and bend stay");
  near([by(4, 7)[0] - by(0, 0)[0]], [0.5], "the next frame");
});

test("a table gets its place from the particle", () => {
  const v = vertex({ place1: [2, 4, 0.5, 1], color: [1, 1, 1, 0.5] }, 2, { kinds: [0, 2], by: [none0, [0, 5, 5, 0, 0, 0, 0]] });
  near(v.uv1, [0.25, 1, 1, 2]);
});

test("a value of the particle cuts the texture by its alpha", () => {
  const cut = (over = {}) => ({ by: 5, window: 0, opaque_texture: false, opaque_particle: false, ...over });
  near(vertex({ color: [1, 1, 1, 0.25] }, 1, { cut: cut({ window: 6 }) }).cut, [0.75, 10]);
  const alpha = (a, at, over = {}, softness = 0) => {
    const r = pixel([{}], { map0: () => [1, 1, 1, a], cut: at, softness, tint: [1, 1, 1, 0.5] }, "alpha", cut(over));
    return r.discarded ? 0 : r.shown[3];
  };
  near([alpha(0.6, [0.5, 1]), alpha(0.4, [0.5, 1])], [0.3, 0], "hard");
  near([alpha(0.6, [0.5, 1], {}, 0.4)], [0.6 * 0.25 * 0.5], "soft");
  near([alpha(0.6, [0.5, 1], { opaque_texture: true }), alpha(0.6, [0.5, 1], { opaque_particle: true }), alpha(0.6, [0.5, 1], { opaque_texture: true, opaque_particle: true })], [0.5, 0.6, 1]);
  near([alpha(0.6, [0.2, 0.3], { window: 5 }), alpha(0.4, [0.2, 0.3], { window: 5 })], [0, 0.2], "and what is above the window");
});

test("a value of the particle gives a texture its strength, growth and bend", () => {
  const map0 = (uv) => [uv[0], uv[1], 0, 1];
  const by = (use) => none0.map((_, i) => (i === use ? 3 : 0));
  near(mixed([{}, { by: by(0) }], { by1: [1, 0.5] }), P.map((p, i) => p + (p * C[i] - p) * 0.5));
  near(mixed([{}, { kind: 3, blend_mode: 2, by: by(6) }], { map0, distort1: 1, by1: [1, 2] }), mixed([{}, { kind: 3, blend_mode: 2 }], { map0, distort1: 2 }));
  near(mixed([{}, { kind: 3, blend_mode: 2, by: by(0) }], { map0, distort1: 1, by1: [1, 2] }), mixed([{}, { kind: 3, blend_mode: 2 }], { map0, distort1: 2 }), "the strength of one that bends is how far");
  near(vertex({ color: [1, 1, 1, 0.5] }, 1, { kinds: [3], by: [[5, 0, 0, 0, 0, 0, 3]] }).by0, [1, 0.75]);
  near(mixed([{ kind: 1, by: by(5) }], { map0, zoom0: 1, uv0: [0.75, 0.5, 0, 0], by0: [0.5, 1] }), mixed([{ kind: 1 }], { map0, zoom0: 0.5, uv0: [0.75, 0.5, 0, 0] }));
});

/** A segment that goes up along z, seen along x. */
const strip = (over = {}, look = {}) =>
  run(stripVertex(looks(1, look)), {
    ...camera, corner: [1, 0], steps: 2, aData: [0, 0, 0, 0], flow: [0, 0, 0, 0], p0: [0, 0, -10, 2], p1: [0, 0, 0, 2], p2: [0, 0, 10, 4], p3: [0, 0, 20, 4],
    rest: [1, 0, 0, 0], color: [1, 0, 0, 1], color1: [0, 1, 0, 0.5], lies: [0, 0, 0, 0], normal: [0, 1, 0], normal1: [0, 1, 0],
    sizes: [0, 100, 100, 200], center: [0, 0], fadeDot: [1, 2], orientation: 0, gammaColors: false, sheetFps: false, sheetBlend: false, sheetRate: 1, limited: false, alongV: true, vWorld: [0, 1],
    hasSheet0: false, place0: [1, 1, 0, 0], turn0: 0, scatter0: false, ...over,
  });
const stripAt = (over) => strip(over).gl_Position.slice(0, 3);

test("a strip goes from the second point to the third, bent by all four", () => {
  near([Math.abs(stripAt({})[1]), stripAt({})[2]], [2, 0]);
  near([Math.abs(stripAt({ corner: [1, 2] })[1]), stripAt({ corner: [1, 2] })[2]], [4, 10]);
  near(stripAt({ corner: [1, 9] }), stripAt({ corner: [1, 2] }), "what is past the last step folds up there");
  const bent = strip({ corner: [0.5, 1], p0: [0, 8, -10, 2], p3: [0, 0, 20, 4] });
  near(bent.gl_Position.slice(0, 3), [0, -0.5, 5], "half way: 9/16 of the two, less 1/16 of the outer ones");
  near(bent.tint, [0.5, 0.5, 0, 0.75]);
  near(strip({ color: [0.5, 0, 0, 1], color1: [0, 0, 0, 1], corner: [1, 1], gammaColors: true }).tint, [linear(0.5) / 2, 0, 0, 1], "mixed in linear light");
});

test("a strip's width lies across its way and what it faces", () => {
  near(stripAt({}), [0, -2, 0], "cross of up and the way to the camera, which is -x");
  near(stripAt({ orientation: 3 }), [-2, 0, 0], "of up and y");
  near(stripAt({ orientation: 2, p0: [0, -10, 0, 2], p2: [0, 10, 0, 2], p3: [0, 20, 0, 2] }), [2, 0, 0], "flat on the ground");
});

test("a rope's texture runs along all of it, a trail has the whole", () => {
  const uv = (over) => { const s = strip(over); return [s.uv0[0] / s.width, s.uv0[1]]; };
  near(uv({ flow: [0, 0, 3, 0], rest: [5, 0, 0, 0], vWorld: [1, 0.5], corner: [0, 1] }), [1, 2.5], "mirrored across");
  const trail = { alongV: false, lies: [0, 0, 1, 1] };
  near(uv({ ...trail, corner: [1, 0] }), [1, 1]);
  near(uv({ ...trail, corner: [0, 2] }), [0, 0]);
  near(uv({ ...trail, lies: [0.5, 0.25, 1, 1], corner: [1, 0] }), [0.75, 0.875], "cropped about its middle");
});

test("the texture stays straight where a strip narrows, but not under a cut", () => {
  const cut = { by: 1, window: 0, opaque_texture: false, opaque_particle: false };
  assert.deepEqual([strip().width, strip({ corner: [1, 2] }).width, strip({}, { cut }).width], [2, 4, 1]);
  let asked;
  pixel([{}], { map0: (uv) => ((asked = uv), P), uv0: [1.5, 0.25, 1.5, 0.25], width: 3 }, "alpha", null, true);
  near(asked, [0.5, 0.25]);
});

test("a frame makes a strip narrower, not shorter", () => {
  const on = { hasSheet0: true, sheet0: sheet };
  const s = strip(on);
  near(s.gl_Position.slice(0, 3), stripAt({}).map((v) => v / 2));
  near([s.uv0[0] / s.width], [0], "the left edge of the frame, as this one is mirrored");
  near(strip(on, { crops: false }).gl_Position.slice(0, 3), stripAt({}));
});

test("a strip fades where it points at the camera, and by its size only when told", () => {
  const away = { p0: [0, 0, 0, 2], p1: [10, 0, 0, 2], p2: [20, 0, 0, 2], p3: [30, 0, 0, 2], color1: [1, 0, 0, 1] };
  near([strip({ ...away, fadeDot: [0.5, 1] }).tint[3], strip({ ...away, fadeDot: [0.5, 1.5] }).tint[3], strip(away).tint[3]], [0, 0.5, 1]);
  near([strip({ fadeDot: [0.5, 1], p0: [0, 0, 0, 2] }).tint[3]], [1], "no way to go by");
  const sizes = { sizes: [0.01, 100, 0.001, 0.003] };
  near([strip(sizes).tint[3], strip({ ...sizes, limited: true }).tint[3]], [1, 0.5]);
  near([stripAt({ ...sizes, limited: true })[1]], [-10]);
});

test("a rope has a power of two of steps", () => {
  assert.deepEqual([ropeSteps(1, 10, 1, [1, 128]), ropeSteps(9, 1, 1, [1, 128]), ropeSteps(0, 5, 1, [0, 128]), ropeSteps(1, 10, 1, [0, 3]), ropeSteps(0, 5, 1, [5, 999])], [16, 128, 1, 4, 8]);
});

test("a surface shakes in waves over its places, in steps when told", () => {
  const wave = (often, speed, far) => ({ often, speed, far });
  const none = wave([0, 0, 0], 0, [[0, 0, 0], [0, 0, 0], [0, 0, 0]]);
  const jitter = { in_world: true, every: 0, steps: 0, added: [0, 0, 1], waves: [wave([0.125, -0.25, 0], 2, [[4, 0, 0], [0, 8, 0], [0, 0, 0]]), none] };
  const shaken = (over, time, at) => {
    const code = modelVertex({ jitter: { ...jitter, ...over }, outline: null, second_uv: [] }, []);
    const own = code.slice(code.indexOf("uniform float time;"), code.indexOf("void main() {"));
    return run(`in vec3 from;\nout vec3 to;\n${own}void main() {\n  to = shaken(from);\n}`, { from: at, time }).to;
  };
  const w = (v) => { const x = (v - Math.floor(v)) * 2 - 1; return x * x * (3 - 2 * Math.abs(x)) - 0.5; };
  near(shaken({}, 0.3, [1, 2, 3]), [1 + 4 * w(0.125 + 0.6), 2 + 8 * w(0.5 - 0.6), 4]);
  near(shaken({ every: 0.25 }, 0.3, [1, 2, 3]), [1 + 4 * w(0.125 + 0.5), 2 + 8 * w(0.5 - 0.5), 4]);
  near(shaken({ steps: 2 }, 0.3, [1, 2, 3]).slice(0, 1), [1 + Math.round((4 * w(0.725)) / 2) * 2]);
});

test("colours painted on a model are taken as a picture's", () => {
  const line = (start) => MODEL_VERTEX.split("\n").find((l) => l.trim().startsWith(start));
  const { painted } = run(`in vec4 color;\nout vec4 painted;\n${line("vec3 toLinear")}\nvoid main() {\n${line("painted =")}\n}`, { color: [0.5, 0.02, 1, 0.5] });
  near(painted, [linear(0.5), linear(0.02), 1, 0.5]);
});
