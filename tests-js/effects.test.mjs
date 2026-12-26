import test from "node:test";
import assert from "node:assert/strict";
import { changesNothing } from "../src/vfx/color.ts";
import { firstHero, madeText, nextStep, withChanged } from "../src/vfx/effectList.ts";
import { loadLayers } from "../src/vfx/layers.ts";

test("only sliders at their start change nothing", () => {
  const shift = (o) => changesNothing({ mode: "shift", t: { hue: 0, sat: 1, val: 1, ...o } });
  assert.deepEqual([shift({}), shift({ hue: 1 }), shift({ sat: 0.9 }), shift({ val: 1.1 })], [true, false, false, false]);
  assert.equal(changesNothing({ mode: "pick", color: [0, 0, 0], keepBrightness: true }), false);
});

test("the empty page says the step that is missing", () => {
  const say = (o) => nextStep({ files: 0, heroes: 0, withGame: true, ...o });
  assert.match(say({}), /^Pick a hero/);
  assert.match(say({ heroes: 1 }), /another hero/);
  assert.match(say({ withGame: false }), /include the hero's effects from the game/);
  assert.match(say({ files: 3, withGame: false }), /^Pick an effect/);
});

test("the originals are read again after the effect editor changed something, not after a recolor", () => {
  assert.equal(madeText([{ path: "a", own: 1, changed: 1 }, { path: "b" }]), madeText([{ path: "a", own: 1, changed: 5 }]));
  assert.notEqual(madeText([{ path: "a", own: 1 }]), madeText([{ path: "a", own: 2 }]));
  assert.notEqual(madeText([]), madeText([{ path: "a", own: 0 }]));
});

test("changed effects are listed while no hero is chosen", () => {
  const row = { path: "a", size: 9, origin: "mod", hero: null, colors: 2, error: null };
  assert.deepEqual(withChanged([row], [], ["a", "b"]).map((r) => r.path), ["a", "b"]);
  assert.deepEqual(withChanged([row], ["haze"], ["a", "b"]), [row]);
  // Copies are the mod's own, whatever hero is chosen, and go with their edit.
  const copy = { ...row, path: "particles/deadforge/x/y/z.vpcf_c", only_edit: true };
  assert.deepEqual(withChanged([row, copy], ["haze"], [copy.path]), [row, copy]);
  assert.deepEqual(withChanged([row, copy], [], []), [row]);
  assert.deepEqual(withChanged([row], ["haze"], [copy.path]).map((r) => r.path), ["a", copy.path]);
});

test("child effects that cannot be read are counted, once each", async () => {
  const tree = { root: ["a", "bad"], a: ["bad", "gone", "root"], gone: null };
  const read = async (p) => {
    if (!tree[p]) throw "no";
    return { children: tree[p].map((path) => ({ path, delay: 1 })) };
  };
  const { layers, unread } = await loadLayers("root", read);
  assert.deepEqual(layers.map((l) => [l.path, l.delay, l.parent]), [["root", 0, -1], ["a", 1, 0]]);
  assert.equal(unread, 2);
  await assert.rejects(loadLayers("bad", read), (e) => e === "no");
});

test("the game itself starts with one hero, never all of them", () => {
  const game = { whole_game: true, heroes: [], all_heroes: ["astro", "haze"] };
  assert.equal(firstHero(game, null), "astro");
  assert.equal(firstHero(game, "haze"), "haze");
  assert.equal(firstHero({ ...game, whole_game: false }, null), null);
  assert.equal(firstHero({ ...game, heroes: ["haze"] }, null), null);
});
