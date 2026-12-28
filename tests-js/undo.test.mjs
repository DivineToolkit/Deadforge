import test from "node:test";
import assert from "node:assert/strict";

globalThis.window = new EventTarget();
const { LEFT, asOneStep, askNow, editsRunning, leftBehind, noteEdit, onMod, openingMod, redoStep, settled, stepsOver, undoStep } = await import("../src/lib/undo.ts");

test("undo and redo wait for changes that are being made", async () => {
  const calls = [];
  const backend = { undo: async () => (calls.push("undo"), "x"), redo: async () => (calls.push("redo"), "x") };
  noteEdit();
  let finish;
  const group = asOneStep(() => new Promise((done) => (finish = done)));
  for (const step of [undoStep, redoStep]) await assert.rejects(step(backend), (e) => e === "Wait until the last change is done.");
  assert.deepEqual(calls, []);
  finish();
  await group;
  assert.equal(await undoStep(backend), "x");
  assert.equal(await redoStep(backend), "x");
  // A group that fails ends too.
  await asOneStep(() => Promise.reject(new Error("stop"))).catch(() => {});
  await undoStep(backend);
  assert.deepEqual(calls, ["undo", "redo", "undo"]);
});

test("undo and redo reach the backend one at a time, in order", async () => {
  const log = [];
  const ends = [];
  const slow = (name) => () => (log.push(name), new Promise((done, fail) => ends.push({ done, fail })));
  const backend = { undo: slow("undo"), redo: slow("redo") };
  // All that was queued has run.
  const tick = () => new Promise((r) => setImmediate(r));
  noteEdit();
  noteEdit();
  const steps = [undoStep(backend), undoStep(backend), redoStep(backend)];
  const over = stepsOver().then(() => log.push("over"));
  await tick();
  assert.deepEqual(log, ["undo"]);
  ends.shift().done("b");
  await tick();
  assert.deepEqual(log, ["undo", "undo"]);
  // One that fails does not hold up the next.
  ends.shift().fail("stop");
  await assert.rejects(steps[1], (e) => e === "stop");
  await tick();
  assert.deepEqual(log, ["undo", "undo", "redo"]);
  ends.shift().done("b");
  await over;
  assert.deepEqual([await steps[0], await steps[2], log.at(-1)], ["b", "b", "over"]);
});

test("a save waits for the changes that are being made", async () => {
  const log = [];
  let finish;
  const first = asOneStep(() => new Promise((done) => (finish = done))).then(() => log.push("first"));
  const second = asOneStep(() => Promise.reject(new Error("stop"))).catch(() => log.push("second"));
  assert.equal(editsRunning(), true);
  const save = settled().then(() => log.push("save"));
  await second;
  assert.deepEqual(log, ["second"]);
  finish();
  await Promise.all([first, save]);
  assert.deepEqual(log, ["second", "first", "save"]);
  assert.equal(editsRunning(), false);
  await settled();
});

test("a wait that takes long says for what, then asks", async () => {
  const log = [];
  let finish;
  const tuning = asOneStep(() => new Promise((done) => (finish = done)), "tune physics");
  const answers = [false, true];
  const slow = { say: (what) => log.push(`say ${what}`), ask: async (what) => (log.push(`ask ${what}`), answers.shift()), sayAfter: 5, askAfter: 25 };
  // Keep waiting, then go on without it: it is still being made.
  assert.equal(await settled(slow), false);
  assert.deepEqual(log, ["say tune physics", "ask tune physics", "ask tune physics"]);
  assert.equal(editsRunning(), true);
  // Asked to close once more: no need to wait for the question.
  log.length = 0;
  answers.push(true);
  const wait = settled({ ...slow, sayAfter: 60_000, askAfter: 60_000 });
  askNow();
  assert.equal(await wait, false);
  assert.deepEqual(log, ["ask tune physics"]);
  // Giving up throws; over in time says and asks nothing.
  await assert.rejects(settled({ ...slow, askAfter: 5, ask: async () => Promise.reject("stop") }), (e) => e === "stop");
  log.length = 0;
  const quick = settled({ ...slow, sayAfter: 60_000, askAfter: 60_000 });
  finish();
  assert.equal(await quick, true);
  await tuning;
  assert.deepEqual(log, []);
  // It ends while the question is open.
  let end;
  const last = asOneStep(() => new Promise((done) => (end = done)));
  assert.equal(await settled({ ...slow, askAfter: 5, ask: async (_, done) => (end(), await done, false) }), true);
  await last;
});

test("a dropped change is named", () => {
  assert.match(leftBehind("recolor"), /^Your change "recolor" was not finished/);
});

test("a change goes only into the mod it was made on", async () => {
  const still = onMod();
  await still();
  // Opening another mod fails: the change goes on.
  await openingMod(() => Promise.reject(new Error("broken"))).catch(() => {});
  await still();
  // It waits while a mod is being opened, and is dropped when that worked.
  let opened;
  const opening = openingMod(() => new Promise((done) => (opened = done)));
  let said = null;
  const late = still().catch((e) => (said = e));
  const begun = onMod()().catch((e) => e);
  await Promise.resolve();
  assert.equal(said, null);
  opened();
  await opening;
  await late;
  assert.equal(said, LEFT);
  assert.equal(await begun, LEFT);
  await onMod()();
});
