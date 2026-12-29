import test from "node:test";
import assert from "node:assert/strict";
import * as THREE from "three";
import { PARAMS, SPRITE, STRIP } from "../src/effects/packet.ts";
import { BEFORE, BEHIND, boneRows, Cable, CABLES, modelVertex, OUTLINES, Statues, surfaceFragment, TURNS, UNDER } from "../src/effects/solids.ts";
import { lampUniforms } from "../src/effects/shaders.ts";
import { Floor, setLamps } from "../src/effects/floor.ts";
import { farthest } from "../src/effects/fit.ts";
import { Behind, clearer, EffectScene, seenIn, faint, LIGHTS, Layer, farOff, pose, putInOrder, Uploads } from "../src/effects/scene.ts";

const [RECORD_FLOATS, RECORD_BYTES] = [SPRITE.floats, SPRITE.floats * 4];
const picture = (sheet = null, half = false) => ({ half, sheet, mips: [{ width: 1, height: 1, data: half ? new Uint16Array(4) : new Uint8Array(4) }] });
const use = (texture, over = {}) => ({ texture, kind: 0, channels: 1, blend_mode: 0, scatter: false, clamp: false, by: Array(7).fill(0), seeds: Array(10).fill(1), ...over });
const renderer = (over = {}) => ({
  index: 0, system: 0, turn: 0, blend: "alpha", orientation: 0, sorted: true, pull: 0, gamma_colors: false, animation_rate: 1, animate_in_fps: false, blend_frames: false, crops: true, fade_dot: [1, 2], cut: null, strip: null, draws: "sprites", depth_test: true, behind: false, surface: null, sides: null, lit: true,
  textures: [use(0)], ...over,
});
const uniforms = (layer) => layer.mesh.material.uniforms;

test("an outline and soft edges reach the shader", () => {
  const up = new Uploads([picture()]);
  const outline = { color: [0.1, 0.2, 0.3], alpha: 0.4, start0: 0.5, start1: 0.6, end0: 0.7, end1: 0.8 };
  const [lined, bare] = [new Layer(renderer({ outline, soft_edges: { start: 0.6, end: 0.4 } }), up), new Layer(renderer({ outline: null, soft_edges: null }), up)];
  const u = uniforms(lined);
  assert.deepEqual([u.outline.value.toArray(), u.band.value.toArray(), u.softEdge.value.toArray()], [[0.1, 0.2, 0.3, 0.4], [0.5, 0.6, 0.7, 0.8], [0.4, 0.6]]);
  assert.match(lined.mesh.material.fragmentShader, /outlined\(p\.a\)/);
  assert.doesNotMatch(bare.mesh.material.fragmentShader, /outline|softEdge/);
});

test("a texture is uploaded once for all that draw with it", () => {
  const up = new Uploads([picture({ sequences: 1, data: new Float32Array(256 * 16) }), picture(null, true), null]);
  const [a, b] = [new Layer(renderer(), up), new Layer(renderer({ textures: [use(0), use(1), use(2)] }), up)].map(uniforms);
  assert.ok(a.map0.value && a.map0.value === b.map0.value && a.sheet0.value === b.sheet0.value);
  assert.equal(b.map2.value, null, "one that did not arrive");
  assert.equal(up.all.size, 3);
  // Its colours are read otherwise, and past its edge it goes on otherwise.
  const c = uniforms(new Layer(renderer({ blend: "mod2x", textures: [use(0), use(0, { clamp: true }), use(1)] }), up));
  assert.deepEqual([a.map0.value.colorSpace, c.map0.value.colorSpace], [THREE.SRGBColorSpace, THREE.NoColorSpace]);
  assert.equal(uniforms(new Layer(renderer({ as_stored: true }), up)).map0.value.colorSpace, THREE.NoColorSpace);
  assert.deepEqual([c.map0.value.wrapS, c.map1.value.wrapS], [THREE.RepeatWrapping, THREE.ClampToEdgeWrapping]);
  assert.equal(c.map2.value, b.map1.value, "a half float holds linear light either way");
  let gone = 0;
  up.all.forEach((t) => t.addEventListener("dispose", () => gone++));
  const many = up.all.size;
  up.dispose();
  assert.deepEqual([gone, up.all.size], [many, 0]);
});

test("a map of normals is no colour, and one that did not arrive leaves the sprite flat", () => {
  const up = new Uploads([picture(), picture({ sequences: 1, data: new Float32Array(256 * 16) }), null]);
  const [bent, flat] = [1, 2].map((texture) => new Layer(renderer({ relief: { texture, strength: 0.5 } }), up));
  const u = uniforms(bent);
  assert.equal(u.relief.value.colorSpace, THREE.NoColorSpace);
  assert.deepEqual([u.reliefStrength.value, u.hasReliefSheet.value], [0.5, true]);
  assert.match(bent.mesh.material.fragmentShader, /reliefUv/);
  assert.match(bent.mesh.material.vertexShader, /reliefUv/);
  assert.doesNotMatch(flat.mesh.material.fragmentShader + flat.mesh.material.vertexShader, /relief/);
});

