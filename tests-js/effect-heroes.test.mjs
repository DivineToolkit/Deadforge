import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { effectFiles, effectHeroes, realHeroes, withoutTests } from "../src/effects/list.ts";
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
