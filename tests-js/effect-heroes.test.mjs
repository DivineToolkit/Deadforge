import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { effectFiles, effectHeroes, realHeroes } from "../src/effects/list.ts";
import { codeOf } from "../src/lib/heroCode.ts";

// Recolor's list is held to the same file, in crates/dl-vfx/src/owner.rs.
test("an effect belongs to the hero its folder is called after, else to the one whose abilities alone name it", () => {
  const { names, renamed, old, abilities, of } = JSON.parse(readFileSync(new URL("effect-heroes.json", import.meta.url), "utf8"));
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