test("a texture of motion is read as numbers, and its reach goes by the frame's values", () => {
  const up = new Uploads([picture(), picture({ sequences: 1, data: new Float32Array(256 * 16) }), null]);
  const [moved, still] = [1, 2].map((texture) => new Layer(renderer({ blend_frames: true, motion: { texture, reach: [0.5, -0.25] } }), up));
  const u = uniforms(moved);
  assert.deepEqual([u.motion.value.colorSpace, u.hasMotionSheet.value], [THREE.NoColorSpace, true]);
  const params = { ...Object.fromEntries(PARAMS.map((p) => [p, 0])), motionU: 2, motionV: 4 };
  for (const l of [moved, still]) l.show({ renderer: 0, params, textures: new Float32Array(8), layout: SPRITE, strip: null, count: 0, floats: new Float32Array(), bytes: new Uint8Array() });
  assert.deepEqual(u.motionReach.value.toArray(), [1, -1]);
  assert.match(moved.mesh.material.fragmentShader, /motionReach/);
  assert.doesNotMatch(still.mesh.material.fragmentShader + still.mesh.material.vertexShader, /motion/);
});

test("all that bend the picture share one copy of it, as it is before the first that draws", () => {
  const behind = new Behind();
  const [layer, second, empty] = [0, 1, 2].map(() => new Layer(renderer({ refract: { solid: false }, as_stored: true }), new Uploads([picture()]), undefined, behind));
  const v = new THREE.Vector3();
  for (const l of [layer, second]) {
    l.show(batch(1, Array(8).fill(1), { bends: 0.3 }));
    l.place(new THREE.Matrix4(), v, v, v, 1);
  }
  const u = uniforms(layer);
  assert.deepEqual([u.bends.value, u.map0.value.colorSpace], [0.3, THREE.NoColorSpace]);
  const copied = [];
  const at = (width, height) => ({ getRenderTarget: () => ({ width, height, texture: { type: THREE.HalfFloatType } }), copyFramebufferToTexture: (t) => copied.push(t) });
  empty.mesh.onBeforeRender(at(4, 2));
  assert.equal(copied.length, 0, "none for one that draws nothing");
  for (const size of [[4, 2], [4, 2], [8, 2]]) {
    behind.draw({ setRenderTarget() {}, render() {} }, new THREE.Scene(), new THREE.Camera(), { width: size[0], height: size[1] });
    [empty, layer, second].forEach((l) => l.mesh.onBeforeRender(at(...size)));
  }
  assert.equal(copied.length, 3, "one for each picture");
  assert.deepEqual([copied[0] === copied[1], copied[1] === copied[2]], [true, false], "a new one only for another size");
  assert.deepEqual([u.behind.value, uniforms(second).behind.value, u.pixel.value.toArray(), copied[2].type], [copied[2], copied[2], [1 / 8, 1 / 2], THREE.HalfFloatType]);
  behind.dispose();
  assert.equal(u.behind.value, null);
});

test("what is behind something that bends is drawn first, what lies before it last", () => {
  const behind = new Behind();
  const up = new Uploads([picture()]);
  const [layer, other, times] = [{ refract: { solid: false } }, {}, { blend: "mod2x" }].map((over) => new Layer(renderer(over), up, undefined, behind));
  const mesh = (over) => new THREE.Mesh(new THREE.BufferGeometry(), new THREE.MeshBasicMaterial(over));
  const solid = mesh({ blending: THREE.NoBlending });
  const twin = new THREE.Mesh(solid.geometry, solid.material);
  const [grid, hidden] = [mesh({ transparent: true, depthWrite: false }), mesh({})];
  hidden.visible = false;
  const cable = new Cable(renderer({ draws: "cables" }), surface({ alpha: "blend" }), () => null, { ...lampUniforms(), ...behind.parts }).mesh;
  const scene = new THREE.Scene();
  scene.background = new THREE.Color(1, 1, 1);
  const all = { layer: layer.mesh, other: other.mesh, times: times.mesh, solid, twin, grid, cable, hidden };
  scene.add(...Object.values(all));
  const state = () => [Object.values(all).map((m) => [m.visible, m.material, m.material.colorWrite]), scene.background?.r, behind.part.value];
  const seen = [];
  let [target, copies, fails] = [null, 0, Infinity];
  const drawer = {
    autoClear: true,
    setRenderTarget: (t) => (target = t),
    render(what) {
      if (seen.length === fails) assert.fail("lost");
      const to = target === picture2 ? "frame" : target.texture.format === THREE.RedFormat ? "area" : "over";
      if (what !== scene) return seen.push({ to, lays: what.material.uniforms.map.value.format === THREE.RGBAFormat, clears: this.autoClear });
      const names = (color) => Object.keys(all).filter((k) => all[k].visible && all[k].material.colorWrite === color);
      seen.push({ to, part: behind.part.value, clears: this.autoClear, back: scene.background?.r, color: names(true), depth: names(false) });
      if (all.layer.visible) layer.mesh.onBeforeRender({ getRenderTarget: () => target, copyFramebufferToTexture: () => copies++ });
    },
  };
  const picture2 = { width: 4, height: 2, texture: { type: THREE.HalfFloatType } };
  const draw = () => behind.draw(drawer, scene, new THREE.Camera(), picture2);
  draw();
  assert.deepEqual([seen.length, seen[0].color, seen[0].part, behind.bending.value], [1, ["layer", "other", "times", "solid", "twin", "grid", "cable"], 0, null], "nothing bends: all at once");
  seen.length = copies = 0;
  layer.mesh.geometry.instanceCount = 1;
  const before = state();
  draw();
  assert.deepEqual(seen, [
    { to: "area", part: 0, clears: true, back: undefined, color: ["layer"], depth: ["solid", "twin"] },
    { to: "frame", part: 1, clears: true, back: 1, color: ["other", "times", "solid", "twin", "grid", "cable"], depth: [] },
    { to: "frame", part: 1, clears: false, back: undefined, color: ["layer"], depth: [] },
    { to: "over", part: 2, clears: true, back: undefined, color: ["other"], depth: ["solid", "twin"] },
    { to: "frame", lays: true, clears: false },
  ]);
  assert.deepEqual([state(), drawer.autoClear, copies], [before, true, 1], "one copy, none of the area");
  assert.deepEqual(uniforms(layer).pixel.value.toArray(), [1 / 4, 1 / 2]);
  assert.equal(uniforms(layer).bending.value, uniforms(other).bending.value);
  for (fails = 0; fails < 5; fails++) {
    seen.length = 0;
    assert.throws(draw, /lost/);
    assert.deepEqual([state(), drawer.autoClear], [before, true], "all is back when drawing fails");
  }
  layer.dispose();
  [seen.length, fails] = [0, Infinity];
  draw();
  assert.equal(seen.length, 1, "gone with its layer");
  const largest = new Layer(renderer({ blend: "lighten" }), up, undefined, behind);
  scene.add((all.largest = largest.mesh));
  layer.mesh.visible = false;
  seen.length = 0;
  draw();
  assert.equal(seen.length, 1, "one that draws nothing");
  largest.mesh.geometry.instanceCount = 1;
  seen.length = 0;
  draw();
  assert.deepEqual(seen, [
    { to: "frame", part: 0, clears: true, back: 1, color: ["times", "solid", "twin", "grid"], depth: [] },
    { to: "over", part: 0, clears: true, back: undefined, color: ["other", "cable", "largest"], depth: ["solid", "twin"] },
    { to: "frame", lays: true, clears: false },
  ], "a maximum counts among the particles alone");
  const { blendEquation, blendEquationAlpha, blendDstAlpha } = largest.mesh.material;
  assert.deepEqual([blendEquation, blendEquationAlpha, blendDstAlpha], [THREE.MaxEquation, THREE.AddEquation, THREE.OneMinusSrcAlphaFactor]);
});

