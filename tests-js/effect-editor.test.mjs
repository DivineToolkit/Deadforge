import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { basicParts, basicsOf } from "../src/effect-edit/basics.ts";
import { changeText, settingLabel } from "../src/effect-edit/changes.ts";
import { markAt, marksOf, marksOn } from "../src/effect-edit/marks.ts";
import { sharedText, timesIn } from "../src/effect-edit/parts.ts";
import { commit, exact } from "../src/effect-edit/typed.ts";
import { blank, brief, choiceNames, howOf, straight, vecHowOf, withHow, withVecHow } from "../src/effect-edit/words.ts";

const source = (path) => readFileSync(new URL(`../src/${path}`, import.meta.url), "utf8");
const part = (index, cls = "C_OP_Decay", list = "m_Operators") => ({ on: "part", list, index, class: cls });
const set = (on, path, value, was = { state: "unset" }) => ({ op: "set", at: { ...on, path }, value: { kind: "float", value }, was });
const fixed = (value) => ({ source: { from: "literal", value }, map: { map: "direct" } });

test("every command that changes an effect counts as an edit, so it can be undone and the stage reloads", () => {
  const labels = source("lib/edits.ts").match(/const EDIT_LABELS[^}]*}/)[0];
  const calls = readdirSync(new URL("../src/effect-edit", import.meta.url)).flatMap((f) => source(`effect-edit/${f}`).match(/"effect_edit_\w+"/g) ?? []);
  const changing = [...new Set(calls)].filter((c) => !/_(open|fields)"/.test(c)).map((c) => c.slice(1, -1));
  assert.deepEqual(changing.sort(), ["effect_edit_apply", "effect_edit_revert"]);
  for (const c of changing) assert.match(labels, new RegExp(`\\b${c}: "`));
  // Reading is none.
  assert.doesNotMatch(labels, /effect_edit_(open|fields)/);
});

test("a mark stays on its part when others are removed, copied, added or moved", () => {
  const at = (changes) => marksOf([set(part(3), ["m_flX"], 1), ...changes]).filter((m) => !m.whole).map((m) => m.on.index);
  assert.deepEqual(at([]), [3]);
  assert.deepEqual(at([{ op: "remove", target: part(1) }]), [2]);
  assert.deepEqual(at([{ op: "remove", target: part(5) }]), [3]);
  assert.deepEqual(at([{ op: "remove", target: part(3) }]), []);
  assert.deepEqual(at([{ op: "duplicate", target: part(3) }]), [3]);
  assert.deepEqual(at([{ op: "duplicate", target: part(2) }]), [4]);
  assert.deepEqual(at([{ op: "insert", list: "m_Operators", index: 3, part: "" }]), [4]);
  assert.deepEqual(at([{ op: "move", target: part(3), to: 0 }]), [0]);
  assert.deepEqual(at([{ op: "move", target: part(0), to: 3 }]), [2]);
  assert.deepEqual(at([{ op: "move", target: part(5), to: 1 }]), [4]);
  // Another list, and the children, number on their own.
  assert.deepEqual(at([{ op: "remove", target: part(0, "x", "m_Renderers") }, { op: "remove", target: { on: "child", index: 0, name: "a" } }]), [3]);
});

test("a changed setting can go back to what it was, and one inside it marks it too", () => {
  const was = { state: "stored", value: { kind: "float", value: 7 } };
  const marks = marksOf([set(part(0), ["m_flX"], 1, was), set(part(0), ["m_flX"], 2, { state: "stored", value: { kind: "float", value: 1 } }), set(part(0), ["m_list", 1, "m_flY"], 3, was)]);
  assert.deepEqual(markAt(marks, ["m_flX"]).was, was);
  assert.equal(markAt(marks, ["m_list"]).path.length, 3);
  // The entry may have another number since.
  assert.equal(markAt(marks, ["m_list", 1, "m_flY"]).was, undefined);
  assert.equal(markAt(marks, ["m_flZ"]), undefined);
  assert.equal(marksOn(marks, part(1)).length, 0);
  assert.equal(markAt(marksOf([set(part(0), ["m_flX"], 1, { state: "unreadable" })]), ["m_flX"]).was, undefined);
});

test("a duplicated emitter is told to share its file, on both", () => {
  const node = (path, ...children) => ({ path, children });
  const root = node("hat", node("smoke"), node("smoke"), node("dust"), node("mid", node("path"), node("path"), node("path")));
  assert.deepEqual([[], [0], [1], [2], [3, 0], [3, 2]].map((p) => timesIn(root, p)), [1, 2, 2, 1, 3, 3]);
  assert.equal(sharedText(1), null);
  assert.equal(sharedText(2), "This effect starts this emitter twice. What you change here changes the other one as well.");
  assert.match(sharedText(3), /3 times\. What you change here changes all of them\./);
  assert.match(source("effect-edit/EffectEditor.tsx"), /sharedText\(timesIn\(root, chosen\)\)/);
});

