import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { FEELS, feelSet, withChange } from "../src/components/physPresets.ts";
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

test("a feel leaves every part its own collision size", () => {
  const plain = { on: true, stiffness: 1, gravity: 1, radius: 1, weight: 1, friction: 1 };
  const feel = (id) => feelSet(FEELS.find((f) => f.id === id));
  const was = { skirt: { ...plain, radius: 2 }, hair: plain, tail: { ...plain, radius: 3 } };
  const loose = withChange(was, ["skirt", "hair", "ear"], feel("loose"), plain);
  assert.deepEqual([loose.skirt.radius, loose.hair.radius, loose.ear.radius], [2, 1, 1]);
  assert.deepEqual([loose.skirt.stiffness, loose.hair.stiffness, loose.ear.stiffness], [0.4, 0.4, 0.4]);
  assert.equal(loose.tail, was.tail);
  assert.deepEqual(withChange(was, ["skirt", "hair"], feel("own"), plain).skirt, plain, "as made is the model's own size too");
  assert.match(readFileSync(new URL("../src/pages/Physics.tsx", import.meta.url), "utf8"), /if \(feel >= 0\) return change\(feelSet\(FEELS\[feel\]\)\)/);
});