const batch = (count, textures, params = {}, layout = SPRITE) => {
  const floats = new Float32Array(count * layout.floats);
  const all = Object.fromEntries(PARAMS.map((p) => [p, 0]));
  return { renderer: 0, params: { ...all, ...params }, textures: new Float32Array(textures), layout, strip: layout === STRIP ? { particles: count + 1, add: 0.5, times: 3 } : null, count, floats, bytes: new Uint8Array(floats.buffer) };
};

test("a batch's values arrive as the file has them", () => {
  const layer = new Layer(renderer(), new Uploads([picture()]));
  layer.show(batch(0, [0.5, 2, 0, 0.25, 0.75, 90, 1.5, 3], { selfIllum: 4, minSize: 1, endFade: 2, alphaToOne: 1 }));
  const u = uniforms(layer);
  assert.deepEqual([u.amount0, u.turn0, u.zoom0, u.distort0, u.selfIllum].map((x) => x.value), [0.5, 90, 1.5, 3, 4]);
  assert.deepEqual(u.place0.value.toArray(), [2, 1, 0.25, 0.75], "no texture is shrunk to nothing");
  assert.deepEqual([u.sizes.value.toArray(), u.alphaWindow.value.toArray()], [[1, 0, 0, 2], [0, 1]]);
});

test("the edge of a cut is half as wide with a window", () => {
  const edge = (window) => {
    const layer = new Layer(renderer({ cut: { by: 3, window, opaque_texture: false, opaque_particle: false } }), new Uploads([picture()]));
    layer.show(batch(0, Array(8).fill(1), { alphaSoftness: 0.5 }));
    return uniforms(layer).softness.value;
  };
  assert.deepEqual([edge(0), edge(3)], [0.5, 0.25]);
});

test("far sprites are drawn first, each with its own colour", () => {
  const layer = new Layer(renderer(), new Uploads([picture()]));
  const b = batch(70, Array(8).fill(0));
  for (let i = 0; i < 70; i++) {
    b.floats[i * RECORD_FLOATS + 9] = i;
    b.bytes[i * RECORD_BYTES + 32] = i;
  }
  layer.show(b);
  const v = new THREE.Vector3();
  layer.place(new THREE.Matrix4(), v, v, v);
  const g = layer.mesh.geometry;
  assert.equal(g.instanceCount, 70, "more than it had room for");
  for (const i of [0, 30, 69]) assert.deepEqual([g.attributes.origin.getX(i), g.attributes.color.array[i * 4]], [69 - i, 69 - i]);
  layer.show(null);
  assert.equal(g.instanceCount, 0);
});

