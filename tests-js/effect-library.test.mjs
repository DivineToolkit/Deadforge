import test from "node:test";
import assert from "node:assert/strict";
import { clipTicks } from "../src/effects/clip.ts";
import { ANY, emitters, findEmitters, shownTiles } from "../src/effects/library.ts";
import { lookText, pointsText, useName, usesText } from "../src/effects/look.ts";
import { changedFiles, overLimit, touched } from "../src/effects/stale.ts";
import { readText } from "../src/effects/tree.ts";
import { alsoIn, choicesOf, comesText, endText, fixText, goesOnText, idOf, lateText, needText, placeOf, remarksOf, staysOn } from "../src/effect-edit/copying.ts";

const look = (more = {}) => ({ kinds: ["sprites"], glows: false, burst: true, stream: false, endless: false, moves: false, life: null, uses: [], points: [], ...more });
const known = (path, more = {}) => [path, { classes: [], plays: "fully", parents: [], look: look(), alike: path, ...more }];

test("an emitter is told in words", () => {
  assert.equal(lookText(look({ glows: true, life: [0.25, 0.6] })), "Glowing sprites in a burst, each lives 0.25 to 0.6 s");
  assert.equal(lookText(look({ kinds: ["ropes", "lights"], burst: false, stream: true, endless: true, life: [2, 2] })), "Ropes and beams and lights in a stream without an end, each lives 2 s");
  assert.equal(lookText(look({ kinds: [] })), "Draws nothing itself");
  assert.equal(useName("materials/particle/beam_01.vtex"), "beam 01");
  assert.equal(useName("materials/particle/particle_heroring_bad.vtex"), "particle_heroring_bad", "the file's own name, not an opinion");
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

test("the library finds a renamed hero by the game's name too", () => {
  const renamed = files.map((f) => (f.hero === "Abrams" ? { ...f, hero: "Bully", also: "Abrams atlas" } : f));
  const of = (search) => findEmitters(emitters(renamed, index), { ...ANY, search }).map((e) => e.path);
  assert.deepEqual(["abrams", "atlas", "bully"].map(of), Array(3).fill([files[1].path]));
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

const need = (more = {}) => ({ point: 5, is_value: true, is_color: false, reads: [true, false, false], code: null, by: [["C_OP_ContinuousEmitter", "m_flEmissionDuration"]], host: null, clash: false, was_set: false, others: [0, 3], fixed: [100, 0, 0], filed: true, far_end: false, best: { fix: "same" }, ...more });

test("the sheet says what becomes of each control point", () => {
  const same = { fix: "same" };
  assert.deepEqual([fixText(need(), same, "hat").ok, fixText(need({ host: "set" }), same, "hat").ok, fixText(need({ host: "given" }), same, "hat").ok], [false, true, true]);
  assert.match(fixText(need({ was_set: true }), same, "hat").text, /the emitter above it sets this point/);
  const [guess, here] = [{ fix: "fixed", value: [100, 0, 0] }, { fix: "fixed", value: [0, 0, 0] }];
  assert.deepEqual([fixText(need(), guess, "hat").ok, fixText(need({ filed: false }), guess, "hat").ok, fixText(need({ filed: false }), here, "hat").ok], [true, false, true]);
  assert.equal(fixText(need({ filed: false, is_color: true }), guess, "hat").ok, true);
  const place = need({ is_value: false, ends: [0] });
  assert.match(fixText(place, { fix: "fixed", value: [-1, -1, -1] }, "hat").text, /only 1\.7 inches from the place of the effect, .* almost no length/);
  for (const x of [-500, 150, 20]) assert.equal(fixText(place, { fix: "fixed", value: [x, 0, 0] }, "hat").ok, true);
  assert.match(fixText(place, here, "hat").text, /beam or chain between them has no length/);
  assert.match(fixText({ ...place, flies: true }, here, "hat").text, /same place as the place of the effect, so the particles that fly between them have no way to go and may not show/);
  assert.match(fixText({ ...place, flies: true }, { fix: "fixed", value: [3, 0, 0] }, "hat").text, /only 3 inches .* almost no way to go/);
  assert.deepEqual([fixText(place, here, "hat").ok, fixText(place, guess, "hat").ok, fixText({ ...place, ends: [] }, here, "hat").ok], [false, true, true]);
  assert.match(fixText(need({ clash: true }), same, "hat").text, /“hat” has something else than numbers at this point/);
  assert.match(fixText(need(), { fix: "renumber", to: 3 }, "hat").text, /control point 3 of “hat”/);
  assert.deepEqual(choicesOf(need()).map((c) => c.id), ["same", "fixed", "to 0", "to 3"]);
  assert.deepEqual(choicesOf(need({ fixed: null, others: [] })).map((c) => c.id), ["same"]);
  for (const c of choicesOf(need())) assert.equal(idOf(c.fix), c.id);
  assert.equal(needText(need()), "a number, for “Emits for” of “Steady stream”");
  assert.equal(needText(need({ is_value: false, by: [["C_OP_PositionLock", "m_TransformInput"]] })), "a place, for “Move along with a point”");
});

test("the length of a beam is that between its own ends", () => {
  const [one, two] = [need({ point: 1, is_value: false, ends: [2] }), need({ point: 2, is_value: false, ends: [1] })];
  const at = (x) => ({ fix: "fixed", value: [x, 0, 0] });
  const ok = (a, b) => [fixText(one, a, "hat", { 1: a, 2: b }).ok, fixText(two, b, "hat", { 1: a, 2: b }).ok];
  // A muzzle near the effect with its target far away, and the other way round.
  assert.deepEqual([ok(at(5), at(500)), ok(at(500), at(5))], [[true, true], [true, true]]);
  assert.deepEqual([ok(at(100), at(100)), ok(at(100), at(110))], [[false, false], [false, false]]);
  assert.match(fixText(one, at(100), "hat", { 1: at(100), 2: at(100) }).text, /same place as control point 2/);
  // Where the game puts the other end nobody knows here.
  assert.equal(fixText(one, at(100), "hat", { 1: at(100), 2: { fix: "same" } }).ok, true);
  assert.deepEqual([placeOf(2, { 2: { fix: "renumber", to: 0 } }), placeOf(2, { 2: { fix: "renumber", to: 3 } })], [[0, 0, 0], null]);
});

test("the sheet says what comes along", () => {
  assert.equal(comesText({ files: ["a"], uses: [] }), "This emitter, with a file of its own.");
  assert.equal(comesText({ files: ["a", "b", "c"], uses: ["m/x.vtex"] }), "This emitter and 2 it starts, each with a file of its own. It keeps its textures and models: x.");
  const plan = { files: [], uses: [], gone: [], needs: [], delay: 0.5, end_cap: true, host_ends: 1.5, lasts: true, end: null, reads_parent: true, on_model: false, draws_nothing: false, of_mod: false };
  assert.equal(remarksOf(plan, "hat").length, 2);
  const end = { seconds: 1.5, way: "fade" };
  assert.deepEqual([staysOn(plan, false), staysOn({ ...plan, host_ends: null }, false), staysOn({ ...plan, host_ends: null }, true), staysOn({ ...plan, lasts: false }, true)], [true, false, true, false]);
  assert.match(endText(plan, null, "hat").text, /nothing safe ends it/);
  assert.match(endText({ end: null, end_fault: { said: "No end could be made for it. Why." } }, null, "hat").text, /^No end could be made for it\. Why\. In the game it may stay after “hat”/);
  const late = (more, atEnd = false) => lateText({ ends: 11.4, host_ends: 1.5, delay: 0.5, ...more }, atEnd, "hat");
  assert.match(late({}), /ends by itself, about 10 s after “hat” is over/);
  assert.match(late({}, true), /about 11 s after/);
  assert.deepEqual([late({ ends: 2 }), late({ ends: null }), late({ host_ends: null })], [null, null, null]);
  const on = (more, atEnd = false) => goesOnText({ lasts: true, host_ends: null, host_known: false, ...more }, atEnd, "hat");
  assert.match(on({}), /never ends by itself\. “hat” shows nothing here yet/);
  assert.match(on({ host_known: true }), /neither does “hat”/);
  assert.equal(on({ end_fault: { said: "No end could be made for it. Why." } }), "No end could be made for it. Why. Whether it ends by itself cannot be told.");
  assert.deepEqual([on({ lasts: false }), on({ host_ends: 1.5 }), on({}, true)], [null, null, null]);
  assert.deepEqual([endText({ end }, end, "hat").ok, endText({ end }, null, "hat").ok], [true, false]);
  assert.match(endText({ end }, { ...end, way: "cut" }, "hat").text, /all go at once/);
  // The end stops every emitter of the copy, not only the endless one.
  for (const way of ["fade", "clear", "cut"]) assert.match(endText({ end }, { ...end, way }, "hat").text, /also what would have (stopped|ended) by itself later/);
  assert.match(remarksOf({ ...plan, of_mod: true }, "hat")[2], /ask them before you share/);
  assert.equal(alsoIn([], "hat"), null);
  assert.equal(alsoIn(["particles/a.vpcf_c", "particles/b.vpcf_c"], "hat"), "“hat” also plays in a, b. The copy shows there as well.");
  assert.deepEqual(remarksOf({ ...plan, delay: 0, end_cap: false, reads_parent: false }, "hat"), []);
  assert.match(remarksOf({ ...plan, gone: ["m/my_glow.vtex"] }, "hat")[0], /nor your mod has my glow\. What draws with it/);
});

test("an edit makes old the pictures of what it changed and what starts that, and no others", () => {
  const start = { "a.vpcf_c": 1, "s.vsnd_c": 5 };
  assert.deepEqual(changedFiles(start, { ...start }), []);
  assert.deepEqual(changedFiles(start, { "a.vpcf_c": 2, "b.vpcf_c": 1 }), ["a.vpcf_c", "s.vsnd_c", "b.vpcf_c"]);
  const parents = new Map([["a.vpcf_c", { parents: ["up.vpcf_c"] }], ["up.vpcf_c", { parents: ["top.vpcf_c", "a.vpcf_c"] }]]);
  assert.deepEqual([...touched(["a.vpcf_c", "s.vsnd_c"], parents)], ["a.vpcf_c", "up.vpcf_c", "top.vpcf_c"]);
  assert.equal(touched(["a.vpcf_c", "glow.vtex_c"], parents), null);
  assert.equal(touched(["a.vpcf_c"], null), null);
  assert.equal(readText([4200, 18022]), " 4,200 of 18,022");
  assert.equal(readText(null), "");
  assert.deepEqual(overLimit(["a", "b", "c", "d"], 2, (k) => k === "a"), ["b", "c"]);
  assert.deepEqual(overLimit(["a", "b"], 2, () => false), []);
});
