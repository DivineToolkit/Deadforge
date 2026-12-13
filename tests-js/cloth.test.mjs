import assert from "node:assert/strict";
import test from "node:test";
import { Vector3 } from "three";
import { stepCloth, INCH, DT } from "../src/components/clothSim.ts";

// Reference positions come from the Blender plugin's source2_tools/core/cloth_sim.py.
// The plugin uses Source inches, Z up. The viewer uses glTF metres, Y up.
const point = (x, y, z) => new Vector3(y, z, x).multiplyScalar(INCH);
const calm = new Vector3();

function check(actual, x, y, z) {
  const expected = point(x, y, z);
  assert.ok(actual.distanceTo(expected) < 1e-7, `expected ${expected.toArray()}, got ${actual.toArray()}`);
}

function particle(rest, options = {}) {
  return {
    rest, x: rest.clone(), target: rest.clone(), prev: rest.clone(),
    pinned: false, locked: false, inv: 1, grav: 0, force: 0, vtx: 0,
    damp: 0, friction: 0, radius: 0, mask: 1, ...options,
  };
}

// Four joints with goal_strength=.3, goal_damping=.02, gravity_z=1 and bend_spring=0.
// The root travels two inches per tick. The last link has different inverse masses
// at each end but still uses the compiler's 50/50 rod weight.
function strand(limited = false) {
  const nodes = [0, 1, 2, 3].map(i => particle(point(0, 0, 50 - 4 * i), {
    i, pinned: i === 0, inv: [0, 1 / 64, 1 / 64, 1 / 32][i],
    grav: 360 * INCH, force: .027, vtx: .23931493883853894,
  }));
  const rods = nodes.slice(1).map((b, i) => ({
    a: nodes[i], b, min: 4 * INCH, max: 4 * INCH, relax: 1, weight: i === 0 ? 0 : .5,
  }));
  const strays = limited ? nodes.slice(1).map(node => ({ node, limit: 1.5 * INCH, relax: .75 })) : [];
  return tick => {
    for (const n of nodes) n.target.z = 2 * tick * INCH;
    stepCloth(nodes, rods, strays, [], 1, calm);
    check(nodes[0].x, 2 * tick, 0, 50);
    return nodes[3];
  };
}

test("moving chain matches Blender at startup and after one second", () => {
  assert.equal(DT, 1 / 64);
  assert.equal(INCH, .0254);
  const step = strand();
  for (let k = 1; k <= 64; k++) {
    const tip = step(k);
    if (k === 1) {
      check(tip.x, .0543863793, 0, 38.0362766038);
      check(tip.prev, .0130154730, 0, 38.0086815332);
    }
    if (k === 8) check(tip.x, 5.9078975682, 0, 41.9542529626);
    if (k === 64) check(tip.x, 118.1004575428, 0, 42.0682713260);
  }
});

test("stray limits with 25% stretchiness act before goal attraction", () => {
  const step = strand(true);
  for (let k = 1; k <= 64; k++) {
    const tip = step(k);
    if (k === 1) check(tip.x, .4191618175, 0, 38.0294752462);
    if (k === 64) check(tip.x, 126.4018645518, 0, 38.0853883352);
  }
});

test("tapered capsule contact respects layer masks and particle thickness", () => {
  const capsule = {
    centers: [point(0, 0, 0), point(0, 0, 10)], radii: [2 * INCH, 4 * INCH], scale: 1, mask: 1,
  };
  const nodes = [1, 2].map(mask => particle(point(1, 0, 5), { radius: .5 * INCH, mask }));
  stepCloth(nodes, [], [], [capsule], 1, calm);
  check(nodes[0].x, 3.47125559195, 0, 4.50574888161);
  check(nodes[1].x, 1, 0, 5);
});

test("full goal strength clears velocity after an animation jump", () => {
  const tip = particle(point(0, 0, 5), { force: 1, grav: 360 * INCH });
  tip.target.copy(point(10, -5, 6));
  stepCloth([tip], [], [], [], 1, calm);
  check(tip.x, 10, -5, 6);
  check(tip.prev, 10, -5, 6);
});

test("a point at a sphere's center is pushed upward by the combined radii", () => {
  const sphere = { centers: [point(2, 0, 5)], radii: [2 * INCH], scale: 1, mask: 1 };
  const tip = particle(point(2, 0, 5), { radius: .5 * INCH });
  stepCloth([tip], [], [], [sphere], 1, calm);
  check(tip.x, 2, 0, 7.5);
});

test("ordered swing and twist match the Blender joint rotations", async () => {
  const { Quaternion } = await import("three");
  const { solveTwist } = await import("../src/components/clothRig.ts");
  // Reference simulation above at tick 64, in Source coordinates.
  const positions = [[128, 50], [124.16789547, 47.56910910], [120.87365699, 44.90702742], [118.10045754, 42.06827133]];
  const joints = positions.map(([x, z], i) => {
    const restQ = new Quaternion(0, Math.SQRT1_2, 0, Math.SQRT1_2);
    return { rest: new Vector3(0, 0, 50 - 4 * i), x: new Vector3(x, 0, z), restQ, rotation: restQ.clone() };
  });
  const pairs = [[0, 1, 0, 1], [1, 0, .618, 0], [1, 2, .382, .5], [2, 1, .618, 0], [2, 3, .382, .5], [3, 2, .618, 1]];
  for (const [a, b, t, s] of pairs) solveTwist(joints[a], joints[b], t, s);
  const expected = [.9603205844, .8458634032, .8298436551, .9216287111];
  joints.forEach(({ rotation }, i) => {
    assert.ok(Math.abs(rotation.y - expected[i]) < 1e-7);
    assert.ok(Math.abs(rotation.length() - 1) < 1e-7);
  });
});

test("unlocking a teleported chain does not inject velocity", () => {
  const n = particle(point(0, 0, 0), { locked: true });
  n.target.copy(point(300, -100, 25));
  stepCloth([n], [], [], [], 1, point(10, 0, 0));
  n.locked = false;
  stepCloth([n], [], [], [], 1, calm);
  check(n.x, 300, -100, 25);
});

test("coincident capsule ends keep the outer sphere in either order", () => {
  for (const radii of [[1, 3], [3, 1]]) {
    const n = particle(point(1, 0, 0));
    const capsule = { centers: [point(0, 0, 0), point(0, 0, 0)], radii: radii.map(r => r * INCH), scale: 1, mask: 1 };
    stepCloth([n], [], [], [capsule], 1, calm);
    check(n.x, 3, 0, 0);
  }
});

test("two locked ends stay animated through extra passes and collisions", () => {
  const a = particle(point(0, 0, 0), { locked: true });
  const b = particle(point(0, 0, 20), { pinned: true });
  const rod = { a, b, weight: .5, min: 0, max: INCH, relax: 1 };
  const sphere = { centers: [point(0, 0, 0)], radii: [50 * INCH], scale: 1, mask: 1 };
  stepCloth([a, b], [rod], [], [sphere], 1, calm, 4);
  check(a.x, 0, 0, 0);
  check(b.x, 0, 0, 20);
});