test("a rope is bent in as many steps as it is large", () => {
  const strip = { limited: true, clamp_v: true, along: true, steps: [1, 128], step_scale: 1 };
  const layer = new Layer(renderer({ strip }), new Uploads([picture()]));
  const b = batch(2, Array(8).fill(1), {}, STRIP);
  [[0, 13, 10], [0, 17, 20], [1, 13, 20], [1, 17, 40]].forEach(([i, at, x]) => (b.floats[i * STRIP.floats + at] = x));
  b.bytes.set([1, 2, 3, 4], (STRIP.floats + 30) * 4);
  layer.show(b);
  const g = layer.mesh.geometry;
  const stand = (x) => {
    layer.place(new THREE.Matrix4(), new THREE.Vector3(x, 0, 0), new THREE.Vector3(), new THREE.Vector3(), 2);
    return [uniforms(layer).steps.value, g.drawRange.count];
  };
  // Three particles: sqrt(size) * 1024 / 3 * 0.1, raised to a power of two.
  assert.deepEqual(stand(26), [64, 384]);
  assert.deepEqual(stand(25 + 15 * 2 * 16), [8, 48], "a sixteenth of the picture: 8.5, cut to 8");
  assert.deepEqual([g.attributes.p1.getX(1), g.attributes.p2.getX(0), uniforms(layer).vWorld.value.toArray()], [20, 20, [0.5, 3]]);
  assert.deepEqual([...g.attributes.lies.array.subarray(12 + 8, 12 + 12)], [1, 2, 3, 4]);
  const map = uniforms(layer).map0.value;
  assert.deepEqual([map.wrapS, map.wrapT], [THREE.RepeatWrapping, THREE.ClampToEdgeWrapping], "clamped along alone");
  assert.ok(Object.keys(g.attributes).length <= 16);
});

test("the light of the map is dim, and white on demand", () => {
  const layer = new Layer(renderer(), new Uploads([picture()]));
  const light = () => uniforms(layer).light.value.toArray();
  assert.deepEqual(light(), LIGHTS.map);
  assert.ok(Math.max(...LIGHTS.map) < 1.5 && LIGHTS.map[2] > LIGHTS.map[0], "bluish");
  layer.lit("white");
  assert.deepEqual(light(), [1, 1, 1]);
});

test("a hero is seen faintly and hides nothing, but models hide it", () => {
  const old = new THREE.MeshStandardMaterial();
  let gone = 0;
  old.addEventListener("dispose", () => gone++);
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(), old);
  faint(new THREE.Group().add(mesh));
  const m = mesh.material;
  assert.deepEqual([gone, m.transparent, m.depthWrite, m.depthTest], [1, true, false, true]);
  assert.ok(m.fragmentShader.includes("lamps("), "the light of the effect falls on it");
});

