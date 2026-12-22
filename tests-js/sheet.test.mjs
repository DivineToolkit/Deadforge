import test from "node:test";
import assert from "node:assert/strict";
import { frameAt } from "../src/vfx/sheet.ts";

const cell = (i) => [i, 0, i + 1, 1];
const seq = (o) => ({ total_time: 4, clamp: false, starts: [0, 0.25, 0.5], frames: [cell(0), cell(1), cell(2)], ...o });
const shown = (s, play, age, age01 = 0, n = 0) =>
  frameAt([].concat(s), n, { animRate: 1, animFps: false, animFitLife: false, ...play }, { age, age01 })?.[0];

test("one pass takes a second at rate 1, whatever the sheet's own time", () => {
  assert.deepEqual([0, 0.24, 0.25, 0.5, 0.99, 1, 1.3].map((t) => shown(seq(), {}, t)), [0, 0, 1, 2, 2, 0, 1]);
  assert.equal(shown(seq(), { animRate: 0.1 }, 3), 1);
});

test("with the file's own time, one pass takes that long", () => {
  assert.deepEqual([0.9, 1, 2, 3.9, 4].map((t) => shown(seq(), { animFps: true }, t)), [0, 1, 2, 2, 0]);
  assert.equal(shown(seq({ total_time: 0 }), { animFps: true }, 0.3), 1);
});

test("over the particle's life, the rate still counts", () => {
  assert.equal(shown(seq(), { animFitLife: true }, 9, 0.5), 2);
  assert.equal(shown(seq(), { animFitLife: true, animRate: 2 }, 9, 0.6), 0);
  assert.equal(shown(seq(), { animFitLife: true, animRate: 0.1 }, 9, 0.9), 0);
});

test("a clamped sequence stays on its last frame", () => {
  assert.deepEqual([0.3, 1, 1.3, 50].map((t) => shown(seq({ clamp: true }), {}, t)), [1, 2, 2, 2]);
});

test("an unknown sequence number is the first, and no frames give none", () => {
  const two = [seq(), seq({ frames: [cell(7), cell(8), cell(9)] })];
  assert.deepEqual([0, 1, 2, -1].map((n) => shown(two, {}, 0, 0, n)), [0, 7, 0, 0]);
  assert.equal(frameAt(null, 0, {}, {}), null);
  assert.equal(shown(seq({ starts: [], frames: [] }), {}, 0), undefined);
});
