import test from "node:test";
import assert from "node:assert/strict";
import { here, lineOf, noteOf, PAUSED, Watch } from "../src/vfx/notes.ts";

const list = (name, cls) => ({ key: name, name, parts: [{ index: 0, class: cls, state: "exact", reasons: [], runs: "always", settings: [] }] });
const member = (more = {}) => ({ path: "a", place: [], delay: 0, at_end: false, lists: [list("Emitters", "C_OP_InstantaneousEmitter"), list("Renderers", "C_OP_RenderSprites")], ...more });
const probe = { most_drawn: 0, broken: false, reach: 50, fits: 100, distance: 100 };
const info = (more = {}) => ({ session: 1, probe, points: [], part: [], members: [member()], on_hero: false, hero: null, ...more });
const none = (more) => noteOf(info(more)).none;

test("an effect that shows nothing always says why, and names no control the page lacks", () => {
  const point = { point: 3, from: "open", is_value: true, is_place: false };
  assert.match(none({ points: [point] }), /wait for the ability, which sets control point 3/);
  assert.match(none({ on_hero: true }), /plays on a hero, and nobody stands here\. The Effects page/);
  assert.match(none({ members: [member({ lists: [] })] }), /None of its systems draws anything/);
  assert.match(none({ members: [member({ at_end: true })] }), /belongs to its ending\. The Effects page/);
  assert.match(none({ members: [member({ delay: 8 })] }), /only after 8 s: let it play\.$/);
  assert.match(none({ probe: { ...probe, broken: true }, points: [point] }), /Some particles are left out/);
  assert.match(none({}), /Nothing is drawn in the first seconds/);
  for (const more of [{ points: [point] }, { on_hero: true }, { members: [member({ at_end: true })] }, { members: [member({ delay: 8 })] }]) assert.doesNotMatch(none(more), /on the right|Press|slider/);
});

test("one that is seen only from far away or is tiny says so", () => {
  const far = noteOf(info({ probe: { ...probe, most_drawn: 3, distance: 12600 } }));
  assert.equal(far.none, null);
  assert.match(far.hard, /seen from about 320 m/);
  const tiny = noteOf(info({ probe: { ...probe, most_drawn: 3, reach: 1 }, points: [{ point: 1, from: "open", is_value: true }] }));
  assert.match(tiny.hard, /^It is tiny here\./);
  assert.doesNotMatch(tiny.hard, /on the right/);
  assert.deepEqual(noteOf(info({ probe: { ...probe, most_drawn: 3 } })), { none: null, hard: null });
});

test("a picture that stays empty after its effect says so, and one that is drawn late loses its reason", () => {
  const frame = (count) => ({ batches: [{ count }], cables: [], models: [], decals: [], lights: [] });
  const w = new Watch();
  assert.equal(w.see(frame(2), 5), false);
  assert.equal(w.see(frame(0), 0.5), false, "the short rest before it starts over");
  assert.equal(w.see(frame(0), 0.6), true);
  assert.equal(w.see(frame(1), 0.1), false);
  assert.equal(lineOf({ none: null, hard: null }, true), PAUSED);
  assert.equal(lineOf({ none: "why", hard: null }, true), "why");
  assert.equal(lineOf({ none: "why", hard: null }, false), null);
  assert.equal(here("It is so. Try it."), "It is so. Try it.");
});
