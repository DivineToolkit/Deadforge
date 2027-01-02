import assert from "node:assert/strict";
import { test } from "node:test";
import { between, grouped, isHead, rowsOfGroups, treeKey, withRecent, withTicks } from "../src/lib/grouped.ts";
import { effectGroup } from "../src/effects/list.ts";
import { namesMatch, partGroup, partName } from "../src/lib/physParts.ts";

const items = ["b1", "a1", "z1", "a2", "m1"];
const groups = grouped(items, (i) => i[0], ["m"], ["b"]);
const say = (rows) => rows.map((r) => (isHead(r) ? `${r.group}:${r.count}${r.open ? "+" : "-"}` : r.item));

test("groups go by name between those that come first and last, and items keep their order", () => {
  assert.deepEqual(groups.map((g) => g.name), ["m", "a", "z", "b"]);
  assert.deepEqual(groups[1].items, ["a1", "a2"]);
});

test("a closed group is only its head, and a single group has none", () => {
  assert.deepEqual(say(rowsOfGroups(groups, (g) => g === "a")), ["m:1-", "a:2+", "a1", "a2", "z:1-", "b:1-"]);
  assert.deepEqual(say(rowsOfGroups(groups.slice(1, 2), () => false)), ["a1", "a2"]);
  assert.deepEqual(rowsOfGroups([], () => true), []);
});

test("the keys move, stop at the ends, and open and close groups", () => {
  const rows = rowsOfGroups(groups, (g) => g === "a");
  assert.deepEqual(treeKey(rows, -1, "ArrowDown", 5), { to: 0 });
  assert.deepEqual(treeKey(rows, 0, "ArrowUp", 5), { to: 0 });
  assert.deepEqual(treeKey(rows, 2, "PageDown", 9), { to: 5 });
  assert.deepEqual(treeKey(rows, 2, "End", 9), { to: 5 });
  assert.deepEqual(treeKey(rows, 0, "ArrowRight", 5), { toggle: "m" });
  assert.deepEqual(treeKey(rows, 1, "ArrowRight", 5), { to: 2 });
  assert.deepEqual(treeKey(rows, 3, "ArrowLeft", 5), { to: 1 });
  assert.deepEqual(treeKey(rows, 1, "ArrowLeft", 5), { toggle: "a" });
  assert.equal(treeKey(rows, 0, "ArrowLeft", 5), null);
  assert.equal(treeKey(rows, 2, "x", 5), null);
  assert.equal(treeKey([], -1, "ArrowDown", 5), null);
});

test("what is opened again moves to the front, and the oldest falls out", () => {
  assert.deepEqual(withRecent(["a", "b", "c"], "b"), ["b", "a", "c"]);
  assert.deepEqual(withRecent(["a", "b"], "c", 2), ["c", "a"]);
});

test("an effect is grouped by the mod, its hero, or its folder", () => {
  const f = (path, more = {}) => ({ path, mod: false, ...more });
  assert.equal(effectGroup(f("particles/abilities/haze/a.vpcf_c", { mod: true, hero: "Haze" })), "My mod");
  assert.equal(effectGroup(f("particles/abilities/haze/a.vpcf_c", { hero: "Haze" })), "Haze");
  assert.equal(effectGroup(f("particles/abilities/haze/a.vpcf_c", { hero: "Haze" }), "Smoke Bomb"), "Smoke Bomb");
  assert.equal(effectGroup(f("particles/ui_effects/a.vpcf_c")), "Ui effects (shared)");
  assert.equal(effectGroup(f("models/a.vpcf_c")), "Outside the effects folder");
});

test("physics parts are named and sorted for people", () => {
  assert.equal(partName("hair_front_L_0"), "Hair front left 0");
  assert.equal(partName("$cloth_r"), "Cloth right");
  assert.equal(partName("$"), "$");
  assert.equal(partGroup("hair_0", ["hair_0", "hair_1"]), "Hair");
  assert.equal(partGroup("Group 3", ["skirt_l_0"]), "Clothes");
  assert.equal(partGroup("Group 3", ["bone_7"]), "Other parts");
  assert.ok(namesMatch("left hair", ["Hair front left 0"]));
  assert.ok(namesMatch("", ["x"]));
  assert.ok(!namesMatch("hair right", ["Hair front left 0"]));
});

test("ticks go on and off together, and Shift ticks everything between two rows", () => {
  const on = new Set(["a"]);
  assert.deepEqual([...withTicks(on, ["b", "c"], true)], ["a", "b", "c"]);
  assert.deepEqual([...withTicks(on, ["a"], false)], []);
  assert.deepEqual([...on], ["a"], "the old set is not touched");
  const order = ["a", "b", "c", "d"];
  assert.deepEqual(between(order, "d", "b"), ["b", "c", "d"]);
  assert.deepEqual(between(order, "a", "c"), ["a", "b", "c"]);
  assert.deepEqual(between(order, null, "c"), ["c"]);
  assert.deepEqual(between(order, "gone", "c"), ["c"]);
});
