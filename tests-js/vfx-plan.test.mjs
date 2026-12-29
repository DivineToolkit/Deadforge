import test from "node:test";
import assert from "node:assert/strict";
import { ahead, catchUp, colorsOf, drawnAlike, planOf, textureKey } from "../src/vfx/plan.ts";

const node = (path, children = [], more = {}) => ({ path, found: true, disabled: false, end_cap: false, delay: 0, draws: ["C_OP_RenderSprites"], children, ...more });
const root = (path, children, uses = []) => ({ ...node(path, children), uses });

test("a recolor changes what plays: each file once, read or not, and nothing turned off", () => {
  const tree = root("a", [node("b", [node("c")], { draws: [] }), node("c"), node("off", [node("d")], { disabled: true }), node("gone", [], { found: false }), node("gone", [], { found: false })], [{ by: "x" }]);
  assert.deepEqual(planOf(tree, "a"), { path: "a", part: [], by: { by: "x" }, files: ["a", "b", "c"], drawn: ["a", "c"], ends: 0, unread: 1 });
});

test("an ending is recolored too, but not one the game never starts", () => {
  const end = (path, children, more) => node(path, children, { end_cap: true, ...more });
  const tree = root("a", [node("b"), end("b"), end("end", [node("spark"), end("never")]), end("off", [], { disabled: true }), end("gone", [], { found: false })]);
  const { files, drawn, ends, unread } = planOf(tree, "a");
  assert.deepEqual({ files, drawn, ends, unread }, { files: ["a", "b", "end", "spark"], drawn: ["a", "b", "end", "spark"], ends: 2, unread: 1 }, "b plays before the end too");
});

test("an effect inside another plays there and is recolored alone", () => {
  const tree = root("home", [node("x"), node("b", [node("c")])]);
  assert.deepEqual(planOf(tree, "b"), { path: "home", part: [1], by: null, files: ["b", "c"], drawn: ["b", "c"], ends: 0, unread: 0 });
  assert.equal(planOf(tree, "other"), null);
});

test("no change shows the mod as it is", () => {
  assert.equal(colorsOf({ mode: "shift", t: { hue: 0, sat: 1, val: 1 } }), "now");
  const r = { mode: "pick", color: [0, 0, 255], keepBrightness: true };
  assert.deepEqual(colorsOf(r), { with: r });
});

const player = (tick, more = {}) => ({ tick, waits: false, frame: { finished: false }, ...more });
test("the two pictures show the same moment", () => {
  assert.equal(catchUp(player(100), player(99)), null);
  assert.equal(catchUp(player(100), player(90)), 100);
  assert.equal(catchUp(player(0), player(100)), 0, "both start over");
  assert.equal(catchUp(player(100), player(90, { waits: true })), null, "one jump at a time");
  assert.equal(catchUp(player(100), player(1, { frame: { finished: true } })), null, "what is over stays over");
});

test("the one before waits for the other, but not for one that ended or failed", () => {
  assert.ok(!ahead(player(100), player(99)));
  assert.ok(ahead(player(100), player(98)));
  assert.ok(ahead(player(0), player(0, { waits: true })));
  assert.ok(!ahead(player(0), player(100)), "it starts over first");
  assert.ok(!ahead(player(100), player(50, { frame: { finished: true } })));
  assert.ok(!ahead(player(100), player(50, { fault: "gone" })));
});

const packet = (n) => ({ half: false, sheet: null, mips: [{ width: 1, height: 1, data: new Uint8Array([n, 0, 0, 255]) }] });
test("the picture is built anew only when more than its frames differ", () => {
  const [glow, info] = [packet(1), { renderers: [{ index: 0 }], surfaces: [], decals: [], models: [] }];
  const one = { info, textures: [glow, packet(5)] };
  assert.ok(drawnAlike(one, { info: { ...info }, textures: [glow, packet(5)] }));
  assert.ok(!drawnAlike(one, { info, textures: [glow, packet(6)] }), "a gradient has other colours");
  assert.ok(!drawnAlike(one, { info: { ...info, renderers: [{ index: 1 }] }, textures: one.textures }));
  assert.equal(textureKey({ name: "a gradient of the file" }, 1), null);
  assert.equal(textureKey({ name: "materials/glow.vtex_c" }, 0), "0 materials/glow.vtex_c");
});
