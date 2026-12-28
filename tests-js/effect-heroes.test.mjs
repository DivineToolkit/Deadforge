import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { effectFiles, effectHeroes, realHeroes } from "../src/effects/list.ts";
import { codeOf } from "../src/lib/heroCode.ts";

// Recolor's list is held to the same file, in crates/dl-vfx/src/owner.rs.
test("an effect belongs to the hero its folder is called after, else to the one whose abilities alone name it", () => {
  const { names, old, abilities, of } = JSON.parse(readFileSync(new URL("effect-heroes.json", import.meta.url), "utf8"));
  const { heroOf, ownerOf } = effectHeroes(realHeroes(names), abilities, (x, n) => codeOf(x, n, old));
  const files = effectFiles({ mod_files: [], changed: [], game_files: Object.keys(of) }, heroOf, ownerOf);
  assert.deepEqual(Object.fromEntries(files.map((f) => [f.path, f.hero ?? null])), of);
});
