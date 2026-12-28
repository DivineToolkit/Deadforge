import test from "node:test";
import assert from "node:assert/strict";
import { countGrades, Grades, moved, touched } from "../src/effects/grades.ts";

const known = new Map(Object.entries({ a: ["partly"], b: ["alike"], c: ["fully", "a"], d: ["alike", "c"], e: ["alike"] }).map(([p, [plays, ...parents]]) => [p, { plays, parents }]));
/** An effect as the backend tells of it, as far as a grade needs. */
const info = (more) => ({ members: [], part: [], renderers: [], missing: [], lowered: [], unproven: [], system: [], points: [], stand: { follows: false, classes: [] }, table: { state: "verified" }, probe: null, exact: false, unstarted: false, ...more });
const paths = [...known.keys()];

test("every effect is graded once, those that may be exact first", async () => {
  const asked = [];
  const g = new Grades(async (all) => (asked.push(...all), all.map(({ path }) => (path === "c" ? null : ({ b: info({ exact: true }), d: info({ unstarted: true }) })[path] ?? info({ missing: ["x"] })))));
  let steps = 0;
  g.subscribe(() => steps++);
  await g.run(paths, known, (p) => known.get(p).parents);
  assert.deepEqual(asked.map((a) => a.path), ["b", "d", "e", "c", "a"]);
  assert.deepEqual(asked.find((a) => a.path === "d").homes, ["c"]);
  assert.deepEqual(countGrades(paths, g.of), { all: 5, exact: 1, close: 0, not: 2, sound: 0, unused: 1, shut: 1 }, "one that does not open is no difference from the game");
  assert.ok(steps >= 3 && !g.isRunning);
  await g.run(paths, known, () => []);
  assert.equal(asked.length, 5, "none is played again");
  g.forget(new Set(["b"]));
  assert.deepEqual([g.of.size, g.of.has("b")], [4, false]);
});

test("an edit that gives an effect other homes has it graded again", () => {
  const of = (homes) => new Map(Object.entries(homes).map(([p, homes]) => [p, { homes }]));
  const before = of({ a: [], b: ["a"], c: ["a", "b"] });
  assert.deepEqual(moved(before, of({ a: [], b: [], c: ["a", "b"], d: [] })), ["b", "d"]);
  assert.deepEqual([moved(before, before), moved(null, before)], [[], []]);
});

test("grading stops, says a fault, and goes on", async () => {
  let answer;
  const asked = [];
  const g = new Grades((all) => (asked.push(all.length), all.length ? new Promise((r, no) => (answer = { r, no })) : Promise.resolve([])));
  const first = g.run(["b"], known, () => []);
  g.stop();
  assert.deepEqual(asked, [1, 0], "the backend is told to stop");
  answer.r([info({ exact: true })]);
  await first;
  assert.deepEqual([g.of.size, g.isRunning], [0, false], "what comes after the stop does not count");
  const second = g.run(["b"], known, () => []);
  assert.equal(g.isRunning, true);
  answer.no("no scripts");
  await second;
  assert.deepEqual([g.fault, g.isRunning], ["no scripts", false]);
});

test("an edit while it grades asks for nothing twice at once", async () => {
  const asked = [];
  const g = new Grades((all) => new Promise((r) => asked.push({ all: all.map((a) => a.path), r: () => r(all.map(() => info({ exact: true }))) })));
  const settled = () => new Promise((r) => setTimeout(r));
  const many = [...paths, ...Array.from({ length: 50 }, (_, i) => `x${i}`)];
  const whole = g.run(many, known, () => []);
  for (let i = 0; i < 3; i++) {
    g.forget(new Set(["b"]));
    assert.equal(g.run(many, known, () => []), whole, "the same one goes on");
  }
  assert.deepEqual([asked.length, g.isRunning], [1, true]);
  asked[0].r();
  await settled();
  assert.deepEqual([g.of.size, g.of.has("b")], [47, false], "what the edit did not touch counts");
  assert.ok(asked[1].all.includes("b"));
  asked[1].r();
  await whole;
  assert.deepEqual([asked.length, g.of.size, g.isRunning], [2, 55, false]);
});

test("the time left goes by the last batches", async () => {
  let now = 0;
  const told = [];
  const g = new Grades(async (all) => ((now += now < 60 ? 6 : 12), all.map(() => null)), () => now);
  g.subscribe(() => told.push(g.time()));
  await g.run(Array.from({ length: 4800 }, (_, i) => `x${i}`), known, () => []);
  assert.deepEqual(told.slice(0, 6), Array(6).fill(null), "not after a few");
  assert.deepEqual(told[6], { least: 9, most: 10 }, "94 batches of 6 seconds");
  assert.deepEqual(told[70], { least: 6, most: 6 }, "30 of 12 seconds");
  assert.equal(told.at(-1), null);
});

test("an edit touches what starts the file and all that those start", () => {
  assert.deepEqual([...touched(["c"], known)].sort(), ["a", "c", "d"]);
  assert.deepEqual([...touched(["new"], known)], ["new"]);
});