test("another way to decide a number keeps the number", () => {
  const five = fixed(5);
  assert.equal(howOf(five), "fixed");
  for (const how of ["random", "life", "age"]) {
    const next = withHow(five, how);
    assert.equal(howOf(next), how);
    assert.deepEqual(next.map.map === "remap" ? next.map.output : [next.source.min, next.source.max], [5, 5]);
    assert.deepEqual(withHow(next, "fixed"), five);
  }
  assert.equal(howOf(withHow(five, "point")), "point");
  assert.equal(howOf({ source: { from: "particle_speed" }, map: { map: "direct" } }), "other");
  assert.equal(howOf({ ...five, map: { map: "times", factor: 2 } }), "other");
});

/** A number field over an effect that stores `keep(v)`. */
function field(value, keep = (v) => v) {
  const sent = [];
  const now = { text: exact(value), shown: exact(value), sent: null, read: (t) => (t.trim() && Number.isFinite(Number(t)) ? Number(t) : null), show: exact };
  now.put = async (v) => {
    sent.push(v);
    await null;
    now.shown = exact(keep(v));
  };
  const bad = [];
  return { now, sent, bad, type: (t) => (now.text = t), enter: () => commit(now, (t) => (now.text = t), (b) => bad.push(b)) };
}

test("a number typed in other words settles and is no change", async () => {
  for (const [value, text] of [[2, "2.0"], [0.10000000149011612, "0.100"], [0.5, "5e-1"]]) {
    const f = field(value);
    f.type(text);
    await f.enter();
    assert.deepEqual([f.now.text, f.sent], [f.now.shown, []]);
  }
});

test("a typed number goes in once and the field shows what the effect holds", async () => {
  assert.deepEqual([0.5, 0.50001, 0.00001, 1234567, 0.10000000149011612].map(exact), ["0.5", "0.50001", "0.00001", "1234567", "0.1"]);
  const f = field(0.5, Math.fround);
  f.type("0.50001");
  await Promise.all([f.enter(), f.enter()]);
  await f.enter();
  assert.deepEqual([f.now.text, f.now.shown, f.sent], ["0.50001", "0.50001", [0.50001]]);
  // Held differently: a percentage of 255 steps.
  const g = field(50.2, (v) => Math.round((Math.round((v / 100) * 255) / 255) * 1000) / 10);
  g.type("50.3");
  await g.enter();
  assert.deepEqual([g.now.text, g.now.shown], ["50.2", "50.2"]);
});

test("what cannot go in stops saving, and a refused number goes back", async () => {
  const f = field(1);
  f.type("abc");
  await assert.rejects(f.enter(), (e) => e.startsWith('"abc" cannot be put into the effect.'));
  assert.deepEqual([f.now.text, f.bad], ["abc", [true]]);
  f.type("3");
  f.now.put = () => Promise.reject("no");
  await assert.rejects(f.enter(), (e) => e === "no");
  assert.deepEqual([f.now.text, f.now.sent], ["1", null]);
});

test("more typed while a number goes in is kept", async () => {
  const f = field(1);
  f.type("2");
  const first = f.enter();
  f.type("25");
  await first;
  assert.equal(f.now.text, "25");
  await f.enter();
  assert.deepEqual([f.sent, f.now.shown], [[2, 25], "25"]);
});

test("another way to decide a colour keeps the colour", () => {
  const red = { from: "color", color: [200, 10, 20, 255] };
  assert.deepEqual(withVecHow(red, "gradient").stops.map((s) => s.color), [red.color, red.color]);
  assert.deepEqual(withVecHow(withVecHow(red, "gradient"), "color"), red);
  // Numbers count as they are, a colour as parts of 255.
  assert.deepEqual(withVecHow({ from: "color", color: [255, 51, 0, 255] }, "fixed"), { from: "literal", value: [1, 0.2, 0] });
  assert.deepEqual(withVecHow({ from: "color", color: [255, 51, 0, 255] }, "random"), { from: "random", min: [1, 0.2, 0], max: [1, 0.2, 0] });
  assert.deepEqual(withVecHow({ from: "gradient", stops: [] }, "fixed").value, [1, 1, 1]);
  for (const how of ["fixed", "random", "components"]) assert.deepEqual(withVecHow(withVecHow(red, how), "color"), red);
  for (const how of ["color", "fixed", "random", "gradient", "point", "components"]) assert.equal(vecHowOf(withVecHow(red, how)), how);
  // Numbers no colour can hold.
  assert.deepEqual(withVecHow({ from: "literal", value: [-4, 1.5, 0.5] }, "color").color, [0, 255, 128, 255]);
});

