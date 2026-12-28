import test from "node:test";
import assert from "node:assert/strict";
import { isMade, isShared, othersText, slotNames, standInText, startAt, startersOf, unnamedOf } from "../src/effect-edit/slots.ts";
import { changeText, dropText, dropTitle, deleteText, deleteTitle } from "../src/effect-edit/changes.ts";
import { readIndex } from "../src/effects/tree.ts";

const use = (more = {}) => ({ by: "ice", field: "m_strHitParticle", kind: "hit", ends: "alone", configuration: null, sets: [], whole: false, ...more });
const slot = (more = {}) => ({ path: "particles/a.vpcf_c", use: use(more), others: [], elsewhere: [], alone: [], now: null, missing: false });

test("a place is called by when it plays, and by its field where that says too little", () => {
  const all = [slot(), slot({ kind: "carried", field: "m_BuffParticle" }), slot({ kind: "carried", field: "m_DebuffParticle" }), slot({ kind: "other", field: "m_strChargeUp" })];
  assert.deepEqual(slotNames(all), ["on who is hit", "on somebody (buff particle)", "on somebody (debuff particle)", "when it plays is not known (charge up)"]);
});

test("all that plays the same file is named, or it is said that not all is known", () => {
  const all = (more, starters = []) => othersText({ ...slot(), ...more }, starters, (c) => c.toUpperCase());
  assert.deepEqual(all({}), []);
  assert.deepEqual(all({ others: ["a", "b", "c", "d"] }), ["A, B, C and 1 more play the same file."]);
  assert.deepEqual(all({ others: ["a"], elsewhere: ["modifier_sprint"] }), ["A plays the same file.", "Something else in the game also plays it: modifier sprint."]);
  assert.deepEqual(all({}, ["particles/big_hit.vpcf_c"]), ["Another effect starts it: big hit."]);
  assert.match(all({}, null)[0], /may be missing here/);
  const known = new Map([["a.vpcf_c", { parents: ["b.vpcf_c", "particles/deadforge/x/y/b.vpcf_c"] }]]);
  assert.deepEqual([startersOf("a.vpcf_c", known), startersOf("z.vpcf_c", known), startersOf("a.vpcf_c", null)], [["b.vpcf_c"], [], null]);
  assert.deepEqual([isShared(slot(), []), isShared({ ...slot(), elsewhere: ["x"] }, null), isShared(slot(), ["b"])], [false, true, true]);
});

test("changes made in the place itself are named apart from copies", () => {
  const here = { path: "particles/hat.vpcf_c", changes: 2, look: true, here: true };
  const copy = { path: "particles/deadforge/x/y/mid.vpcf_c", changes: 1, look: false, here: false };
  assert.equal(dropText([here]), "What you did here is lost: “hat” with 2 changes and what the Recolor page did. Undo brings everything back.");
  assert.match(dropText([here, copy]), /^What you did here is lost: “hat” [^.]+\. Your mod has a copy only for this effect: “mid” with 1 change\. It is deleted too\./);
  assert.deepEqual([dropTitle([here, copy]), dropTitle([copy]), dropTitle([copy, copy])], ["Lose your changes?", "Delete the copy too?", "Delete the copies too?"]);
  assert.equal(deleteTitle("particles/deadforge/x/made/walk_ring.vpcf_c"), "Delete “walk ring”?");
  assert.equal(deleteText([here, copy]), "The effect is deleted, with 2 changes and what the Recolor page did. A copy that only this effect starts goes too: “mid” with 1 change. Undo brings everything back.");
  assert.equal(deleteText([copy, copy]).startsWith("The effect is deleted. Copies that only this effect starts go too: “mid”"), true);
});

