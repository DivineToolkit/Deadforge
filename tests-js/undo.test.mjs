import test from "node:test";
import assert from "node:assert/strict";

globalThis.window = new EventTarget();
const { LEFT, asOneStep, editsRunning, noteEdit, onMod, openingMod, redoStep, settled, undoStep } = await import("../src/lib/undo.ts");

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
