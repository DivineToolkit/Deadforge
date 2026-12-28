import test from "node:test";
import assert from "node:assert/strict";
import { useFrom, useNames, useOf, useText } from "../src/effects/uses.ts";

const use = (by, kind, more = {}) => ({ by, field: "m_BeamParticle", kind, ends: "gone", configuration: null, sets: [], whole: false, ...more });

test("an effect picked at an item opens on the use of that item, whoever else has it", () => {
  // As the installed game orders them: the winter items were read, so they come first.
  const shared = [
    ["upgrade_ability_refresher", ["upgrade_christmas_miracle", "upgrade_ability_refresher"]],
    ["upgrade_ability_power_shard", ["upgrade_ghost_of_christmas_present", "upgrade_ability_power_shard"]],
    ["upgrade_health_regen_aura", ["upgrade_long_winters_nap", "upgrade_health_regen_aura"]],
    ["upgrade_return_fire", ["upgrade_return_to_sender", "upgrade_return_fire", "ability_fencer_riposte"]],
    ["upgrade_trophy_collector", ["upgrade_advent_calendar", "upgrade_trophy_collector"]],
  ];
  for (const [item, by] of shared) {
    const uses = by.map((b) => use(b, "other"));
    assert.equal(useOf(uses, useFrom(uses, [item])).by, item);
    assert.equal(useOf(uses, useFrom(uses, [by[0]])).by, by[0], "and at the winter item on that one");
    for (const from of [undefined, [], ["ability_x"]]) assert.equal(useFrom(uses, from), undefined);
  }
});

test("each use has a name of its own", () => {
  const uses = [use("a", "beam"), use("b", "beam", { field: "m_One" }), use("b", "beam", { field: "m_Two" })];
  assert.deepEqual(useNames(uses, [{ code: "a", name: "Hyper Beam" }]), ["Hyper Beam: a beam", "B: a beam (One)", "B: a beam (Two)"]);
  assert.deepEqual(useNames([use("citadel_ability_sprint", "carried")], []), ["Sprint: on somebody"], "without a name it is said in words");
});

test("the first use is played unless another or the file alone is chosen", () => {
  const uses = [use("a", "beam"), use("b", "beam")];
  assert.deepEqual([undefined, 1, -1].map((n) => useOf(uses, n)?.by), ["a", "b", undefined]);
  assert.equal(useOf([], undefined), null);
});

test("it is said how far the use is known and how it ends", () => {
  const set = (sure) => ({ sets: [{ point: 1, at: [276, null, null], what: "", sure, over: true }] });
  assert.match(useText(use("a", "beam", set(true)), true), /was read from the game.*without upgrades.*Destroy at once/);
  assert.match(useText(use("a", "ground", { ...set(false), ends: "full" }), true), /this kind of use.*End it now/);
  assert.match(useText(use("a", "modifier", { whole: true }), true), /^What the game sets for it was read/, "that it adds nothing");
  assert.match(useText(use("a", "ground", { ...set(false), whole: true }), true), /not all that it puts there/);
  const [sure, guessed] = [set(true), set(false)].map((s) => s.sets);
  assert.match(useText(use("a", "beam", { sets: [...sure, ...guessed] }), true), /^Some of what .*can be wrong\./, "a part that is worked out is said");
  const child = useText(use("a", "ground", { ...set(false), like: "particles/a/keep_out.vpcf_c" }), true);
  assert.match(child, /^The game starts it through keep out, or in its place\. .*likely, not read/);
  assert.match(useNames([use("reload_run", "clip")], [])[0], /Reload run: at a moment of an animation/);
  const map = useText(use("a", "map", { sets: [...set(true).sets, ...set(false).sets] }), true);
  assert.match(map, /earlier version of the map.*not compared again/);
  assert.doesNotMatch(map, /was read from the game/);
  assert.match(useText(null, true), /file alone/);
  assert.match(useText(null, false), /No ability/);
});