test("what an effect gets in the place of another is told, good and bad", () => {
  const sets = [{ point: 1, at: [1, null, null], what: "the radius of the ability", sure: true, over: true }];
  const points = [
    { point: 1, is_value: true, given: "fits" },
    { point: 2, is_value: false, given: "fits" },
    { point: 3, is_value: true, given: "other" },
    { point: 4, is_value: false, given: "nothing" },
  ];
  const all = standInText({ points, lasts: "alike" }, use({ sets }));
  assert.deepEqual(all.map((t) => t.ok), [true, true, false, false]);
  assert.match(all[0].text, /the game sets it to the radius of the ability/);
  assert.deepEqual(standInText({ points: [], lasts: "alike" }, null), [{ ok: true, text: "Yours needs nothing but the place of the effect." }]);
  assert.match(standInText({ points: [], lasts: "unknown" }, use({ ends: "alone" }))[1].text, /never ends by itself.*cannot be told/);
  assert.equal(standInText({ points: [], lasts: "unknown" }, use({ ends: "full" }))[1].ok, true);
  const longer = (ends) => standInText({ points: [], lasts: "longer" }, use({ ends }))[1];
  assert.equal(longer("full").ok, true);
  assert.match(longer("alone").text, /never go away\. Nothing safe ends it/);
  const failed = standInText({ points: [], lasts: "longer", end: null, end_fault: { said: "No end could be made for it. Its file is damaged." } }, use())[1];
  assert.deepEqual([failed.ok, /never go away\. No end could be made for it\. Its file is damaged\.$/.test(failed.text)], [false, true]);
  const end = { seconds: 1, way: "fade" };
  const ended = (e) => standInText({ points: [], lasts: "longer", end }, use(), e)[1];
  assert.deepEqual([ended(end).ok, ended(null).ok, /Nothing safe/.test(ended(null).text)], [true, false, false]);
});

test("the choice begins with the hero of the effect", () => {
  const left = { from: "a", hero: "Kelvin", ability: "ice" };
  const at = (from, own, last = left) => { const s = startAt(from, own, ["Abrams", "Kelvin"], last); return [s.hero, s.ability]; };
  assert.deepEqual(at("b", "Abrams"), ["Abrams", ""]);
  assert.deepEqual([at("b", "Kelvin"), at("b", undefined), at("b", "Nobody")], [["Kelvin", "ice"], ["Kelvin", "ice"], ["Kelvin", "ice"]]);
  assert.deepEqual(at("a", "Abrams"), ["Kelvin", "ice"], "the same effect again goes on where it was left");
});

test("effects of a hero that nothing names are found, but not the mod's own", () => {
  const file = (path, hero = "Haze") => ({ path, mod: false, hero });
  const files = [file("z.vpcf_c"), file("a.vpcf_c"), file("kid.vpcf_c"), file("named.vpcf_c"), file("other.vpcf_c", "Abrams"), file("particles/deadforge/x/made/m.vpcf_c")];
  const known = new Map(files.map((f) => [f.path, { parents: f.path === "kid.vpcf_c" ? ["a.vpcf_c"] : [] }]));
  assert.deepEqual(unnamedOf(files, "Haze", new Set(["named.vpcf_c"]), known).map((f) => f.path), ["a.vpcf_c", "z.vpcf_c"]);
  assert.equal(isMade("particles/deadforge/x/made/m.vpcf_c"), true);
  assert.equal(isMade("particles/deadforge/x/made_up/m.vpcf_c"), false);
  assert.equal(changeText({ op: "replace", name: "my_glow", file: "" }), "“my glow” put here instead");
});

test("an effect that draws nothing is shown by the first below it that does", () => {
  const look = (kinds) => ({ kinds, glows: false, burst: false, stream: false, endless: false, moves: false, life: null, uses: [], points: [] });
  const row = (path, kinds, children) => ({ path, classes: [], children, plays: "fully", look: look(kinds), uses: [], alike: 0, named: false, homes: [] });
  const known = readIndex({ classes: [], uses: [], files: [row("root", [], [1, 2, 0]), row("light", ["lights"], [0]), row("spark", ["sprites"], []), row("none", [], [])] });
  assert.deepEqual(["root", "spark", "none"].map((p) => known.get(p).shows), ["spark", "spark", undefined]);
});
