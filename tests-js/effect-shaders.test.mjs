// The page's own shader text, run on numbers. What is expected is what the game's compiled sprite shader does.
import test from "node:test";
import assert from "node:assert/strict";
import { BLEND, spriteFragment, spriteVertex } from "../src/effects/shaders.ts";
import { run } from "./glsl.mjs";

const near = (got, want, why) => got.forEach((v, i) => assert.ok(Math.abs(v - want[i]) < 2e-4, `${why ?? ""} ${got} is not ${want}`));
const ONE = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]];
const linear = (v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);

/** Seen along x from far away, so that y is left and z is up. */
const camera = { clip: ONE, eye: [-1000, 0, 0], forward: [1, 0, 0], up: [0, 0, 1] };
const vertex = (over = {}, layers = 1) => {
  const none = {};
  for (let i = 0; i < layers; i++) Object.assign(none, { [`hasSheet${i}`]: false, [`place${i}`]: [1, 1, 0, 0], [`turn${i}`]: 0, [`scatter${i}`]: false });
  return run(spriteVertex(layers), {
    ...camera, corner: [1, 0], aRandom: 0, age: 0, sequence: [0, 0], color: [1, 1, 1, 1], origin: [0, 0, 0], angles: [0, 0], radius: 10, normal: [0, 0, 1],
    sizes: [0, 100, 100, 200], center: [0, 0], fadeDot: [0, 0], orientation: 0, gammaColors: false, sheetFps: false, sheetBlend: false, sheetRate: 1, ...none, ...over,
  });
};
const at = (over) => vertex(over).gl_Position.slice(0, 3);

test("the picture's upper right is on the right and up", () => {
  near(at({}), [0, -10, 10]);
  near(at({ corner: [0, 1] }), [0, 10, -10]);
  near(at({ center: [1, 0] }), [0, -20, 10]);
});

test("a roll turns against the clock, a yaw about the way up", () => {
  near(at({ angles: [Math.PI / 2, 0] }), [0, 10, 10]);
  near(at({ corner: [1, 1], angles: [Math.PI / 6, 0] }), [0, -10 * (Math.cos(Math.PI / 6) + 0.5), 10 * (0.5 - Math.cos(Math.PI / 6))]);
  near(at({ angles: [0, Math.PI / 2] }), [10, 0, 10], "the right side goes away");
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
const plain = { texture: 0, kind: 0, channels: 1, blend_mode: 0, scatter: false, clamp: false };
const pixel = (textures, over = {}, blend = "alpha") => {
  const each = {};
  textures.forEach((_, i) => Object.assign(each, { [`map${i}`]: () => [P, C][i], [`uv${i}`]: [0.5, 0.5, 0.5, 0.5], [`mix${i}`]: 0, [`amount${i}`]: 1, [`place${i}`]: [1, 1, 0, 0], [`zoom${i}`]: 0, [`distort${i}`]: 0 }));
  return run(spriteFragment({ textures: textures.map((t) => ({ ...plain, ...t })), blend, blend_frames: false }), {
    light: [1, 1, 1], selfIllum: 1, diffuse: 0, overbright: 1, addSelf: 0, desaturation: 0, blendMode: BLEND[blend], alphaWindow: [0, 1], tint: [1, 1, 1, 1], ...each, ...over,
  });
};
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
  const table = (channels) => mixed([{}, { kind: 2, channels, blend_mode: 2 }], { map1, place1: [2, 4, 0.5, 1] });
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
