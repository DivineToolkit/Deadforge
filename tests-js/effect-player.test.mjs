import test from "node:test";
import assert from "node:assert/strict";
import { Player } from "../src/effects/player.ts";

const settle = () => new Promise((r) => setImmediate(r));

/** A backend whose effect ends at `end`; `most` frames fit in a reply. */
function backend(end = Infinity, most = 64) {
  const b = { asked: [], generation: 0 };
  b.fetch = async (from, count) => {
    b.asked.push([from, count]);
    const generation = b.generation;
    const frames = Array.from({ length: Math.min(count, most) }, (_, i) => ({ tick: from + i, time: (from + i) / 60, alive: 1, finished: from + i >= end, batches: [] }));
    return { generation, frames };
  };
  return b;
}
async function run(p, seconds, each = 1 / 60) {
  const seen = [];
  for (let t = 0; t < seconds; t += each) {
    if (p.advance(each)) seen.push(p.frame.tick);
    await settle();
  }
  return seen;
}

test("every step is shown in order at the effect's own rate", async () => {
  const p = new Player(backend().fetch);
  const seen = await run(p, 1);
  assert.ok(seen.length > 50, `${seen.length}`);
  seen.forEach((t, i) => i && assert.equal(t, seen[i - 1] + 1));
  assert.equal(p.slow, false);
});

test("half speed shows half the steps", async () => {
  const p = new Player(backend().fetch);
  p.speed = 0.5;
  await run(p, 1);
  assert.ok(Math.abs(p.tick - 30) <= 2, `${p.tick}`);
});

test("short replies leave no hole", async () => {
  const p = new Player(backend(Infinity, 1).fetch);
  const seen = await run(p, 0.5);
  seen.forEach((t, i) => i && assert.equal(t, seen[i - 1] + 1));
  assert.ok(seen.length > 20, `${seen.length}`);
});

test("an effect that ends rests and starts over", async () => {
  const p = new Player(backend(10).fetch);
  const seen = await run(p, 1.2);
  assert.equal(Math.max(...seen), 10);
  assert.ok(seen.indexOf(0, 5) > 0, `${seen}`);
});

test("a slow simulation is told, and nothing is skipped", async () => {
  const waiting = [];
  const b = backend(Infinity, 1);
  const p = new Player((from, count) => new Promise((r) => waiting.push(async () => r(await b.fetch(from, count)))));
  const seen = [];
  for (let i = 0; i < 400; i++) {
    if (p.advance(1 / 60)) seen.push(p.frame.tick);
    if (i % 8 === 0) await waiting.shift()?.();
    await settle();
  }
  assert.equal(p.slow, true);
  assert.ok(seen.length > 20, `${seen.length}`);
  seen.forEach((t, i) => i && assert.equal(t, seen[i - 1] + 1));
});

test("a reply that comes after a later one does not hold the picture", async () => {
  const b = backend();
  const p = new Player(b.fetch);
  await run(p, 0.1);
  b.generation = 2;
  p.changed(2, 10);
  p.changed(1, 0);
  assert.equal(p.generation, 2);
  await run(p, 0.2);
  assert.ok(p.tick > 10 && !p.waits, `${p.tick}`);
  assert.equal(p.fault, null);
});

test("frames of an older cast are not shown", async () => {
  const b = backend();
  const p = new Player(b.fetch);
  p.advance(1 / 60);
  b.generation = 1;
  p.changed(1, 0);
  await settle();
  p.advance(1 / 60);
  assert.equal(p.frame.tick, 0);
  assert.equal(p.fault, null);
});

test("frames that carry an older number are left out, even when they were asked for after the change", async () => {
  const b = backend();
  const p = new Player(b.fetch);
  b.generation = 1;
  p.changed(2, 0);
  await run(p, 0.2);
  assert.equal(p.frame, null);
});

test("a changed effect plays from its start, also when it was paused late", async () => {
  const b = backend();
  const p = new Player(b.fetch);
  p.seek(50_000);
  await run(p, 0.1);
  p.playing = false;
  [b.asked, b.generation] = [[], 1];
  p.again(1);
  const seen = await run(p, 0.2);
  assert.deepEqual([seen[0], p.playing, p.fault], [0, true, null]);
  assert.ok(b.asked.every(([from]) => from < 100), "nothing is caught up with");
});

test("stepping stops the clock and moves one frame either way", async () => {
  const p = new Player(backend().fetch);
  await run(p, 0.2);
  const at = p.tick;
  for (const [by, to] of [[1, at + 1], [-1, at], [-1, at - 1]]) {
    p.step(by);
    await settle();
    assert.equal(p.advance(1 / 60), true, "the page draws it");
    assert.equal(p.frame.tick, to);
  }
  assert.equal(p.playing, false);
});

test("a fault of the backend stops the player and is kept for the page", async () => {
  const p = new Player(async () => {
    throw "The simulation stopped.";
  });
  await run(p, 0.1);
  assert.equal(p.fault, "The simulation stopped.");
});
