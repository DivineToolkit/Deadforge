import test from "node:test";
import assert from "node:assert/strict";
import { clipTicks } from "../src/effects/clip.ts";
import { ANY, emitters, findEmitters, shownTiles } from "../src/effects/library.ts";
import { lookText, pointsText, useName, usesText } from "../src/effects/look.ts";
import { choicesOf, comesText, fixText, idOf, needText, remarksOf } from "../src/effect-edit/copying.ts";

const look = (more = {}) => ({ kinds: ["sprites"], glows: false, burst: true, stream: false, endless: false, moves: false, life: null, uses: [], points: [], ...more });
const known = (path, more = {}) => [path, { classes: [], plays: "fully", parents: [], look: look(), alike: path, ...more }];

test("an emitter is told in words", () => {
  assert.equal(lookText(look({ glows: true, life: [0.25, 0.6] })), "Glowing sprites in a burst, each lives 0.25 to 0.6 s");
  assert.equal(lookText(look({ kinds: ["ropes", "lights"], burst: false, stream: true, endless: true, life: [2, 2] })), "Ropes and beams and lights in a stream without an end, each lives 2 s");
  assert.equal(lookText(look({ kinds: [] })), "Draws nothing itself");
  assert.equal(useName("materials/particle/beam_01.vtex"), "beam 01");
  assert.equal(usesText(["a/x_1.vtex", "b/x_1.vtex", "a/y.vmat", "a/z.vmdl"]), "x 1, y and 1 more");
  assert.deepEqual([[], [4], [1, 4]].map(pointsText), ["Works anywhere", "Needs control point 4", "Needs control points 1, 4"]);
});

const files = [
  { path: "particles/mine/beam.vpcf_c", mod: true },
  { path: "particles/a/smoke.vpcf_c", mod: false, hero: "Haze" },
  { path: "particles/b/smoke.vpcf_c", mod: false, hero: "Abrams" },
  { path: "particles/a/helper.vpcf_c", mod: false, hero: "Haze" },
  { path: "particles/b/bomb.vpcf_c", mod: false, hero: "Abrams" },
];
const index = new Map([
  known(files[0].path, { look: look({ kinds: ["ropes"], glows: true, burst: false, stream: true, points: [1], uses: ["materials/lightning.vtex"] }) }),
  known(files[1].path, { alike: files[1].path }),
  known(files[2].path, { alike: files[1].path, parents: [files[4].path] }),
  known(files[3].path, { look: look({ kinds: [] }) }),
  known(files[4].path, { look: look({ kinds: [] }) }),
]);

test("files that hold the same are one emitter with everybody who uses it", () => {
  const all = emitters(files, index);
  assert.deepEqual(all.map((e) => e.files.length), [1, 2, 1, 1]);
  assert.deepEqual([all[1].heroes, all[1].parents], [["Haze", "Abrams"], [files[4].path]]);
});

test("filters and words narrow the library", () => {
  const all = emitters(files, index);
  const paths = (w) => findEmitters(all, { ...ANY, ...w }).map((e) => e.path.split("/").slice(1).join("/").replace(".vpcf_c", ""));
  assert.deepEqual(paths({}), ["a/smoke"], "at first only what works anywhere and draws");
  assert.deepEqual(paths({ anywhere: false }), ["mine/beam", "a/smoke"]);
  assert.deepEqual(paths({ helpers: true }), ["a/smoke", "a/helper", "b/bomb"]);
  assert.deepEqual(paths({ anywhere: false, drawn: "ropes" }), ["mine/beam"]);
  assert.deepEqual(paths({ anywhere: false, glows: true, starts: "stream", search: "LIGHTNING" }), ["mine/beam"]);
  assert.deepEqual([paths({ search: "bomb" }), paths({ hero: "Abrams" }), paths({ starts: "stream" })], [["a/smoke"], ["a/smoke"], []], "by an effect that starts it");
});

test("only the tiles on screen exist", () => {
  assert.deepEqual(shownTiles(100, 700, [172, 176], 0, 400), { across: 4, rows: 25, from: 0, to: 16 });
  assert.deepEqual(shownTiles(100, 700, [172, 176], 1760, 400), { across: 4, rows: 25, from: 36, to: 56 });
  assert.deepEqual(shownTiles(3, 0, [172, 176], 9999, 400), { across: 1, rows: 3, from: 3, to: 3 });
});

test("a small moving picture shows the whole of a short effect and the best part of a long one", () => {
  const short = clipTicks({ ends: 1, best: 10 });
  assert.deepEqual([short.ticks.length, short.ticks[0], short.seconds], [24, 0, 1]);
  assert.ok(short.ticks.at(-1) < 60);
  assert.equal(clipTicks({ ends: null, best: 600 }).ticks[0], 528);
  assert.equal(clipTicks({ ends: 11, best: 650 }).ticks[0], 516, "not past its end");
  assert.ok(clipTicks({ ends: 0, best: 0 }).ticks.every((t, i, all) => i === 0 || t > all[i - 1]));
});

const need = (more = {}) => ({ point: 5, is_value: true, is_color: false, reads: [true, false, false], code: null, by: [["C_OP_ContinuousEmitter", "m_flEmissionDuration"]], host: null, was_set: false, others: [0, 3], fixed: [100, 0, 0], best: { fix: "same" }, ...more });

test("the sheet says what becomes of each control point", () => {
  const same = { fix: "same" };
  assert.deepEqual([fixText(need(), same, "hat").ok, fixText(need({ host: "set" }), same, "hat").ok, fixText(need({ host: "given" }), same, "hat").ok], [false, true, true]);
  assert.match(fixText(need({ was_set: true }), same, "hat").text, /the emitter above it sets this point/);
  assert.match(fixText(need(), { fix: "renumber", to: 3 }, "hat").text, /control point 3 of “hat”/);
  assert.deepEqual(choicesOf(need()).map((c) => c.id), ["same", "fixed", "to 0", "to 3"]);
  assert.deepEqual(choicesOf(need({ fixed: null, others: [] })).map((c) => c.id), ["same"]);
  for (const c of choicesOf(need())) assert.equal(idOf(c.fix), c.id);
  assert.equal(needText(need()), "a number, for “Emits for” of “Steady stream”");
  assert.equal(needText(need({ is_value: false, by: [["C_OP_PositionLock", "m_TransformInput"]] })), "a place, for “Move along with a point”");
});

test("the sheet says what comes along", () => {
  assert.equal(comesText({ files: ["a"], uses: [] }), "This emitter, with a file of its own.");
  assert.equal(comesText({ files: ["a", "b", "c"], uses: ["m/x.vtex"] }), "This emitter and 2 it starts, each with a file of its own. It keeps its textures and models: x.");
  const plan = { files: [], uses: [], needs: [], delay: 0.5, end_cap: true, reads_parent: true, on_model: false, draws_nothing: false };
  assert.equal(remarksOf(plan, "hat").length, 3);
  assert.deepEqual(remarksOf({ ...plan, delay: 0, end_cap: false, reads_parent: false }, "hat"), []);
});
