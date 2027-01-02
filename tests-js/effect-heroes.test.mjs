import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { countUnnamed, effectFiles, effectHeroes, filterEffects, otherNames, realHeroes, withoutTests } from "../src/effects/list.ts";
import { codeOf } from "../src/lib/heroCode.ts";

// Recolor's list is held to the same file, in crates/dl-vfx/src/owner.rs.
const CASE = JSON.parse(readFileSync(new URL("effect-heroes.json", import.meta.url), "utf8"));

test("the developers' own tries are left out unless an ability names them or the mod has them", () => {
  const named = new Set(CASE.abilities.flatMap((a) => a.effects));
  const left = (mod) => withoutTests(Object.keys(CASE.internal).map((path) => ({ path, mod })), named).map((f) => f.path);
  assert.deepEqual(left(false), Object.keys(CASE.internal).filter((p) => !CASE.internal[p]));
  assert.equal(left(true).length, Object.keys(CASE.internal).length);
});

test("an effect belongs to the hero its folder is called after, else to the one whose abilities alone name it", () => {
  const { names, renamed, old, abilities, of } = CASE;
  const said = (shown) => {
    const { heroOf, ownerOf } = effectHeroes(realHeroes(names), realHeroes(shown), abilities, (x, n) => codeOf(x, n, old));
    const files = effectFiles({ mod_files: [], changed: [], game_files: Object.keys(of) }, heroOf, ownerOf);
    return Object.fromEntries(files.map((f) => [f.path, f.hero ?? null]));
  };
  assert.deepEqual(said(names), of);
  // A mod's new name is shown; the folders keep the game's.
  const now = Object.fromEntries(Object.entries(renamed).map(([code, name]) => [names[code], name]));
  assert.deepEqual(said({ ...names, ...renamed }), Object.fromEntries(Object.entries(of).map(([path, hero]) => [path, now[hero] ?? hero])));
});

test("the list narrows to what nothing in the game's files names", () => {
  const files = ["a", "b", "c"].map((path) => ({ path, mod: false }));
  const known = new Map([["a", { classes: [], plays: "alike", unnamed: true }], ["b", { classes: [], plays: "alike", unnamed: false }]]);
  const left = (more, about = known) => filterEffects(files, "", false, { unnamed: true, ...more }, about).map((f) => f.path);
  assert.deepEqual([left({}), left({ plays: "partly" }), left({}, null)], [["a"], [], []], "one that is not read is not said to be so");
  assert.deepEqual([countUnnamed(["a", "b"], known), countUnnamed(["b"], known), countUnnamed(["a", "b", "c"], known), countUnnamed(["a"], null)], [1, 0, null, null], "no count before all is read");
});

test("a search finds all effects of a hero by the game's name, its code name and the one a mod gave it", () => {
  const { names, old, abilities, of } = CASE;
  const game = realHeroes(names);
  const shown = { ...game, hat: "Fire", mole: "Digger" };
  const { heroOf, ownerOf } = effectHeroes(game, shown, abilities, (x, n) => codeOf(x, n, old));
  const files = effectFiles({ mod_files: [], changed: [], game_files: Object.keys(of) }, heroOf, ownerOf, otherNames(game, shown));
  const all = filterEffects(files, "", false, { hero: "Fire" });
  assert.ok(all.some((f) => !/top.hat/.test(f.path)), "its path alone does not tell");
  for (const word of ["Top Hat", "hat", "fire"]) assert.deepEqual(all.filter((f) => !filterEffects(files, word).includes(f)), [], word);
  assert.deepEqual(filterEffects(files, "top hat").filter((f) => f.hero !== "Fire"), [], "and nobody else's");
  const spook = filterEffects(files, "", false, { hero: "Spook" });
  assert.deepEqual(spook.filter((f) => !filterEffects(files, "ghost").includes(f)), [], "one that was not renamed has a code name too");
});
