import test from "node:test";
import assert from "node:assert/strict";

globalThis.window = new EventTarget();
const { asOneStep, noteEdit, redoStep, undoStep } = await import("../src/lib/undo.ts");

test("undo and redo wait for changes that count as one step", async () => {
  const calls = [];
  const backend = { undo: async () => (calls.push("undo"), "x"), redo: async () => (calls.push("redo"), "x") };
  noteEdit();
  let finish;
  const group = asOneStep(() => new Promise((done) => (finish = done)));
  for (const step of [undoStep, redoStep]) await assert.rejects(step(backend), (e) => e === "Wait until the images are done.");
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
