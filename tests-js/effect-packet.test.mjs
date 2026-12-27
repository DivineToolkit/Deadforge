import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { bounds, drawOrder, framing, PARAMS, drawnIn, readFrames, readModel, readMotion, readTexture, SPRITE, STRIP } from "../src/effects/packet.ts";

const none = { models: [], cables: [], lights: [], decals: [] };
const [RECORD_FLOATS, RECORD_BYTES, POSITION_AT, COLOR_AT] = [SPRITE.floats, SPRITE.floats * 4, SPRITE.places[0], SPRITE.colors[0] * 4];

// Written by the tests of `crates/dl-effect`.
const file = readFileSync(new URL("../crates/dl-effect/fixtures/packet-v13.bin", import.meta.url));
const fixture = () => file.buffer.slice(file.byteOffset, file.byteOffset + file.length);

test("the page reads the frames the backend packs", () => {
  const { generation, stale, frames } = readFrames(fixture());
  assert.equal(generation, 7);
  const old = fixture();
  new DataView(old).setUint32(8, 0x80000002, true);
  assert.deepEqual([stale, frames.length, readFrames(old).stale, readFrames(old).frames.length], [false, 2, true, 2]);
  assert.deepEqual([frames[0].tick, frames[0].batches.length], [0, 0]);
  const f = frames[1];
  assert.deepEqual([f.tick, f.time, f.alive, f.finished, f.broken, f.systems], [1, 0.5, 3, true, 5, [1, 2]]);
  assert.deepEqual([...f.sort], [1, 2, 3, -4]);
  const [b] = f.batches;
  assert.deepEqual([f.batches.length, b.renderer, b.count, b.strip], [2, 7, 2, null]);
  assert.deepEqual(PARAMS.map((p) => b.params[p]), Array.from({ length: 22 }, (_, i) => i + 1));
  assert.deepEqual([...b.textures], [1, 2, 3, 4, 5, 6, 7, 8]);
  for (const i of [0, 1]) {
    const r = b.floats.subarray(i * RECORD_FLOATS, (i + 1) * RECORD_FLOATS);
    assert.deepEqual([...r.subarray(POSITION_AT, POSITION_AT + 3)], [i + 1, 100, -200]);
    // Random, age, sequence, roll, radius, normal: the places the shader reads.
    assert.deepEqual([r[0], r[2], r[4], r[12], r[15], r[18]], [0.5, 0.25, 2, 1.5, 12, 1]);
    assert.deepEqual([...b.bytes.subarray(i * RECORD_BYTES + COLOR_AT, i * RECORD_BYTES + COLOR_AT + 4)], [i + 1, 20, 30, 255]);
  }
});

test("the page reads how a hero stands", () => {
  assert.equal(readMotion(new ArrayBuffer(0)), null, "nobody moves");
  const packet = (values) => {
    const buf = new ArrayBuffer(16 + values.length * 4);
    new Uint32Array(buf, 0, 3).set([0x31484644, 1, 2]);
    new Float32Array(buf, 12, 1)[0] = 1.5;
    new Float32Array(buf, 16).set(values);
    return buf;
  };
  const values = Array.from({ length: 16 }, (_, i) => i);
  const m = readMotion(packet(values));
  assert.deepEqual([m.bones, m.moments, m.seconds, [...m.values]], [1, 2, 1.5, values]);
  assert.throws(() => readMotion(packet(values.slice(1))), /too early/);
});

test("the page reads a strip where the backend puts it", () => {
  const b = readFrames(fixture()).frames[1].batches[1];
  assert.deepEqual([b.renderer, b.count, b.layout, b.strip, b.textures.length], [5, 1, STRIP, { particles: 9, add: 0.25, times: 2 }, 8]);
  assert.deepEqual(STRIP.places.map((at, i) => [b.floats[at], b.floats[at + 2], b.floats[STRIP.radii[i]]]), [[20, 22, 23], [30, 32, 33]]);
  assert.deepEqual(STRIP.colors.map((at) => [...b.bytes.subarray(at * 4, at * 4 + 4)]), [[1, 2, 3, 4], [5, 6, 7, 8]]);
  const box = bounds(b);
  // From 20 - 23 to 30 + 33 on x, and one more on each next axis.
  assert.deepEqual(box.center, [30, 31, 32]);
  assert.ok(Math.abs(box.radius - 33 * Math.sqrt(3)) < 1e-6);
});

test("a small picture stands before what is seen", () => {
  const frame = readFrames(fixture()).frames[1];
  const f = framing({ ...frame, batches: frame.batches.slice(0, 1), ...none });
  const both = framing({ ...frame, batches: frame.batches.slice(1), ...none });
  assert.ok(both.center[0] > 20 && both.center[0] < 30 && both.distance > 50, JSON.stringify(both));
  // Two sprites of radius 12 an inch apart; a start fade of 8 asks for no more room.
  assert.ok(Math.abs(f.center[0] - 1.5) < 1e-3 && f.center[1] === 100 && f.center[2] === -200, JSON.stringify(f));
  assert.ok(f.distance > 24 && f.distance < 32, JSON.stringify(f));
  const near = frame.batches[1];
  const strip = { ...frame, ...none, batches: [{ ...near, params: { ...near.params, startFade: 0.01, endFade: 0.02 } }] };
  assert.ok(framing(strip, (n) => n === near.renderer).distance > 5 * framing(strip).distance, "far enough for a strip that fades");
  const some = { ...strip, batches: [{ ...near, params: { ...near.params, startFade: 0.01, endFade: 90 } }] };
  assert.equal(framing(some, () => true).distance, framing(some).distance, "it stays where more than half is seen");
  const biased = { ...frame, ...none, batches: [{ ...frame.batches[0], params: { ...frame.batches[0].params, depthBias: 300 } }] };
  assert.ok(framing(biased).distance > 300, "a depth bias does not reach past the camera");
  assert.ok(framing(some, undefined, () => 300).distance > 300, "nor does a sprite that moves to it");
  assert.equal(framing(readFrames(fixture()).frames[0]), null);
});

