import test from "node:test";
import assert from "node:assert/strict";
import { countText, isShown, jobName, nextChange, percent, prune, reduce, settle, SHOW_AFTER, stateText } from "../src/lib/jobs.ts";

const ev = (id, done, total, over = false, item = `f${done}`, kind = "pack") => ({ id, kind, done, total, item: over ? "" : item, over });
const run = (events, at = 0) => events.reduce((jobs, e) => reduce(jobs, e, at), []);
const none = new Set();

test("counts and percent", () => {
  assert.equal(countText(4200, 18022), "4,200 of 18,022");
  assert.equal(countText(9, 0), "");
  assert.equal(percent(4200, 18022), 23);
  assert.equal(percent(3, 2), 100);
  assert.equal(percent(1, 0), null);
  assert.deepEqual([jobName("pack"), jobName("voice_open")], ["Pack", "Voice open"]);
});

test("a bar comes only after a while", () => {
  const [j] = run([ev(1, 0, 10)]);
  assert.equal(isShown(j, SHOW_AFTER - 1), false);
  assert.equal(isShown(j, SHOW_AFTER), true);
  assert.equal(nextChange([j], 0), SHOW_AFTER);
  assert.equal(nextChange([j], SHOW_AFTER), null);
});

test("a quick job is never shown and is dropped", () => {
  const jobs = run([ev(1, 0, 2), ev(1, 2, 2, true)]);
  assert.equal(isShown(jobs[0], 0), false);
  assert.deepEqual(prune(jobs, nextChange(jobs, 0)), []);
});

test("events out of order do not go back", () => {
  let jobs = run([ev(1, 5, 10), ev(1, 3, 10)]);
  assert.deepEqual([jobs[0].done, jobs[0].item], [5, "f5"]);
  jobs = reduce(jobs, ev(1, 10, 10, true), 900);
  jobs = reduce(jobs, ev(1, 7, 10), 901);
  assert.deepEqual([jobs[0].state, jobs[0].done, jobs[0].item], ["done", 10, ""]);
  assert.equal(isShown(jobs[0], 901), true);
});

test("a new total starts its own count", () => {
  const [j] = run([ev(1, 9, 10), ev(1, 1, 500)]);
  assert.deepEqual([j.done, j.total], [1, 500]);
});

test("a last event short of the total does not claim success", () => {
  const [j] = run([ev(1, 3, 10), ev(1, 3, 10, true)]);
  assert.deepEqual([j.state, stateText(j)], ["ended", "Pack finished."]);
});

test("the last event's outcome is what is said", () => {
  for (const outcome of ["done", "failed", "cancelled"]) {
    const [j] = run([ev(1, 3, 10), { ...ev(1, 3, 10, true), outcome }]);
    assert.equal(j.state, outcome);
  }
});

test("after cancel was pressed, the last event means cancelled", () => {
  let jobs = run([ev(1, 3, 10)]);
  jobs = [{ ...jobs[0], stopping: true }];
  jobs = reduce(jobs, ev(1, 3, 10, true), 10);
  assert.equal(jobs[0].state, "cancelled");
  // Said even when it was too quick for a bar, for a few seconds.
  assert.equal(isShown(jobs[0], 10), true);
  assert.equal(prune(jobs, 4000).length, 1);
  assert.equal(prune(jobs, 5010).length, 0);
});

test("a job without a last event ends when its command answers", () => {
  let jobs = settle(run([ev(1, 3, 10)]), "pack", "failed", none, 700);
  assert.deepEqual([jobs[0].state, stateText(jobs[0])], ["failed", "Pack failed."]);
  // The last event, late.
  assert.equal(reduce(jobs, ev(1, 3, 10, true), 800), jobs);
  jobs = settle(run([ev(2, 3, 10)]), "pack", "done", none, 700);
  assert.deepEqual([jobs[0].state, jobs[0].done], ["done", 10]);
});

test("the reply corrects what the last event left open", () => {
  const jobs = settle(run([ev(1, 3, 10), ev(1, 3, 10, true)]), "pack", "failed", none, 5);
  assert.equal(jobs[0].state, "failed");
});

test("two jobs at once keep apart", () => {
  let jobs = run([ev(2, 1, 4, false, "b", "export"), ev(1, 5, 10, false, "a")]);
  assert.deepEqual(jobs.map((j) => [j.id, j.kind, j.done]), [[1, "pack", 5], [2, "export", 1]]);
  jobs = settle(jobs, "export", "cancelled", none, 50);
  assert.deepEqual(jobs.map((j) => j.state), ["running", "cancelled"]);
});

test("a reply takes its own job, not an older or running one of the kind", () => {
  const jobs = run([ev(1, 1, 9), ev(2, 1, 9), ev(3, 9, 9, true)]);
  const after = settle(jobs, "pack", "failed", new Set([1]), 5);
  assert.deepEqual(after.map((j) => j.state), ["running", "running", "failed"]);
  assert.equal(settle(jobs, "export", "failed", none, 5), jobs);
});
