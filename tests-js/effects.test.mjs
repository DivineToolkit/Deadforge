import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { changesNothing } from "../src/vfx/color.ts";
import { endsLine, filesHere, firstHero, hiddenOf, madeText, nextStep, noColors, withChanged } from "../src/vfx/effectList.ts";

test("only sliders at their start change nothing", () => {
  const shift = (o) => changesNothing({ mode: "shift", t: { hue: 0, sat: 1, val: 1, ...o } });
  assert.deepEqual([shift({}), shift({ hue: 1 }), shift({ sat: 0.9 }), shift({ val: 1.1 })], [true, false, false, false]);
  assert.equal(changesNothing({ mode: "pick", color: [0, 0, 0], keepBrightness: true }), false);
});

test("nothing is changed until the files of the effect that is open are known", () => {
  const of = (key, paths) => ({ key, paths, drawn: paths, unread: 0 });
  const old = of("1 old", ["old", "old_child"]);
  assert.deepEqual(filesHere("old", "1 old", old), ["old", "old_child"]);
  assert.equal(filesHere("new", "1 new", old), null, "right after the switch the files are still those of the old one");
  assert.equal(filesHere("old", "2 old", old), null, "the same effect of another mod may start others");
  assert.equal(filesHere("new", "1 new", null), null);
  assert.deepEqual(filesHere("new", "1 new", of("1 new", [])), ["new"], "one that cannot be previewed is still its own file");
  assert.deepEqual(filesHere(null, "", old), []);
});

test("an effect is called hidden only when nothing of it is drawn in the game", () => {
  const edits = new Map([["parent", { hidden: true }], ["child", { hidden: false }]]);
  assert.equal(hiddenOf(["parent"], edits), "all");
  assert.equal(hiddenOf(["parent", "child"], edits), "some", "the child was shown again on its own page");
  assert.equal(hiddenOf(["parent", "never_changed"], edits), "some");
  assert.equal(hiddenOf(["child"], edits), null);
  assert.equal(hiddenOf([], edits), null);
});

test("the page takes the files of an effect only through that check", async () => {
  const page = await readFile(new URL("../src/pages/VfxRecolor.tsx", import.meta.url), "utf8");
  assert.match(page, /const own = file \? filesHere\(file, keyOf\(file, version\), found\)/);
  assert.equal(page.match(/found[!?]?\.paths/g).length, 1, "only the scan of colours reads them otherwise, and keeps whose they are");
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

test("a mod whose effects store no color is told what to do, and that is no error", () => {
  const row = (colors, error = null) => ({ colors, error });
  assert.equal(noColors([]), null);
  assert.equal(noColors([row(0), row(2)]), null);
  assert.deepEqual([noColors([row(0)]).bad, noColors([row(0), row(0)]).bad], [false, false]);
  assert.match(noColors([row(0)]).text, /^The effect of your mod stores no color of its own.*Edit this effect/);
  assert.deepEqual(noColors([row(0), row(null, "bad file")]), { bad: true, text: "1 of 2 could not be read: bad file" });
});

test("the game itself starts with one hero, never all of them", () => {
  const game = { whole_game: true, heroes: [], all_heroes: ["astro", "haze"] };
  assert.equal(firstHero(game, null), "astro");
  assert.equal(firstHero(game, "haze"), "haze");
  assert.equal(firstHero({ ...game, whole_game: false }, null), null);
  assert.equal(firstHero({ ...game, heroes: ["haze"] }, null), null);
});

test("the page says that an ending changes too", () => {
  assert.equal(endsLine(0), null);
  assert.match(endsLine(1), /^1 file of it plays only when the effect ends\. Apply, Hide and Undo change it too/);
  assert.match(endsLine(2), /^2 files of it play only when the effect ends\. Apply, Hide and Undo change them too/);
});
