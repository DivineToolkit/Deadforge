import test from "node:test";
import assert from "node:assert/strict";
import { along, asMade, asText, compiled, fromText, goal, goalOf, groupsAsJoints, inOrder, linkOf, modelOf, putJoints, valueOf } from "../src/lib/joints.ts";
import { FEELS, feelValues, KINDS, kindValues, profileOf, profileValues } from "../src/components/physPresets.ts";

const none = { groups: {}, joints: {}, model: {}, colliders: {}, added: [], added_body: [], loose: 0 };
/** A chain of five: a root and four joints that move, as ModelDoc compiles goal 0.8, 0.7, 0.6, 0.5. */
function chain() {
  const nodes = [0, 1, 2, 3, 4].map((i) => {
    const [anim_force, anim_vertex] = i ? goal(0.9 - i / 10, 0.005) : [1, 1];
    return { name: `tail_${i}`, pinned: !i, parent: i - 1, pos: [0, 0, 40 - 4 * i], inv_mass: i ? 1 : 0, gravity: 360, damping: 0, anim_force, anim_vertex, radius: 1.25, friction: 0.1, mask: 1 };
  });
  const rods = [[0, 1, 4, 4, 0.75, 0.5], [2, 1, 4, 4, 0.75, 0.5], [2, 3, 4, 4, 0.75, 0.5], [3, 4, 4, 4, 0.75, 0.5], [0, 2, 8, 8, 0.7, 0.5], [1, 3, 8, 8, 0.7, 0.5], [2, 4, 8, 8, 0.7, 0.5], [0, 3, 12, 12, 0.9, 0.5]];
  return { nodes, rods, strays: [[1, 3, 1], [2, 6, 1]], groups: [{ id: "b:tail", label: "tail", kind: "bones", anchor: "tail_0", nodes: [4, 1, 3, 2] }], colliders: [], gravity_scale: 1, extra_iterations: 0 };
}

test("a goal reads back as what was typed", () => {
  for (const [s, d] of [[0.8, 0.005], [0.5, 0], [0.3, 0.1], [1, 0.25], [0.65, 0.4]]) {
    const back = goalOf(...goal(s, d));
    assert.ok(Math.abs(back.strength - s) < 1e-9 && Math.abs(back.damping - d) < 1e-6, `${s} ${d}`);
  }
});

test("a joint shows the values it was made with, and a dash for a link it has not", () => {
  const m = modelOf(chain());
  assert.deepEqual([1, 2, 3, 4].map((i) => asMade(m, i, "goal_strength")), [0.8, 0.7, 0.6, 0.5]);
  assert.deepEqual([1, 2, 3, 4].map((i) => asMade(m, i, "bend")), [null, 0.7, 0.7, 0.7]);
  assert.deepEqual([1, 2, 3, 4].map((i) => asMade(m, i, "torsion")), [null, null, 0.9, null]);
  assert.deepEqual([asMade(m, 2, "stretch"), asMade(m, 1, "gravity"), asMade(m, 1, "stray"), asMade(m, 3, "stray"), asMade(m, 0, "gravity")], [0.75, 1, 3, null, null]);
});

test("only what differs from the model is kept, and the solver gets it", () => {
  const info = chain();
  let s = putJoints(info, none, [[1, "goal_strength", 0.5], [2, "gravity", 1], [2, "bend", 0.2], [3, "simulate", false], [0, "gravity", 2]]);
  assert.deepEqual(s.joints, { tail_1: { goal_strength: 0.5 }, tail_2: { bend: 0.2 }, tail_3: { simulate: false } });
  const m = modelOf(info);
  const one = compiled(m, s.joints, 1);
  assert.ok(Math.abs(one.force - 0.125) < 1e-9 && one.gravity === 360 && !one.locked && compiled(m, s.joints, 3).locked);
  assert.deepEqual(info.rods.map((_, k) => linkOf(m, s.joints, k)), [0.75, 0.75, 0.75, 0.75, 0.2, 0.7, 0.7, 0.9], "only the link of joint 2 to the one two above it");
  s = putJoints(info, s, [[1, "goal_strength", 0.8], [2, "bend", undefined], [3, "simulate", true]]);
  assert.deepEqual(s.joints, {}, "typed back by hand is back to the original");
});

