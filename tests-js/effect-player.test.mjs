import test from "node:test";
import assert from "node:assert/strict";
import { Player, sliderEnd } from "../src/effects/player.ts";
import { enter, follow, momentOf } from "../src/effects/change.ts";

const settle = () => new Promise((r) => setImmediate(r));

/** A backend whose effect ends at `end`; `most` frames fit in a reply. */
function backend(end = Infinity, most = 64) {
  const b = { asked: [], generation: 0, stale: false };
  b.fetch = async (from, count) => {
    b.asked.push([from, count]);
    const generation = b.generation;
    const frames = Array.from({ length: Math.min(count, most) }, (_, i) => ({ tick: from + i, time: (from + i) / 60, alive: 1, finished: from + i >= end, batches: [] }));
    return { generation, stale: b.stale, frames };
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

test("an effect that plays once stops at its end and plays again when asked or changed", async () => {
  const b = backend(10);
  const p = new Player(b.fetch);
  p.loop = false;
  const seen = await run(p, 1.2);
  assert.deepEqual([seen.at(-1), seen.filter((t) => !t).length, p.playing, p.ended], [10, 1, false, true]);
  p.restart();
  assert.deepEqual([p.playing, p.ended], [true, false], "nothing says that it has ended while it plays");
  assert.equal((await run(p, 1.2)).at(-1), 10);
  // Seen from the start, or an edit would show nothing.
  const was = momentOf(p, { most_drawn: 1 });
  assert.deepEqual([was.shown, was.playing], [0, true]);
  await follow(p, undefined, answers(b, 4000), always);
  const after = await run(p, 1.2);
  assert.deepEqual([after[0], after.at(-1), p.ended], [0, 10, true]);
  // One that is paused before its end stays so.
  p.step(-4);
  await run(p, 0.1);
  p.restart();
  await run(p, 0.1);
  assert.deepEqual([p.tick, p.playing, p.ended], [0, false, false]);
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

const always = () => true;
/** The backend's answer to a change: it catches up with at most `most` frames. */
const answers = (b, most, rate = 60) => async (shown) => {
  const tick = Math.round(shown * rate);
  return { generation: ++b.generation, tick: tick > most ? 0 : tick, caught_up: tick <= most };
};
/** A stage that writes down what is done to it. */
const stage = () => {
  const s = { did: [] };
  return Object.assign(s, { load: () => s.did.push("load"), aim: () => s.did.push("aim"), show: (f) => s.did.push(f && f.tick) });
};

test("a change goes on from the moment shown, the old picture until then", async () => {
  const b = backend();
  const p = new Player(b.fetch);
  p.seek(90);
  await run(p, 0.1);
  p.playing = false;
  const [at, before] = [p.tick, p.frame];
  assert.equal(await follow(p, undefined, answers(b, 4000), always), true);
  assert.equal(p.frame, before);
  assert.deepEqual([(await run(p, 0.2))[0], p.tick, p.playing], [at, at, false]);
  // The same moment at another rate.
  assert.equal(await follow(p, 120, answers(b, 4000, 120), always), true);
  await run(p, 0.1);
  assert.deepEqual([p.tick, p.frame.tick, p.rate], [at * 2, at * 2, 120]);
});

test("a change too far on plays from the start, also when it was paused", async () => {
  const b = backend();
  const p = new Player(b.fetch);
  p.seek(50_000);
  await run(p, 0.1);
  p.playing = false;
  b.asked = [];
  assert.equal(await follow(p, undefined, answers(b, 4000), always), false);
  assert.deepEqual([(await run(p, 0.2))[0], p.playing, p.fault], [0, true, null]);
  assert.ok(b.asked.every(([from]) => from < 100), "nothing is caught up with");
});

test("only opening an effect moves the view; an edited one shows its first frame at once", async () => {
  const b = backend();
  const old = new Player(b.fetch);
  let s = stage();
  assert.equal(await enter(s, old, null, null, assert.fail, settle, always), true);
  assert.deepEqual(s.did, ["load", "aim"]);
  old.seek(90);
  await run(old, 0.1);
  old.playing = false;
  const was = momentOf(old, { most_drawn: 1 });
  for (const [most, first, playing] of [[4000, old.tick, false], [10, 0, true]]) {
    const p = new Player(b.fetch);
    const send = answers(b, most);
    s = stage();
    assert.equal(await enter(s, p, null, was, (w) => send(w.shown), settle, always), first > 0);
    assert.deepEqual([s.did, p.playing], [["load", first], playing]);
  }
  // The view on an empty effect says nothing of where the first emitter is seen.
  const [none, ring] = [{ most_drawn: 0, distance: 200 }, { most_drawn: 2, distance: 955 }];
  for (const [before, after, did] of [[none, ring, ["load", "aim", 0]], [null, ring, ["load", "aim", 0]], [ring, ring, ["load", 0]], [none, none, ["load", 0]]]) {
    s = stage();
    await enter(s, new Player(b.fetch), after, momentOf(old, before), (w) => answers(b, 10)(w.shown), settle, always);
    assert.deepEqual(s.did, did);
  }
  // The only part that draws goes off and comes back: the view was chosen by then.
  const off = momentOf(old, none, momentOf(old, ring));
  assert.deepEqual([off.empty, momentOf(old, none, momentOf(old, none)).empty], [false, true]);
  s = stage();
  await enter(s, new Player(b.fetch), ring, off, (w) => answers(b, 10)(w.shown), settle, always);
  assert.deepEqual(s.did, ["load", 0]);
  // Another one was opened meanwhile.
  s = stage();
  await enter(s, new Player(b.fetch), null, was, (w) => answers(b, 4000)(w.shown), settle, () => false);
  assert.deepEqual(s.did, []);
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

test("a paused frame can be asked for once more", async () => {
  const b = backend();
  const p = new Player(b.fetch);
  await run(p, 0.5);
  p.playing = false;
  await run(p, 0.05);
  const [tick, old, asked] = [p.tick, p.frame, b.asked.length];
  p.refresh();
  assert.deepEqual([p.frame, b.asked[asked][0]], [old, tick], "the old one stays meanwhile");
  p.refresh();
  assert.equal(b.asked.filter(([from]) => from === tick).length, 1, "not again while it waits");
  await run(p, 0.05);
  assert.ok(p.tick === tick && p.frame !== old && p.frame.tick === tick && !p.stale);
});

test("what costs too much to play again for another camera stays, and is said", async () => {
  const b = backend();
  let heavy = 0;
  const refuse = () => ((b.stale = true), Promise.resolve({ generation: 0, stale: true, frames: [] }));
  const p = new Player((from, count) => (heavy-- > 0 ? (b.asked.push([from, count]), refuse()) : b.fetch(from, count)));
  await run(p, 0.5);
  p.playing = false;
  await run(p, 0.05);
  const [tick, old] = [p.tick, p.frame];
  heavy = 1;
  p.refresh();
  await run(p, 0.05);
  assert.deepEqual([p.frame, p.stale, p.waits, p.fault], [old, true, false, null]);
  p.playing = true;
  b.asked = [];
  assert.deepEqual((await run(p, 0.05)).slice(0, 2), [tick + 1, tick + 2]);
  assert.ok(b.asked.every(([from]) => from > tick), "nothing is played again");
  heavy = 1;
  p.seek(5);
  await run(p, 0.05);
  assert.deepEqual([p.frame.tick >= 5, p.stale, p.fault], [true, true, null], "a jump asks once more");
  b.stale = false;
  p.seek(3);
  await run(p, 0.05);
  assert.deepEqual([p.frame.tick >= 3, p.stale], [true, false], "that moment was played again for the camera of now");
  p.stale = true;
  p.seek(0);
  assert.ok(!p.stale, "from the start all goes by the camera of now");
  heavy = Infinity;
  await run(p, 1);
  assert.ok(p.fault, "a backend that never gives one is at fault");
});

test("a view that keeps turning after a jump is no fault", async () => {
  const b = backend();
  let [turns, seen, sent, refused] = [0, 0, 0, 0];
  const p = new Player((from, count, again) => {
    if (!again) sent = ++turns;
    if (sent === seen || from > 100) return b.fetch(from, count);
    seen = sent;
    refused++;
    b.stale = true;
    return Promise.resolve({ generation: 0, stale: true, frames: [] });
  });
  p.playing = false;
  for (let n = 1; n < 60; n++) {
    p.seek(n);
    await run(p, 0.1);
    assert.deepEqual([p.frame.tick, p.stale, p.waits, p.fault], [n, true, false, null]);
    p.refresh();
    await run(p, 0.05);
    assert.deepEqual([p.frame.tick, p.stale, p.fault], [n, true, null], "the picture and the note stay");
  }
  assert.ok(refused > 100);
});

test("an end that is found while it plays ends the time slider", async () => {
  const p = new Player(backend(7 * 60).fetch);
  await run(p, 0.5);
  assert.equal(p.over, Infinity);
  p.seek(7 * 60 - 5);
  await run(p, 0.05);
  assert.equal(p.over, 7);
  assert.deepEqual([sliderEnd(p.reached, p.over), sliderEnd(p.reached, p.over, 10)], [7, 7]);
  // Playing from the start does not forget it, another cast does.
  p.seek(0);
  await run(p, 0.1);
  assert.equal(p.over, 7);
  p.changed(0, 0);
  assert.equal(p.over, Infinity);
});

test("without a known end the time slider grows with what was played", async () => {
  assert.deepEqual([0, 9.9, 10, 34].map((s) => sliderEnd(s)), [10, 10, 20, 40]);
  const p = new Player(backend().fetch);
  await run(p, 0.5);
  p.seek(12 * 60);
  await run(p, 0.1);
  p.seek(60);
  await run(p, 0.1);
  assert.ok(p.reached >= 12 && p.reached < 13, `${p.reached}`);
  // It stands still while somebody holds the thumb at its right edge.
  assert.deepEqual([12, 20, 47].map((s) => sliderEnd(s, Infinity, 20)), [20, 20, 20]);
  // Another cast has played nothing yet.
  p.changed(1, 0);
  assert.equal(p.reached, 0);
});