test("a hero stands as the effect has it", () => {
  const [hip, hand] = [new THREE.Bone(), new THREE.Bone()];
  hip.add(hand);
  const body = new THREE.SkinnedMesh(new THREE.BoxGeometry(), new THREE.MeshStandardMaterial());
  body.add(hip);
  body.bind(new THREE.Skeleton([hip, hand]));
  const own = (turn, x, scale) => [0, 0, Math.sin(turn / 2), Math.cos(turn / 2), x, 0, 0, scale];
  const motion = { bones: 2, moments: 2, seconds: 2, values: new Float32Array([own(0, 1, 1), own(0, 10, 1), own(Math.PI / 2, 3, 1), own(0, 20, 3)].flat()) };
  const at = (seconds) => {
    pose(new THREE.Group().add(body), motion, seconds);
    body.updateMatrixWorld(true);
    return new THREE.Vector3().setFromMatrixPosition(hand.matrixWorld).toArray().map((v) => Math.round(v * 1e3) / 1e3);
  };
  const r = Math.SQRT1_2 * 15;
  assert.deepEqual(at(0), [11, 0, 0]);
  assert.deepEqual(at(1), [2 + r, r, 0].map((v) => Math.round(v * 1e3) / 1e3), "between two moments");
  assert.equal(hand.scale.x, 2);
  assert.deepEqual(at(5), at(1), "over and over");
  pose(body, { ...motion, bones: 3 }, 0);
  assert.equal(hand.scale.x, 2, "the bones of another model are not taken");
  const { vertexShader } = faint(body).material;
  assert.match(vertexShader, /#include <skinning_vertex>/, "its bones move what is drawn");
});

const surface = (over = {}) => ({
  name: "m", textures: [0, null, null, null], second_uv: Array(8).fill(false), mean: [0.5, 0.5, 0.5], alpha: "none", additive: false, both_sides: false, keeps_depth: false, depth_first: false, lit: true, glows: false,
  two_alphas: null, masks_tint: true, masks_particle: true, particle_first: false, painted: false, levels: false, details: null, outline: null, jitter: null, left_out: [], ...over,
});
const uvs = new Float32Array(6);
const piece = { places: new Float32Array(9), normals: new Float32Array(9), uvs, seconds: uvs, colors: new Uint8Array(12), held: null, faces: new Uint32Array([0, 1, 2]) };
const still = new Float32Array(0);
const item = (surface, x, over = {}) => ({
  model: 0, piece: 0, surface, bones: 0, matrix: new Float32Array([1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0]), tint: new Float32Array([1, 1, 1, 1]), around: new Float32Array([x, 0, 0, 1]), values: new Float32Array(65), ...over,
});

test("what hides others is drawn first, then what is seen through, far to near", () => {
  const s = new Statues([[piece]], [surface({ alpha: "blend", depth_first: true }), surface()], () => null, lampUniforms());
  const show = (...items) => s.show([{ items, bones: still, turn: 0 }]);
  show(item(0, 5), item(0, 90), item(1, 50), item(1, 1, { piece: 7 }));
  const drawn = () => s.group.children.filter((m) => m.visible).map((m) => (m.onBeforeRender(), [m.material.uniforms.rows.value[3], m.material.transparent, m.material.colorWrite]));
  s.place({ clip: new THREE.Matrix4(), eye: new THREE.Vector3() });
  assert.deepEqual(drawn(), [[50, false, true], [90, true, false], [90, true, true], [5, true, false], [5, true, true]]);
  show(item(1, 3, { matrix: new Float32Array([-1, 0, 0, 3, 0, 1, 0, 0, 0, 0, 1, 0]) }));
  s.place({ clip: new THREE.Matrix4(), eye: new THREE.Vector3() });
  assert.deepEqual(drawn(), [[3, false, true]], "the others are put away");
  assert.ok(s.group.children[0].matrixWorld.determinant() < 0, "a mirrored one shows its other side");
});

test("a model that is seen through lies over sprites that count as farther than its box", () => {
  const ball = { ...piece, places: new Float32Array([-9, -9, -9, 9, 9, 9, 0, 0, 0]) };
  const s = new Statues([[ball]], [surface({ alpha: "blend" }), surface()], () => null, lampUniforms());
  s.show([{ items: [item(0, 50), item(0, 61), item(0, 0, { matrix: new Float32Array([2, 0, 0, 60, 0, 2, 0, 0, 0, 0, 2, 0]) }), item(1, 50)], bones: still, turn: 0 }, { items: [item(1, 70, { in_turn: true })], bones: still, turn: 2 }]);
  const drawn = (far) => (s.place({ clip: new THREE.Matrix4(), eye: new THREE.Vector3() }, far), s.group.children.map((m) => (m.onBeforeRender(), [m.renderOrder, m.material.uniforms.rows.value[3]])));
  // They begin at 41, 52 and 42.
  assert.deepEqual(drawn(50), [[0, 50], [TURNS + 2, 70], [BEHIND, 61], [BEFORE, 60], [BEFORE, 50]]);
  assert.deepEqual([s.group.children[1].material.transparent, s.group.children[1].material.depthWrite], [true, true], "what hides others waits for its turn too");
  assert.deepEqual(drawn().slice(2).map(([o]) => o), [BEFORE, BEFORE, BEFORE]);
  s.show([{ items: [item(1, 50, { tint: new Float32Array([1, 1, 1, 0.5]) })], bones: still, turn: 2 }]);
  assert.deepEqual(drawn(50).slice(0, 1), [[BEFORE, 50]], "fading gives no turn");
  assert.ok(0 < UNDER && UNDER < BEHIND && BEHIND < CABLES && CABLES < TURNS && TURNS < BEFORE);
});

test("a model that moves finds its bones among those of the frame", () => {
  const bent = { ...piece, held: { bones: new Uint16Array(12), weights: new Uint8Array(12).fill(255) } };
  const s = new Statues([[bent, piece]], [surface()], () => null, lampUniforms());
  // Unturned, at `x`.
  const bones = (n, x) => new Float32Array(n * 8).map((_, i) => [0, 0, 0, 1, x, 0, 0, 1][i % 8]);
  s.show([{ items: [item(0, 1, { bones: 1 })], bones: bones(255, 1), turn: 0 }, { items: [item(0, 2, { bones: 3 }), item(0, 3, { bones: 3, piece: 1 }), item(0, 4)], bones: bones(4, 2), turn: 0 }]);
  s.place({ clip: new THREE.Matrix4(), eye: new THREE.Vector3() });
  const drawn = s.group.children.map((m) => (m.onBeforeRender(), [m.material.uniforms.rows.value[3], m.material.uniforms.first.value]));
  assert.deepEqual(drawn, [[1, 0], [2, 257], [3, -1], [4, -1]], "what no bone holds stands still");
  const { value: held } = s.group.children[0].material.uniforms.bones;
  assert.deepEqual([held.image.width, held.image.height, held.image.data[254 * 12 + 3], held.image.data[255 * 12 + 3], held.image.data[259 * 12 + 3]], [768, 2, 1, 2, 0]);
  const gone = freed(held);
  s.dispose();
  assert.equal(gone.count, 1);
});

test("a bone's turn, place and size make its matrix", () => {
  const [turn, place] = [new THREE.Quaternion(1, 2, 3, 4).normalize(), new THREE.Vector3(5, 6, 7)];
  const rows = new Float32Array(24);
  boneRows(new Float32Array([...turn.toArray(), ...place.toArray(), 1.5]), rows, 12);
  const like = new THREE.Matrix4().compose(place, turn, new THREE.Vector3(1.5, 1.5, 1.5)).transpose().toArray().slice(0, 12);
  like.forEach((v, i) => assert.ok(Math.abs(rows[12 + i] - v) < 1e-5));
});

test("a whole effect counts as being where the game says, with its bias", () => {
  const eye = new THREE.Vector3(3, 4, 0);
  assert.deepEqual([[3, 4, 7, 0], [3, 4, 7, 2.5], [3, 4, 7, -50]].map((sort) => farOff(new Float32Array(sort), eye)), [7, 9.5, 0]);
});

test("what shows only behind something solid is tested the other way round", () => {
  const drawn = (over) => new Layer(renderer(over), new Uploads([picture()])).mesh.material;
  assert.deepEqual([drawn({}), drawn({ behind: true })].map((m) => [m.depthTest, m.depthFunc]), [[true, THREE.LessEqualDepth], [true, THREE.GreaterDepth]]);
});

test("a surface names only what it needs", () => {
  const plain = surfaceFragment(surface({ lit: false }), [true, false, false, false]);
  assert.ok(!plain.includes("light *") && !plain.includes("lamps(") && !plain.includes("map3,") && plain.includes("1.0);"));
  const rich = surfaceFragment(surface({ alpha: "blend", additive: true, glows: true, two_alphas: 2, levels: true }), [true, true, true, true]);
  for (const part of ["a - second", "texture(map3", "- mean", "65000.0), 0.0)"]) assert.ok(rich.includes(part), part);
  assert.deepEqual([plain, rich].map((f) => f.includes("discard")), [true, false], "what is seen through hides what comes later even where it is clear");
  const among = surfaceFragment(surface(), [true, false, false, false], { among: true });
  assert.deepEqual([plain, rich, among].map((f) => f.includes("elsewhere()")), [false, true, true], "only what takes a turn can lie before what bends");
  assert.match(rich, /if \(elsewhere\(\)\) shown = vec4\(0\.0\);/);
  assert.match(among, /if \(elsewhere\(\)\) discard;/);
  assert.doesNotMatch(surfaceFragment(surface({ alpha: "blend" }), [true, false, false, false], { apart: false }), /elsewhere/, "a cable has no such test");
  for (const f of [plain, rich]) assert.equal(f.split("{").length, f.split("}").length);
});

const jitter = (in_world) => ({ in_world, every: 0, steps: 0, added: [0, 0, 0], waves: [{ often: [1, 1, 1], speed: 1, far: [[1, 0, 0], [0, 1, 0], [0, 0, 1]] }] });
const rim = (solid) => ({ solid, width: 0.1, tint: [0.5, 0.25, 0], painted: 0 });

test("details, shaking and outlines are there only when the surface has them", () => {
  const all = Array(8).fill(true);
  const rich = (details) => surfaceFragment(surface({ details, glows: true }), all);
  assert.match(rich(0), /c \+= detail \* much;/);
  assert.match(rich(1), /mix\(vec3\(1\.0\), bare, .+\) \+ detail \* much;/);
  assert.match(rich(2), /c \*= 1\.0 \+ much/);
  assert.doesNotMatch(surfaceFragment(surface({ details: 0 }), all.with(5, false)), /map5|detail/, "its texture is not there");
  const at = (s) => modelVertex(s, all).search(/= shaken\(/) < modelVertex(s, all).indexOf("at = vec3(dot(rows");
  assert.deepEqual([at(surface({ jitter: jitter(true) })), at(surface({ jitter: jitter(false) }))], [false, true], "in the world after it was put there");
  assert.equal(modelVertex(surface(), all), modelVertex(surface(), []));
  const wide = modelVertex(surface({ outline: rim(false) }), all, true);
  assert.match(wide, /at \+= normalize\(faces\) \* float\(0\.1\) \* textureLod\(map4/);
  for (const f of [rich(0), rich(1), rich(2), wide, modelVertex(surface({ jitter: jitter(true) }), all)]) assert.equal(f.split("{").length, f.split("}").length);
});

test("textures lie by the second set of coordinates where the surface says so", () => {
  const all = Array(8).fill(true);
  const full = { alpha: "cut", two_alphas: 0, glows: true, details: 0, outline: rim(false), jitter: jitter(false) };
  const lines = (code, what) => code.split("\n").filter((l) => what.test(l));
  for (const [i, what] of [[0, /float a = /], [1, /float second = /], [3, /float where = /], [5, /vec3 detail = /]]) {
    const own = surfaceFragment(surface({ ...full, second_uv: all.map((_, k) => k === i) }), all);
    assert.ok(own.includes("in vec2 uv, second_uv;"));
    assert.equal(lines(own, /vec3\(second_uv, 1\.0\)/).length, 1, "nothing else does");
    assert.match(lines(own, what)[0], /vec3\(second_uv, 1\.0\).+vec3\(second_uv, 1\.0\)/);
  }
  assert.doesNotMatch(surfaceFragment(surface(full), all), /second_uv/, "a cable has none to give");
  const by = (i, outline) => modelVertex(surface({ ...full, second_uv: all.map((_, k) => k === i) }), all, outline);
  assert.match(by(4, true), /textureLod\(map4, uv1, 0\.0\)/);
  assert.match(by(4, true), /textureLod\(map7, uv0/);
  assert.match(by(7, true), /textureLod\(map7, uv1/);
  const solid = surfaceFragment(surface({ ...full, outline: rim(true), second_uv: all.map((_, k) => k === 4) }), all, { outline: true });
  assert.match(solid, /texture\(map4, second_uv\)/);
  for (const code of [solid, by(4, true), by(7, true), surfaceFragment(surface({ ...full, second_uv: all }), all)]) assert.ok(!code.includes("${"), "every place is filled in");
});

test("the outline of a model comes after all that hides others and hides nothing", () => {
  const s = new Statues([[piece]], [surface({ outline: rim(false) }), surface({ outline: rim(true) })], () => null, { ...lampUniforms(), part: { value: 0 } });
  s.show([{ items: [item(1, 1), item(0, 2), item(1, 3, { tint: new Float32Array([1, 1, 1, 0.5]) }), item(1, 4, { in_turn: true })], bones: still, turn: 0 }], 1.5);
  s.place({ clip: new THREE.Matrix4(), eye: new THREE.Vector3() });
  const seen = s.group.children.filter((m) => m.visible).map((m) => (m.onBeforeRender(), [m.renderOrder, m.material.uniforms.rows.value[3], m.material.side === THREE.BackSide]));
  assert.deepEqual(seen, [[0, 1, false], [0, 2, false], [OUTLINES.solid, 1, true], [OUTLINES.lit, 2, true], [TURNS, 4, false], [BEFORE, 3, false]], "none while it fades or takes its turn");
  const [, , solid, lit] = s.group.children.map((m) => m.material);
  assert.deepEqual([solid, lit].map((m) => [m.depthWrite, m.stencilWrite, m.blendDst === THREE.SrcColorFactor, "part" in m.uniforms]), [[false, true, true, false], [false, false, false, false]]);
  assert.equal(lit.uniforms.time.value, 1.5);
  assert.ok(0 < OUTLINES.lit && OUTLINES.solid < UNDER);
});

test("of too many lights the strongest count", () => {
  const u = lampUniforms();
  const lamp = (x, red) => Float32Array.from({ length: 19 }, (_, i) => ({ 0: x, 3: 10, 4: red, 9: 1, 13: -2, 14: -2 })[i] ?? 0);
  setLamps(u, Array.from({ length: 12 }, (_, i) => lamp(i, i)));
  assert.deepEqual([u.lampCount.value, u.lampAt.value[0], u.lampColor.value[0], u.lampFades.value[0]], [8, 11, 11, -2]);
  setLamps(u, [Float32Array.from({ length: 19 }, (_, i) => ({ 7: 0, 8: 0, 9: 1 })[i] ?? i)]);
  assert.deepEqual([[...u.lampColor.value.subarray(0, 4)], u.lampFades.value[0], [...u.lampWay.value.subarray(0, 4)]], [[4, 5, 6, 13], 14, [10, 11, 12, 15]], "the inner angle, the outer one, then where it fades");
  setLamps(u, [Float32Array.from({ length: 19 }, (_, i) => ({ 0: 0, 1: 0, 3: 10, 7: 0, 8: 0, 9: 1, 16: 0, 17: 30, 18: 40 })[i] ?? 1)]);
  assert.deepEqual([...u.lampLine.value.subarray(0, 4)], [0, 30, 40, 0], "a beam shines from a line");
  const floor = new Floor(u);
  floor.place({ clip: new THREE.Matrix4() });
  assert.equal(floor.lit.material.uniforms.box.value.w, 60, "as far as it reaches past the ends of the line");
  setLamps(u, []);
  assert.equal(u.lampCount.value, 0);
});

test("a standard light is drawn as one that fades with the square of the distance", () => {
  const u = lampUniforms();
  const [inner, outer] = [Math.cos(Math.PI / 6), Math.cos(Math.PI / 4)];
  const at = 0.15 * 200;
  setLamps(u, [Float32Array.of(0, 0, 0, 200, 3, 2, 1, 1, 0.1, 0.01, 0, 0, -1, inner, outer, 200)]);
  const close = (a, b) => assert.ok(Math.abs(a - b) < 1e-4 * Math.max(1, Math.abs(b)), `${a} for ${b}`);
  close(u.lampColor.value[0] / (at * at), 3 / (1 + 0.1 * at + 0.01 * at * at));
  close(u.lampWay.value[3], 150);
  close(u.lampFades.value[1], 1);
  close(u.lampFades.value[2], Math.tan(Math.PI / 6));
  setLamps(u, [Float32Array.of(0, 0, 0, 200, 3, 2, 1, 0, 0, 1, 0, 0, -1, inner, outer, 90)]);
  assert.deepEqual([u.lampColor.value[0], u.lampWay.value[3], u.lampFades.value[1]], [3, 90, 0], "a round light stays as it is");
});

test("only what reaches the floor is laid on it", () => {
  const floor = new Floor(lampUniforms());
  const decal = { name: "d", textures: [null, null], upright: false, multiplies: false, tile: [0, 0], left_out: [] };
  floor.load([decal], () => null);
  const mark = (z, reach) => ({ decal: 0, values: Float32Array.from({ length: 28 }, (_, i) => ({ 2: z, 3: reach })[i] ?? 0) });
  floor.show([mark(0, 10), mark(9, 10), mark(11, 10), mark(-11, 10)]);
  floor.place({ clip: new THREE.Matrix4(), eye: new THREE.Vector3() });
  assert.equal(floor.group.children.filter((m) => m.visible).length, 2);
});

test("a picture on the floor repeats by its size in the world", () => {
  const floor = new Floor(lampUniforms());
  const of = (tile) => {
    floor.load([{ name: "d", textures: [null, null], upright: false, multiplies: false, tile, left_out: [] }], () => null);
    floor.show([{ decal: 0, values: Float32Array.from({ length: 28 }, (_, i) => (i === 3 ? 10 : 0)) }]);
    floor.place({ clip: new THREE.Matrix4(), eye: new THREE.Vector3() });
    return floor.group.children.find((m) => m.visible && m.material.fragmentShader.includes("rows")).material.fragmentShader;
  };
  assert.match(of([400, 0]), /uv\[0\] = \(uv\[0\] - 0\.5\) \/ \(length\(rows\[0\]\.xyz\) \* 400\.0000\) \+ 0\.5;/);
  assert.doesNotMatch(of([400, 0]), /uv\[1\] =/);
  assert.doesNotMatch(of([0, 0]), /uv\[/);
});

/** How often the graphics card gives something back. */
const freed = (...all) => {
  const n = { count: 0 };
  all.forEach((g) => g.addEventListener("dispose", () => n.count++));
  return n;
};

test("models and cables give their memory back", () => {
  const s = new Statues([[piece, piece]], [surface()], () => null, lampUniforms());
  s.show([{ items: [item(0, 1), item(0, 2, { piece: 1 })], bones: still, turn: 0 }]);
  s.place({ clip: new THREE.Matrix4(), eye: new THREE.Vector3() });
  const pieces = freed(...s.group.children.map((m) => m.geometry));
  s.dispose();
  assert.equal(pieces.count, 2);
  const cable = new Cable(renderer({ draws: "cables" }), surface(), () => null, lampUniforms());
  const buffers = freed(cable.mesh.geometry);
  const b = { ...batch(1, [], {}, STRIP), values: new Float32Array(65), lies: [1, 1, 0, 0] };
  cable.show(b);
  cable.show(b);
  assert.equal(buffers.count, 2, "each frame's before the next");
  cable.dispose();
  assert.equal(buffers.count, 3);
});

test("the light of an effect goes with it", () => {
  const lamps = lampUniforms();
  setLamps(lamps, [new Float32Array(16)]);
  const scene = Object.assign(Object.create(EffectScene.prototype), { behind: [], layers: [], cables: [], statues: [], ground: new Floor(lamps), lamps, uploads: null });
  scene.clear();
  assert.equal(lamps.lampCount.value, 0);
});

test("sprites are drawn in their turns, not in the order of the file", () => {
  const lamps = lampUniforms();
  const [scene, glow] = [new THREE.Scene(), new THREE.Scene()];
  const s = Object.assign(Object.create(EffectScene.prototype), { behind: [], layers: [], cables: [], statues: [], scene, glow, ground: new Floor(lamps), lamps, uploads: null, light: "map" });
  const renderers = [2, 0, 1].map((turn, index) => renderer({ index, turn }));
  s.load({ renderers, models: [], surfaces: [], decals: [] }, [picture()]);
  const of = (mesh) => s.layers.find((l) => l.mesh === mesh).info.index;
  assert.deepEqual(scene.children.toSorted((a, b) => a.renderOrder - b.renderOrder).map(of), [1, 2, 0]);
});

test("what multiplies is under all others, but takes its turn where something bends the scene", () => {
  const layer = (over, instanceCount = 1) => ({ info: renderer({ glow: false, ...over }), mesh: { geometry: { instanceCount } } });
  const orders = (...layers) => (putInOrder(layers), layers.map((l) => l.mesh.renderOrder));
  const [bends, times] = [{ refract: { solid: false }, turn: 3 }, layer({ blend: "mod2x", turn: 5 })];
  assert.deepEqual(orders(layer({ turn: 0 }), times), [TURNS, UNDER]);
  assert.deepEqual(orders(layer(bends), times), [TURNS + 3, TURNS + 5]);
  assert.deepEqual(orders(layer(bends, 0), times), [TURNS + 3, UNDER], "one that shows nothing");
  assert.deepEqual(orders(layer({ ...bends, glow: true }), times), [TURNS + 3, UNDER], "in another picture");
  assert.deepEqual(orders(layer({ ...bends, blend: "mod2x" })), [TURNS + 3]);
});

test("only what gets lost before the dark is shown on grey", () => {
  const picture = (...light) => new Uint8ClampedArray(light.flatMap((v) => [v, v, v, 255]));
  assert.equal(seenIn(picture(11, 11, 11), picture(0, 40, 200)), 2, "black on nearly black is not seen");
  assert.equal(seenIn(picture(110, 110, 110), picture(0, 120, 200)), 2);
  assert.deepEqual([clearer(0, 0), clearer(0, 5), clearer(100, 150), clearer(100, 90), clearer(10, 400)], ["dark", "grey", "dark", "dark", "grey"]);
});

test("the view steps back for fixed places and never nearer", () => {
  assert.equal(farthest({ at: [[0, 3, 4], [1, 0, 0]], point: 0 }, []), 15);
  assert.equal(farthest({ at: [[0, 3, 4]], point: 2 }, [{ point: 2, start: [10, 0, 0] }]), 45);
  const view = (from, target = [0, 0, 0]) => {
    const s = Object.assign(Object.create(EffectScene.prototype), { camera: new THREE.PerspectiveCamera(), grid: new THREE.Group(), controls: { target: new THREE.Vector3(...target), update() {} } });
    s.camera.position.set(...from);
    return s;
  };
  const near = view([0, 0, 1]);
  near.widen(100);
  assert.ok(Math.abs(near.camera.position.z - 2.54) < 1e-6 && Math.abs(near.camera.position.x) < 1e-9, "from the same side");
  const far = view([0, 3, 4], [0.1, 0, 0]);
  far.widen(100);
  assert.deepEqual(far.camera.position.toArray(), [0, 3, 4]);
  const aside = view([5, 0, 3], [5, 0, 0]);
  aside.widen(100);
  assert.deepEqual(aside.controls.target.toArray(), [0, 0, 0], "turned back to the places");
});
