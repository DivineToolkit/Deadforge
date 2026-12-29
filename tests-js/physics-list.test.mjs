import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { listRank } from "../src/lib/modelHeroes.ts";

test("the model a hero uses comes before the other files of the game", () => {
  const game = { familiar: "Rem" };
  const names = { game, shown: game };
  const at = (path, more) => listRank({ path: `models/${path}.vmdl_c`, origin: "game", ...more }, names, (x) => x);
  assert.equal(at("heroes_wip/familiar/familiar_wip"), 0);
  assert.equal(at("heroes_wip/familiar/familiar", { not_main: true }), 1);
  assert.deepEqual([at("heroes_wip/familiar/familiar", { origin: "mod" }), at("props/cup", { origin: "mod" })], [0, 2]);
  assert.match(readFileSync(new URL("../src/pages/Physics.tsx", import.meta.url), "utf8"), /m\.not_main && <span[^>]*>not a main model</);
});