test("a curve goes straight between its points, whatever order they come in", () => {
  const c = straight([[1, 0], [0, 4], [0.5, 6]]);
  assert.deepEqual(c.keys.map((k) => [k.x, k.y, k.slope_in, k.slope_out]), [[0, 4, 4, 4], [0.5, 6, 4, -12], [1, 0, -12, -12]]);
  assert.deepEqual([c.min, c.max, c.tangents.length], [[0, 0], [1, 6], 3]);
  assert.ok(straight([[0, 1], [0, 2]]).keys.every((k) => Number.isFinite(k.slope_in) && Number.isFinite(k.slope_out)));
});

test("choices lose the start they share and the ones only the engine counts with", () => {
  const modes = ["PF_RANDOM_MODE_INVALID", "PF_RANDOM_MODE_CONSTANT", "PF_RANDOM_MODE_VARYING", "PF_RANDOM_MODE_COUNT"];
  assert.deepEqual(choiceNames(modes), [["PF_RANDOM_MODE_CONSTANT", "constant"], ["PF_RANDOM_MODE_VARYING", "varying"]]);
  assert.equal(choiceNames(modes, "PF_RANDOM_MODE_COUNT").length, 3);
  assert.deepEqual(choiceNames(["A_ADD", "A_ADD_SELF"]).map((c) => c[1]), ["add", "add self"]);
  assert.deepEqual(choiceNames(["ONLY_ONE"]), [["ONLY_ONE", "only one"]]);
});

test("the basics come from the parts that write them, and from the emitter only when none does", () => {
  const setting = (field, value, state = "stored") => ({ field, state, value });
  const doc = {
    lists: [
      { list: "m_Initializers", parts: [{ index: 0, class: "C_INIT_InitFloat", enabled: true }, { index: 1, class: "C_INIT_InitFloat", enabled: false }, { index: 2, class: "C_INIT_PositionOffset", enabled: true }] },
      { list: "m_Emitters", parts: [{ index: 0, class: "C_OP_InstantaneousEmitter", enabled: true }] },
    ],
  };
  const parts = basicParts(doc);
  assert.deepEqual(parts.map((p) => [p.class, p.on.index]), [["C_INIT_InitFloat", 0], ["C_OP_InstantaneousEmitter", 0]]);
  const system = [setting("m_ConstantColor", null, "default"), setting("m_flConstantRadius", null), setting("m_flConstantLifespan", null, "default")];
  const size = [setting("m_InputValue", { kind: "float_input", ...fixed(3) }), setting("m_nOutputField", { kind: "int", value: 3 }, "default")];
  const burst = [setting("m_nParticlesToEmit", null)];
  const labels = (all) => all.map((b) => [b.label, b.of]);
  assert.deepEqual(labels(basicsOf(system, [{ ...parts[0], settings: size }, { ...parts[1], settings: burst }])), [
    ["Colour", null],
    ["Size", "C_INIT_InitFloat"],
    ["Amount", "C_OP_InstantaneousEmitter"],
    ["Lifetime", null],
  ]);
  assert.deepEqual(labels(basicsOf(system, [])).map((l) => l[0]), ["Colour", "Size", "Lifetime"]);
});

test("changes read as sentences", () => {
  const sprites = part(0, "C_OP_RenderSprites", "m_Renderers");
  assert.equal(changeText(set(sprites, ["m_flRadiusScale"], 2, { state: "stored", value: { kind: "float", value: 1 } })), "Sprites: radius scale 1 → 2");
  assert.equal(changeText({ op: "reset", at: { on: "system", path: ["m_nMaxParticles"] } }), "this emitter: max particles as the game has it");
  assert.equal(changeText({ op: "remove", target: { on: "child", index: 2, name: "particles/a/my_dust.vpcf" } }), "my dust removed");
  assert.equal(settingLabel({ ...sprites, path: ["m_vecTexturesInput", 0, "m_hTexture"] }), "change textures 1, texture of Sprites");
  assert.equal(brief({ kind: "float_input", ...withHow(fixed(5), "random") }), "5 to 5, random");
  assert.equal(brief({ kind: "vec_input", input: { from: "color", color: [1, 2, 3, 255] } }), "1, 2, 3");
  const point = (factor) => ({ kind: "float_input", source: { from: "point", point: 1, component: 0 }, map: { map: "times", factor } });
  assert.equal(changeText(set(sprites, ["m_flRadiusScale"], 2, { state: "stored", value: point(0.99) })), "Sprites: radius scale control point 1 times 0.99 → 2");
  assert.equal(brief({ ...fixed(10), kind: "float_input", map: { map: "times", factor: 0.1 } }), "10 times 0.1");
});

test("a value the file does not have can be begun, but for those only the game knows", () => {
  for (const takes of ["bool", "int", "attribute", "float", "vector", "color", "text", "file", "float_input", "vec_input", "curve", "gradient"]) assert.ok(blank({ takes }), takes);
  assert.deepEqual(blank({ takes: "choice", choices: ["A_ONE"] }), { kind: "choice", choice: "A_ONE" });
  assert.equal(blank({ takes: "choice", choices: [] }), null);
  assert.equal(blank({ takes: "object" }), null);
});