test("an added chain gets a link it did not have", () => {
  const info = chain();
  const added = [{ bones: info.nodes.map((n) => n.name), bend: 0, torsion: 0 }];
  info.rods = info.rods.slice(0, 4);
  assert.deepEqual([1, 2, 3].map((i) => asMade(modelOf(info, added), i, "torsion")), [null, null, 0]);
  const s = putJoints(info, { ...none, added }, [[3, "bend", 0.6]]);
  assert.equal(s.added[0].bend, 0.6);
  const m = modelOf(info, s.added);
  assert.deepEqual([2, 3, 4].map((i) => valueOf(m, s.joints, i, "bend")), [0, 0.6, 0], "the others stay without");
});

test("multipliers of older saves become values of the joints", () => {
  const info = chain();
  const m = modelOf(info);
  const one = { on: true, stiffness: 1, gravity: 1, radius: 1, weight: 1, friction: 1 };
  const s = groupsAsJoints(m, { ...none, groups: { "b:tail": { ...one, stiffness: 0.5, gravity: 2, weight: 3 }, gone: { ...one, gravity: 2 } } });
  assert.deepEqual(Object.keys(s.groups), ["gone"]);
  for (const i of [1, 2, 3, 4]) {
    const c = compiled(m, s.joints, i);
    assert.ok(Math.abs(c.force - info.nodes[i].anim_force / 2) < 1e-4 && Math.abs(c.vtx - info.nodes[i].anim_vertex / 2) < 1e-4, `${i}`);
    assert.deepEqual([c.gravity, c.inv], [720, 1 / 3]);
  }
  assert.deepEqual([s.joints.tail_1.stray, s.joints.tail_3.stray], [6, undefined], "looser may stray further, as before");
  assert.equal(compiled(m, groupsAsJoints(m, { ...none, groups: { "b:tail": { ...one, on: false } } }).joints, 2).locked, true);
});

test("chains go from top to tip, cloth by its height", () => {
  const info = chain();
  assert.deepEqual(inOrder(info, [4, 1, 3, 2]), [1, 2, 3, 4]);
  assert.deepEqual([...along(info, [1, 2, 3, 4]).values()], [0, 1 / 3, 2 / 3, 1]);
  const cloth = { nodes: [10, 5, 0].map((z) => ({ parent: -1, pos: [0, 0, z] })) };
  assert.deepEqual([...along(cloth, [0, 1, 2]).values()], [0, 0.5, 1]);
});

test("presets give every joint its value", () => {
  const info = chain();
  const m = modelOf(info);
  const put = (v) => putJoints(info, none, v).joints;
  const pony = put(kindValues(m, [1, 2, 3, 4], KINDS.find((k) => k.id === "ponytail")));
  assert.deepEqual([1, 4].map((i) => valueOf(m, pony, i, "goal_strength")), [0.4, 0.1]);
  assert.deepEqual([1, 2].map((i) => valueOf(m, pony, i, "bend")), [null, 1]);
  assert.deepEqual(put(feelValues(m, [1, 2, 3, 4], FEELS[0])), {}, "as made changes nothing");
  const loose = put(feelValues(m, [1, 2, 3, 4], FEELS.find((f) => f.id === "loose")));
  assert.ok(Math.abs(compiled(m, loose, 1).force - info.nodes[1].anim_force * 0.4) < 1e-3);
  // A feel leaves every joint its own collision size; as made is the model's own size too.
  const thick = putJoints(info, none, [[1, "radius", 3]]);
  const radius = (feel) => valueOf(m, putJoints(info, thick, feelValues(m, [1, 2], FEELS.find((f) => f.id === feel))).joints, 1, "radius");
  assert.deepEqual([radius("loose"), radius("heavy"), radius("own")], [3, 3, valueOf(m, {}, 1, "radius")]);
  // Your own preset, put on another part of the same length and on a shorter one.
  const mine = profileOf(m, pony, [1, 2, 3, 4]);
  assert.deepEqual(put(profileValues(m, [1, 2, 3, 4], mine)), pony);
  assert.deepEqual([1, 2].map((i) => valueOf(m, put(profileValues(m, [1, 2], mine)), i, "goal_strength")), [0.4, 0.1]);
});

test("cells go to a spreadsheet and back", () => {
  assert.equal(asText([[true, 0.5, null], [false, 1, 2]]), "1\t0.5\t\n0\t1\t2");
  assert.deepEqual(fromText("1\t0,5\t\r\nyes\tabc\t2\r\n"), [[1, 0.5, null], [1, null, 2]]);
});
