import test from "node:test";
import assert from "node:assert/strict";
import { countGrades, Grades, touched } from "../src/effects/grades.ts";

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

test("grading stops, says a fault, and goes on", async () => {
  let answer;
  const g = new Grades(() => new Promise((r, no) => (answer = { r, no })));
  const first = g.run(["b"], known, () => []);
  g.stop();
  answer.r([info({ exact: true })]);
  await first;
  assert.deepEqual([g.of.size, g.isRunning], [0, false], "what comes after the stop does not count");
  const second = g.run(["b"], known, () => []);
  assert.equal(g.isRunning, true);
  answer.no("no scripts");
  await second;
  assert.deepEqual([g.fault, g.isRunning], ["no scripts", false]);
});

test("an edit touches what starts the file and all that those start", () => {
  assert.deepEqual([...touched(["c"], known)].sort(), ["a", "c", "d"]);
  assert.deepEqual([...touched(["new"], known)], ["new"]);
});
