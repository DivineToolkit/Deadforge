import test from "node:test";
import assert from "node:assert/strict";
import { NOTHING, pick, reached, step, tick } from "../src/lib/pick.ts";
import { bars, change, peak, pieces, seconds, toWav } from "../src/lib/sound.ts";
import { bare, byName } from "../src/lib/voiceNames.ts";

const order = ["a", "b", "c", "d", "e"];
const set = (p) => [...p.set].sort().join("");

test("a click takes one row, Ctrl adds or removes one, Shift takes the range from the last click", () => {
  let p = pick(NOTHING, order, "b");
  assert.equal(set(p), "b");
  p = pick(p, order, "d", { shift: true });
  assert.equal(set(p), "bcd");
  // The next range starts from the same row.
  p = pick(p, order, "a", { shift: true });
  assert.equal(set(p), "ab");
  p = pick(p, order, "e", { ctrl: true });
  assert.equal(set(p), "abe");
  p = pick(p, order, "a", { ctrl: true });
  assert.equal(set(p), "be");
  assert.equal(set(pick(p, order, "c", { shift: true, ctrl: true })), "abce");
  assert.equal(set(pick(p, order, "c")), "c");
});

test("Shift with the arrow keys takes one more row every time, and gives them back", () => {
  let p = pick(NOTHING, order, "c");
  const go = (by, shift = true) => (p = pick(p, order, step(order, reached(p, order, shift), by), { shift }));
  assert.equal(set(go(1)), "cd");
  assert.equal(set(go(1)), "cde");
  assert.equal(set(go(1)), "cde");
  assert.equal(set(go(-1)), "cd");
  assert.equal(set(go(-1)), "c");
  assert.equal(set(go(-1)), "bc");
  assert.equal(set(go(-1)), "abc");
  assert.equal(set(go(1)), "bc");
  assert.equal(set(go(1, false)), "d");
});

test("a range from a row that is gone is just the clicked row", () => {
  assert.equal(set(pick({ set: new Set(["x"]), at: "x" }, order, "c", { shift: true })), "c");
});

test("a row's box changes only that row, with Shift the whole range", () => {
  let p = tick(NOTHING, order, "b");
  p = tick(p, order, "e");
  assert.equal(set(p), "be");
  p = tick(p, order, "c", { shift: true });
  assert.equal(set(p), "bcde");
  p = tick(p, order, "e", { shift: true });
  assert.equal(set(p), "b", "the box was on, so the range goes off");
});

test("the arrows stay inside the list", () => {
  assert.equal(step(order, null, 1), "a");
  assert.equal(step(order, null, -1), "e");
  assert.equal(step(order, "e", 1), "e");
  assert.equal(step(order, "c", -1), "b");
  assert.equal(step([], null, 1), null);
});

const tone = (parts, rate = 1000) => {
  const n = parts.reduce((s, [t]) => s + t * rate, 0);
  const ch = new Float32Array(n);
  let at = 0;
  for (const [t, amp] of parts) for (let i = 0; i < t * rate; i++) ch[at++] = amp * (i % 2 ? -1 : 1);
  return { rate, channels: [ch] };
};

test("a sound is cut, made louder without passing the top, and its ends made soft", () => {
  const s = tone([[1, 0.25]]);
  const cut = change(s, { from: 0.25, to: 0.75 });
  assert.equal(seconds(cut), 0.5);
  assert.equal(peak(cut), 0.25);
  assert.ok(Math.abs(peak(change(s, { gain: 6 })) - 0.5) < 0.002);
  assert.equal(peak(change(s, { gain: 40 })), 1);
  const soft = change(s, { soft: true }).channels[0];
  assert.equal(Math.abs(soft[0]), 0);
  assert.equal(Math.abs(soft.at(-1)), 0);
  assert.equal(soft[500], s.channels[0][500]);
  assert.equal(peak(s), 0.25, "the sound itself is left alone");
});

test("a recording is split at its silences, and a click is no piece", () => {
  const s = tone([[0.5, 0], [1, 0.5], [0.6, 0.001], [0.8, 0.3], [0.1, 0], [0.4, 0.3], [0.5, 0], [0.02, 0.5], [0.5, 0]]);
  const got = pieces(s).map((p) => p.map((x) => Math.round(x * 100) / 100));
  assert.deepEqual(got, [[0.45, 1.55], [2.05, 3.45]]);
  assert.deepEqual(pieces(tone([[1, 0]])), []);
});

test("the drawing has a bar for each stretch, and the file a right header", () => {
  assert.deepEqual(bars(tone([[1, 0.5], [1, 0.25]]), 4), [0.5, 0.5, 0.25, 0.25]);
  const w = new DataView(toWav({ rate: 44100, channels: [new Float32Array([1, -1]), new Float32Array([0, 0.5])] }));
  const text = (at) => String.fromCharCode(...[0, 1, 2, 3].map((i) => w.getUint8(at + i)));
  assert.deepEqual([text(0), text(8), text(12), text(36)], ["RIFF", "WAVE", "fmt ", "data"]);
  assert.deepEqual([w.byteLength, w.getUint32(4, true), w.getUint16(22, true), w.getUint32(24, true), w.getUint32(28, true), w.getUint32(40, true)], [52, 44, 2, 44100, 176400, 8]);
  assert.deepEqual([44, 46, 48, 50].map((a) => w.getInt16(a, true)), [32767, 0, -32767, 16384]);
});

test("sounds find the takes they are named after, each take once", () => {
  assert.equal(bare("sounds/vo/haze/Haze_ally_01.vsnd_c"), "haze_ally_01");
  assert.equal(bare("C:\\new\\haze_ally_01 (2).mp3"), "haze_ally_01");
  const rows = [
    { label: "On my way", clips: ["vo/omw_01.vsnd_c", "vo/omw_02.vsnd_c"] },
    { label: "Thanks", clips: ["vo/thx.vsnd_c"] },
  ];
  const { found, left } = byName(["C:\\a\\omw_02.wav", "C:\\a\\Thanks.mp3", "C:\\a\\on my way.mp3", "C:\\b\\OMW_02.mp3"], rows);
  assert.deepEqual(found, [{ clip: "vo/omw_02.vsnd_c", path: "C:\\a\\omw_02.wav" }, { clip: "vo/thx.vsnd_c", path: "C:\\a\\Thanks.mp3" }]);
  assert.deepEqual(left, ["C:\\a\\on my way.mp3", "C:\\b\\OMW_02.mp3"], "a line of two takes has no sound of its own name");
});