test("damaged replies are refused", () => {
  assert.throws(() => readFrames(fixture().slice(0, 100)), /ends too early/);
  assert.throws(() => readFrames(new ArrayBuffer(64)), /version/);
  const longer = new Uint8Array(file.length + 4);
  longer.set(file);
  assert.throws(() => readFrames(longer.buffer), /more bytes/);
});

test("a texture arrives with its smaller pictures and its sheet", () => {
  const size = 24 + 1024 * 16 + (4 * 2 + 2 * 1 + 1) * 4;
  const buf = new ArrayBuffer(size);
  const v = new DataView(buf);
  [0x31544644, 0, 4, 2, 3, 1].forEach((n, i) => v.setUint32(i * 4, n, true));
  v.setFloat32(24, 2.5, true);
  v.setUint8(size - 1, 200);
  const t = readTexture(buf);
  assert.deepEqual(t.mips.map((m) => [m.width, m.height, m.data.length]), [[4, 2, 32], [2, 1, 8], [1, 1, 4]]);
  assert.deepEqual([t.half, t.sheet.sequences, t.sheet.data[0], t.mips[2].data[3]], [false, 1, 2.5, 200]);
});

test("sprites are drawn far to near where their blend needs it", () => {
  const floats = new Float32Array(3 * RECORD_FLOATS);
  [10, 300, 50].forEach((x, i) => (floats[i * RECORD_FLOATS + POSITION_AT] = x));
  const order = (sorted, blend, eye = [0, 0, 0]) => drawOrder(floats, 3, { sorted, blend, strip: null }, eye);
  assert.deepEqual([...order(true, "alpha")], [1, 2, 0]);
  assert.deepEqual([...order(true, "alpha", [400, 0, 0])], [0, 2, 1]);
  assert.deepEqual([...order(false, "alpha")], [2, 1, 0], "the last stored first");
  assert.equal(order(true, "add"), null, "adding light has no order");
  const strips = new Float32Array(2 * STRIP.floats);
  strips[STRIP.floats + STRIP.places[0]] = 90;
  assert.deepEqual([...drawOrder(strips, 2, { sorted: true, blend: "alpha", strip: { along: false } }, [0, 0, 0])], [1, 0], "a trail by its head");
  assert.equal(drawOrder(strips, 2, { sorted: false, blend: "alpha", strip: { along: true } }, [0, 0, 0]), null, "a rope keeps its order");
});

test("the page reads models and cables where the backend puts them", () => {
  const f = readFrames(fixture()).frames[1];
  assert.deepEqual([f.models.length, f.models[0].renderer, f.cables[0].renderer, f.lights[0].renderer, f.decals[0].renderer, drawnIn(f)], [1, 8, 9, 10, 11, 6]);
  const [i] = f.models[0].items;
  assert.deepEqual([i.model, i.piece, i.surface, i.in_turn, i.matrix[0], i.matrix[11], [...i.tint], [...i.around]], [1, 2, 3, true, 100, 111, [0.25, 0.5, 0.75, 1], [50, 60, 70, 8]]);
  assert.deepEqual([i.bones, f.models[0].bones.length, f.models[0].bones[0], f.models[0].bones[15]], [2, 16, 0.5, 407]);
  assert.deepEqual([...i.values], Array.from({ length: 65 }, (_, k) => k));
  const [c] = f.cables;
  assert.deepEqual([[...c.lies], c.values[54], c.count, c.floats[STRIP.places[0]]], [[2, 0.5, 0.25, 0.75], 54, 1, 2]);
  assert.deepEqual([f.lights[0].lamps[0][0], f.lights[0].lamps[0][18], f.decals[0].marks[0].decal, f.decals[0].marks[0].values[27]], [200, 218, 4, 327]);
});

test("a model can have a second set of texture coordinates", () => {
  const buf = new ArrayBuffer(20 + 12 + 12 + 8 + 8 + 4);
  const v = new DataView(buf);
  [0x334d4644, 1, 1, 0, 2].forEach((n, i) => v.setUint32(i * 4, n, true));
  [0.25, 0.5, 0.75, 1].forEach((n, i) => v.setFloat32(44 + i * 4, n, true));
  const [p] = readModel(buf);
  assert.deepEqual([[...p.uvs], [...p.seconds], p.held], [[0.25, 0.5], [0.75, 1], null]);
});

test("a model arrives in pieces", () => {
  const buf = new ArrayBuffer(20 + 3 * (12 + 12 + 8 + 4 + 12) + 12);
  const v = new DataView(buf);
  [0x334d4644, 1, 3, 3, 1].forEach((n, i) => v.setUint32(i * 4, n, true));
  v.setFloat32(20, 7, true);
  // The second vertex.
  const held = 20 + 3 * 36 + 12;
  v.setUint16(held, 300, true);
  v.setUint8(held + 8, 255);
  v.setUint32(buf.byteLength - 4, 2, true);
  const [p] = readModel(buf);
  assert.deepEqual([p.places[0], p.uvs.length, p.colors.length, [...p.faces]], [7, 6, 12, [0, 0, 2]]);
  assert.deepEqual([p.held.bones[4], p.held.weights[4], p.held.bones.length], [300, 255, 12]);
  assert.equal(p.seconds, p.uvs, "without a second set the first is taken");
});
