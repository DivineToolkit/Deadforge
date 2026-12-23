import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { bounds, drawOrder, framing, PARAMS, readFrames, readTexture, SPRITE, STRIP } from "../src/effects/packet.ts";

const [RECORD_FLOATS, RECORD_BYTES, POSITION_AT, COLOR_AT] = [SPRITE.floats, SPRITE.floats * 4, SPRITE.places[0], SPRITE.colors[0] * 4];

// Written by the tests of `crates/dl-effect`.
const file = readFileSync(new URL("../crates/dl-effect/fixtures/packet-v4.bin", import.meta.url));
const fixture = () => file.buffer.slice(file.byteOffset, file.byteOffset + file.length);

test("the page reads the frames the backend packs", () => {
  const { generation, frames } = readFrames(fixture());
  assert.equal(generation, 7);
  assert.equal(frames.length, 2);
  assert.deepEqual([frames[0].tick, frames[0].batches.length], [0, 0]);
  const f = frames[1];
  assert.deepEqual([f.tick, f.time, f.alive, f.finished, f.broken, f.systems], [1, 0.5, 3, true, 5, [1, 2]]);
  const [b] = f.batches;
  assert.deepEqual([f.batches.length, b.renderer, b.count, b.strip], [2, 7, 2, null]);
  assert.deepEqual(PARAMS.map((p) => b.params[p]), Array.from({ length: 17 }, (_, i) => i + 1));
  assert.deepEqual([...b.textures], [1, 2, 3, 4, 5, 6, 7, 8]);
  for (const i of [0, 1]) {
    const r = b.floats.subarray(i * RECORD_FLOATS, (i + 1) * RECORD_FLOATS);
    assert.deepEqual([...r.subarray(POSITION_AT, POSITION_AT + 3)], [i + 1, 100, -200]);
    // Random, age, sequence, roll, radius, normal: the places the shader reads.
    assert.deepEqual([r[0], r[2], r[4], r[12], r[15], r[18]], [0.5, 0.25, 2, 1.5, 12, 1]);
    assert.deepEqual([...b.bytes.subarray(i * RECORD_BYTES + COLOR_AT, i * RECORD_BYTES + COLOR_AT + 4)], [i + 1, 20, 30, 255]);
  }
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
  const f = framing({ ...frame, batches: frame.batches.slice(0, 1) });
  const both = framing({ ...frame, batches: frame.batches.slice(1) });
  assert.ok(both.center[0] > 20 && both.center[0] < 30 && both.distance > 50, JSON.stringify(both));
  // Two sprites of radius 12 an inch apart; a start fade of 8 asks for no more room.
  assert.ok(Math.abs(f.center[0] - 1.5) < 1e-3 && f.center[1] === 100 && f.center[2] === -200, JSON.stringify(f));
  assert.ok(f.distance > 24 && f.distance < 32, JSON.stringify(f));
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
