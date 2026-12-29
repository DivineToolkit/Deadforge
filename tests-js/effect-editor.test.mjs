import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { registerHooks } from "node:module";
import { basicParts, basicsOf } from "../src/effect-edit/basics.ts";
import { changeText, dropText, newerFile, settingLabel } from "../src/effect-edit/changes.ts";
import { markAt, marksOf, marksOn } from "../src/effect-edit/marks.ts";
import { appended, backTo, plainPicked, stepped, switched, withItem } from "../src/effect-edit/ops.ts";
import { formulaOf } from "../src/effect-edit/formula.ts";
import { shapeText } from "../src/effect-edit/shapes.ts";
import { emitterName, neededAs, neededFrom, othersOf, newSnapshotText, partNames, sharedText, snapshotText, timesIn, usesOf } from "../src/effect-edit/parts.ts";
import { arranged, firstPlaces, MOST_PLACES, oneMore } from "../src/effect-edit/places.ts";
import { commit, exact } from "../src/effect-edit/typed.ts";
import { blank, brief, choiceNames, howOf, idleText, straight, sourceName, vecHowOf, withHow, withVecHow } from "../src/effect-edit/words.ts";

const source = (path) => readFileSync(new URL(`../src/${path}`, import.meta.url), "utf8");
const part = (index, cls = "C_OP_Decay", list = "m_Operators") => ({ on: "part", list, index, class: cls });
const set = (on, path, value, was = { state: "unset" }) => ({ op: "set", at: { ...on, path }, value: { kind: "float", value }, was });
const fixed = (value) => ({ source: { from: "literal", value }, map: { map: "direct" } });

test("every command that changes an effect counts as an edit, so it can be undone and the stage reloads", () => {
  const labels = source("lib/edits.ts").match(/const EDIT_LABELS[^}]*}/)[0];
  const calls = readdirSync(new URL("../src/effect-edit", import.meta.url)).flatMap((f) => source(`effect-edit/${f}`).match(/"(ability_)?effect_\w+"/g) ?? []);
  const changing = [...new Set(calls)].filter((c) => !/_(open|fields|new_parts|part|first_ops|place_ops|plain_textures|shapes|borrow_plan|slots|put_check|age)"/.test(c)).map((c) => c.slice(1, -1));
  assert.deepEqual(changing.sort(), ["ability_effect_set", "effect_delete", "effect_edit_apply", "effect_edit_borrow", "effect_edit_duplicate", "effect_edit_own", "effect_edit_replay", "effect_edit_revert", "effect_new", "effect_put", "effect_put_alone"]);
  for (const c of changing) assert.match(labels, new RegExp(`\\b${c}: "`));
  // Reading is none.
  assert.doesNotMatch(labels, /effect_edit_(open|fields|new_parts|part|first_ops|place_ops|plain_textures|shapes|borrow_plan)/);
});

test("every way the backend decides a number has a name", () => {
  const kinds = source("lib/commands.gen.ts").split("\nexport type ").find((t) => t.startsWith("Source ="));
  const all = [...kinds.matchAll(/\bfrom: "(\w+)"/g)].map((m) => m[1]);
  assert.ok(all.length > 20 && all.includes("rope_place"), all.join());
  for (const from of all) assert.ok(sourceName({ from }), from);
  assert.deepEqual([false, true].map((reverse) => sourceName({ from: "rope_place", reverse })), ["The particle's place in its rope", "The particle's place in its rope, from the last"]);
});

test("an old version of the file can always be left", () => {
  assert.equal(newerFile({ other_start: false, changes: [{}] }), null);
  assert.equal(newerFile({ other_start: true, changes: [{}] }).way, "replay");
  // Nothing to make again: a replay would be refused for one without a list.
  assert.deepEqual([newerFile({ other_start: true, changes: [] })].map((n) => [n.way, n.button]), [["revert", "Use the new version"]]);
  assert.equal(newerFile({ other_start: true, unlisted: true, changes: [] }).button, "Go back to the original");
});

test("the buttons ask for what they say", () => {
  const target = part(3);
  assert.deepEqual(switched(target, { enabled: true }), { op: "turn", target, enabled: false });
  assert.deepEqual(switched(target, { enabled: false }), { op: "turn", target, enabled: true });
  // Positions in the file, not in the list shown.
  const parts = [{ index: 1 }, { index: 3 }, { index: 7 }];
  assert.deepEqual(stepped(target, parts, 1, -1), { op: "move", target, to: 1 });
  assert.deepEqual(stepped(target, parts, 1, 1), { op: "move", target, to: 7 });
  assert.equal(stepped(target, parts, 0, -1), null);
  assert.equal(stepped(target, parts, 2, 1), null);
  assert.deepEqual(appended({ list: "m_Operators", parts }, "data"), { op: "insert", list: "m_Operators", index: 8, part: "data" });
  assert.equal(appended({ list: "m_Operators", parts: [] }, "data").index, 0);
  const at = { ...target, path: ["m_flX"] };
  const one = { kind: "float", value: 1 };
  const two = { kind: "float", value: 2 };
  assert.deepEqual(backTo(at, { state: "stored", value: one }), { op: "set", at, value: one });
  assert.deepEqual(backTo(at, { state: "unset" }), { op: "reset", at });
  assert.deepEqual(withItem(at, [one, one], 1, two), { op: "set", at, value: { kind: "list", items: [one, two] } });
});

test("a step sends all its changes under its own name", async () => {
  const sent = (globalThis.sentEdits = []);
  const fakes = {
    "../lib/ask": "export const ask = async (q) => (sentEdits.push(q), globalThis.answer);",
    "../lib/call": "export const call = async () => {};",
    "../lib/editCall": "export const editCall = async (cmd, args) => void sentEdits.push([cmd, args]);",
    "../lib/edits": `export const invokeGroup = (label, run) => run(async (cmd, args) => {
        sentEdits.push([label, cmd, args]);
        if (globalThis.answer && !args.drop) throw { said: "No.", drops: [{ path: "particles/deadforge/x/y/mid.vpcf_c", changes: 3, look: true }] };
        return { changed: true };
      });`,
  };
  const hooks = registerHooks({
    resolve: (name, context, next) => (fakes[name] ? { url: `data:text/javascript,${encodeURIComponent(fakes[name])}`, shortCircuit: true } : next(name, context)),
  });
  const { applyEdit, borrow, duplicateEmitter, makeOwn } = await import("../src/effect-edit/api.ts");
  hooks.deregister();
  const ops = [switched(part(3), { enabled: true }), { op: "remove", target: part(1) }];
  assert.deepEqual(await applyEdit("a.vpcf_c", "turn it off", ops), { changed: true });
  assert.deepEqual(sent, [["turn it off", "effect_edit_apply", { path: "a.vpcf_c", label: "turn it off", ops, drop: false }]]);
  sent.length = 0;
  const target = { on: "child", index: 0, name: "b.vpcf" };
  // Copies with changes go only after a yes.
  globalThis.answer = "keep";
  await assert.rejects(applyEdit("a.vpcf_c", "x", ops), (e) => e === "Nothing was changed.");
  assert.deepEqual([sent.length, sent[1].text], [2, dropText([{ path: "mid.vpcf_c", changes: 3, look: true }])]);
  assert.match(sent[1].text, /“mid” with 3 changes and what the Recolor page did/);
  globalThis.answer = "drop";
  await applyEdit("a.vpcf_c", "x", ops);
  assert.deepEqual(sent.slice(2).map((s) => s[2]?.drop), [false, undefined, true]);
  globalThis.answer = undefined;
  sent.length = 0;
  await makeOwn("a.vpcf_c", [0, 2]);
  await duplicateEmitter("a.vpcf_c", target);
  const points = [{ point: 5, fix: "renumber", to: 1 }];
  await borrow("a.vpcf_c", { path: "b.vpcf_c", ways: [["c.vpcf_c", "d.vpcf_c"]] }, points, true, null);
  assert.deepEqual(sent, [["effect_edit_own", { root: "a.vpcf_c", place: [0, 2] }], ["effect_edit_duplicate", { path: "a.vpcf_c", target }], ["effect_edit_borrow", { path: "a.vpcf_c", from: "b.vpcf_c", above: "c.vpcf_c", points, atEnd: true, end: null, piece: undefined }]]);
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

test("fixed keeps what the number comes to, and brief still tells its parts", () => {
  const f = { source: { from: "literal", value: 10 }, map: { map: "times", factor: 0.5 } };
  assert.deepEqual(withHow(f, "fixed"), fixed(5));
  assert.equal(brief({ kind: "float_input", ...f }), "10 times 0.5");
  assert.deepEqual(withHow({ source: { from: "random", min: 2, max: 4 }, map: f.map }, "life").map.output, [1, 2]);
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
    ["Color", null],
    ["Size", "C_INIT_InitFloat"],
    ["Amount", "C_OP_InstantaneousEmitter"],
    ["Lifetime", null],
  ]);
  assert.deepEqual(labels(basicsOf(system, [])).map((l) => l[0]), ["Color", "Size", "Lifetime"]);
});

test("changes read as sentences", () => {
  const sprites = part(0, "C_OP_RenderSprites", "m_Renderers");
  assert.equal(changeText(set(sprites, ["m_flRadiusScale"], 2, { state: "stored", value: { kind: "float", value: 1 } })), "Sprites: radius scale 1 → 2");
  assert.equal(changeText({ op: "reset", at: { on: "system", path: ["m_nMaxParticles"] } }), "this emitter: max particles as the game has it");
  assert.equal(changeText({ op: "remove", target: { on: "child", index: 2, name: "particles/a/my_dust.vpcf" } }), "my dust removed");
  assert.equal(changeText({ op: "insert", list: "m_Renderers", index: 1, part: "", part_class: "C_OP_RenderSprites" }), "Sprites added at place 2");
  const child = { on: "child", index: 0, name: "particles/a/spark.vpcf", path: ["m_ChildRef"] };
  const file = (name) => ({ op: "set", at: child, value: { kind: "file", name }, was: { state: "stored", value: { kind: "file", name: child.name } } });
  assert.equal(changeText(file("particles/deadforge/hat_1/hat/spark.vpcf")), "spark made this effect's own");
  assert.equal(changeText(file("particles/b/my_dust.vpcf")), "spark replaced by my dust");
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

test("a class counts once for each effect that has it", () => {
  const known = new Map([["a", { classes: ["C_OP_Decay", "C_OP_Decay"] }], ["b", { classes: ["C_OP_Decay", "C_OP_SpinUpdate"] }]]);
  assert.deepEqual([...usesOf(known)], [["C_OP_Decay", 2], ["C_OP_SpinUpdate", 1]]);
  assert.equal(usesOf(null).size, 0);
});

test("parts of one list have names of their own", () => {
  const part = (cls, writes = null, texture = null) => ({ class: cls, writes, texture });
  const set = (writes) => part("C_INIT_InitFloat", writes);
  assert.deepEqual(partNames([set(1), set(7), set(3), set(7)]), ["Set a number at birth: lifetime", "Set a number at birth: opacity (1)", "Set a number at birth: size", "Set a number at birth: opacity (2)"]);
  const sprites = (t) => part("C_OP_RenderSprites", null, t);
  assert.deepEqual(partNames([sprites("materials/particle/dust.vtex")]), ["Sprites"]);
  assert.deepEqual(partNames([sprites("materials/particle/dust.vtex"), sprites("materials/smoke.vtex")]), ["Sprites: dust", "Sprites: smoke"]);
  assert.deepEqual(partNames([sprites(null), sprites(null)]), ["Sprites (1)", "Sprites (2)"]);
  // Where it stands is only worth a word beside another.
  assert.deepEqual(partNames([part("C_INIT_CreateWithinSphereTransform", 0)]), ["Start in a sphere"]);
});

test("a copy is told from the emitter it was made from", () => {
  assert.deepEqual(["particles/abilities/a_b.vpcf", "particles/deadforge/m_1/x/a_b.vpcf_c"].map(emitterName), ["a b", "a b (your copy)"]);
});

test("an emitter is shared when others start it, or one above it", () => {
  const node = (path, ...children) => ({ path, children });
  const root = node("hat", node("mid", node("spark")), node("dust"));
  const known = new Map(Object.entries({ hat: ["boss"], mid: ["hat", "other"], spark: ["mid"], dust: ["hat", "mid"] }).map(([p, parents]) => [p, { parents }]));
  assert.deepEqual(othersOf(root, [0], known), ["other"]);
  assert.deepEqual(othersOf(root, [0, 0], known), ["other"]);
  assert.deepEqual(othersOf(root, [1], known), []);
  assert.deepEqual(othersOf(root, [], known), ["boss"]);
  assert.deepEqual(othersOf(root, [0], null), []);
});

test("places are laid out around the middle, each as far from the next", () => {
  assert.deepEqual(arranged("row", 3, 20), [[0, 20, 0], [0, 0, 0], [0, -20, 0]]);
  assert.deepEqual(arranged("grid", 5, 10), [[5, 10, 0], [5, 0, 0], [5, -10, 0], [-5, 10, 0], [-5, 0, 0]]);
  for (const shape of ["row", "ring", "grid"]) {
    assert.deepEqual(arranged(shape, 1, 20), [[0, 0, 0]]);
    for (const n of [2, 6, MOST_PLACES]) {
      const at = arranged(shape, n, 20);
      assert.equal(new Set(at.map(String)).size, n);
      assert.ok(Math.abs(Math.hypot(at[1][0] - at[0][0], at[1][1] - at[0][1]) - 20) < 0.02);
    }
  }
  const middle = arranged("ring", 6, 20).reduce(([a, b], [x, y]) => [a + x, b + y], [0, 0]);
  assert.ok(Math.hypot(...middle) < 0.05);
});

test("one more place goes on in the same way, never on top of the last", () => {
  assert.deepEqual(oneMore([[0, 20, 0], [0, 0, 5]]), [[0, 20, 0], [0, 0, 5], [0, -20, 10]]);
  assert.deepEqual(oneMore([[1, 2, 3]]), [[1, 2, 3], [1, -18, 3]]);
  assert.deepEqual(oneMore([[1, 2, 3], [1, 2, 3]])[2], [1, -18, 3]);
});

test("a stream starts over at the first place, one burst does not", () => {
  const doc = (...emitters) => ({ lists: [{ list: "m_Emitters", parts: emitters.map(([cls, enabled], index) => ({ index, class: cls, enabled })) }], places: { fixed: null, point: 3, others: [], movers: [] } });
  const burst = ["C_OP_InstantaneousEmitter", true];
  const stream = (on) => ["C_OP_ContinuousEmitter", on];
  const at = [[0, 0, 0]];
  assert.deepEqual(firstPlaces(doc(burst), at), { at, point: 3, again: false });
  assert.deepEqual([doc(burst, stream(false)), doc(burst, stream(true)), doc(stream(true)), doc()].map((d) => firstPlaces(d, at).again), [false, true, true, true]);
});

test("a flat normal texture makes its layer a normal map", () => {
  const on = part(0, "C_OP_RenderSprites", "m_Renderers");
  const at = (...path) => ({ ...on, path });
  const file = "materials/flat.vtex";
  const use = { op: "set", at: at("m_vecTexturesInput", 1, "m_nTextureType"), value: { kind: "choice", choice: "NORMAL" } };
  const picked = (path, layer) => plainPicked(at(...path), { file, name: "", what: "", look: "", layer });
  const put = (...path) => ({ op: "set", at: at(...path), value: { kind: "file", name: file } });
  assert.deepEqual(picked(["m_vecTexturesInput", 1, "m_hTexture"], "NORMAL"), [put("m_vecTexturesInput", 1, "m_hTexture"), use]);
  assert.deepEqual(picked(["m_vecTexturesInput", 1, "m_hTexture"]), [put("m_vecTexturesInput", 1, "m_hTexture")]);
  assert.deepEqual(picked(["m_hTexture"], "NORMAL"), [put("m_hTexture")]);
});

test("a part that works something out says what it does", () => {
  const s = (field, value, state = "stored") => ({ field, value, state });
  const pick = (choice) => s("m_nExpression", { kind: "choice", choice });
  const num = (field, source, map = { map: "direct" }) => s(field, { kind: "float_input", source, map });
  const out = (n) => s("m_nOutputField", { kind: "int", value: n });
  const point = { from: "point", point: 1, component: 2 };
  const two = [num("m_flInput1", { from: "attribute", attribute: 7 }), num("m_flInput2", point, { map: "times", factor: 0.5 }), out(3)];
  const say = (cls, all) => formulaOf(cls, all)?.text;
  const op = "C_OP_SetAttributeToScalarExpression";
  assert.equal(say(op, [pick("SCALAR_EXPRESSION_MUL"), ...two]), "Size becomes opacity × (z of control point 1 × 0.5).");
  const by = (choice) => s("m_nSetMethod", { kind: "choice", choice });
  assert.equal(say(op, [pick("SCALAR_EXPRESSION_ADD"), ...two, by("PARTICLE_SET_SCALE_CURRENT_VALUE")]), "Size is multiplied at every step by this: opacity + (z of control point 1 × 0.5).");
  assert.equal(say("C_INIT_SetAttributeToScalarExpression", [pick("SCALAR_EXPRESSION_INPUT_1"), ...two, by("PARTICLE_SET_ADD_TO_CURRENT_VALUE")]), "Size grows by this: opacity.");
  assert.deepEqual(formulaOf(op, [pick("SCALAR_EXPRESSION_INPUT_1"), ...two]).idle, ["the second input"]);
  assert.deepEqual(formulaOf(op, [pick("SCALAR_EXPRESSION_LT"), ...two]).idle, []);
  // Nothing stored for an input is 0.
  assert.equal(say(op, [pick("SCALAR_EXPRESSION_GT"), two[0], s("m_flInput2", null, "default"), out(3)]), "Size becomes 1 while opacity is more than 0, else 0.");

  const vec = (field, input) => s(field, { kind: "vec_input", input });
  const [here, there] = [vec("m_vecInput1", { from: "point", point: 0, scale: [1, 1, 1] }), vec("m_vecInput2", { from: "point", point: 1, scale: [1, 1, 1] })];
  const to = [s("m_nOutputCP", { kind: "int", value: 10 }), s("m_nOutVectorField", { kind: "int", value: 1 })];
  const from = "C_OP_SetControlPointFieldFromVectorExpression";
  assert.equal(say(from, [pick("VECTOR_FLOAT_EXPRESSION_DISTANCE"), here, there, ...to]), "y of control point 10 becomes the distance from control point 0 to control point 1.");
  assert.deepEqual(formulaOf(from, [pick("VECTOR_FLOAT_EXPRESSION_INPUT1_NOISE"), here, there, ...to]).idle, ["the second input"]);
  // The new number may come a little at each step.
  const field = "C_OP_SetControlPointFieldToScalarExpression";
  const step = (...more) => say(field, [pick("SCALAR_EXPRESSION_ADD"), ...two, ...to, ...more]);
  const share = (value) => num("m_flInterpolation", { from: "literal", value });
  const sum = "y of control point 10 becomes opacity + (z of control point 1 × 0.5).";
  assert.deepEqual([step(), step(share(1))], [sum, sum]);
  assert.equal(step(share(0.1)), `${sum} At each step it goes only 10% of the way there.`);
  assert.equal(step(share(0)), `${sum} Its interpolation is 0, so it never gets there.`);
  assert.equal(step(num("m_flInterpolation", point)), `${sum} At each step it goes only part of the way there: z of control point 1, where 1 is all of it.`);
  // The set method comes before the remap here.
  const length = (cls, method) => say(cls, [pick("VECTOR_FLOAT_EXPRESSION_INPUT1_LENGTH"), vec("m_vInput1", { from: "point", point: 3, scale: [1, 1, 1] }), out(3), by(method), num("m_flOutputRemap", point, { map: "times", factor: 2 })]);
  const add = "PARTICLE_SET_ADD_TO_CURRENT_VALUE";
  assert.equal(length("C_OP_SetFloatAttributeToVectorExpression", add), "Size grows at every step by this: the length of control point 3. The new size is then remapped, each time anew.");
  assert.equal(length("C_INIT_SetFloatAttributeToVectorExpression", add), "Size grows by this: the length of control point 3. The new size is then remapped.");
  assert.equal(length("C_OP_SetFloatAttributeToVectorExpression", "PARTICLE_SET_REPLACE_VALUE"), "Size becomes the length of control point 3, then remapped.");
  assert.equal(formulaOf("C_OP_Decay", []), null);
  assert.equal(formulaOf(op, [pick("SCALAR_EXPRESSION_UNINITIALIZED"), ...two]), null);
});

test("a part that works by a snapshot says where it comes from", () => {
  const burst = "C_OP_InstantaneousEmitter";
  const take = "C_INIT_InitFromCPSnapshot";
  assert.match(newSnapshotText(burst, "One particle for each point of a snapshot"), /until a snapshot is chosen/);
  assert.match(newSnapshotText(take, ""), /until a snapshot is chosen/);
  assert.deepEqual([newSnapshotText(burst, "A burst of particles"), newSnapshotText("C_OP_Decay", "")], [null, null]);
  const at = (more) => ({ list: "", index: 0, point: 5, made_by: null, chosen_at: null, ...more });
  assert.equal(snapshotText(take, at({ made_by: "C_OP_LightningSnapshotGenerator" })), "Its snapshot is the one that “Draw a lightning bolt” of this emitter makes, at control point 5.");
  assert.equal(snapshotText(take, at({ chosen_at: 5 })), "Its snapshot is the one chosen in the emitter's own settings, at control point 5.");
  assert.equal(snapshotText(take, at({ chosen_at: 0 })), "Does nothing until control point 5 has a snapshot. The emitter's own settings put one on control point 0, not on this one. The effect above can also give it.");
  assert.equal(snapshotText(burst, at()), "Gives nothing until control point 5 has a snapshot. The emitter's own settings can put one there, or the effect above.");
  assert.match(snapshotText("C_OP_MaintainEmitter", at()), /^Goes by its own number while control point 5 has no snapshot\./);
  const need = (more) => ({ is_open: true, is_value: false, is_place: false, is_snapshot: false, no_snapshot: false, code: null, ...more });
  const [points, both] = [need({ is_snapshot: true, no_snapshot: true }), need({ is_snapshot: true, no_snapshot: true, is_place: true, code: "the place of the effect" })];
  assert.deepEqual([neededAs(points), neededAs(both), neededAs(need({ is_place: true })), neededAs(need({ is_value: true }))], ["The points of a snapshot", "A place and the points of a snapshot", "A place", "Numbers or a color"]);
  assert.equal(neededFrom(points), "Nothing in the effect puts a snapshot there. One comes from the emitter's own settings or from the effect above.");
  assert.doesNotMatch(neededFrom(need({ is_snapshot: true })), /snapshot/, "a part makes it, only the place is open");
  assert.match(neededFrom(both), /^The game's code usually sets it to the place of the effect\. Nothing in the effect/);
  assert.match(neededFrom(need()), /^It stays at 0/);
});

test("a setting of a drawing part that does nothing says so", () => {
  assert.match(idleText("C_OP_RenderSprites", "m_nOrientationControlPoint"), /changes nothing/);
  assert.match(idleText("C_OP_RenderRopes", "m_nFogType"), /Only “disabled”/);
  assert.deepEqual([idleText("C_OP_RenderSprites", "m_flRadiusScale"), idleText("C_OP_PositionLock", "m_nOrientationControlPoint")], [null, null]);
});

test("every way to work something out has words", () => {
  const all = {
    SCALAR: ["ADD", "SUBTRACT", "MUL", "DIVIDE", "INPUT_1", "MIN", "MAX", "MOD", "EQUAL", "GT", "LT"],
    VECTOR: ["ADD", "SUBTRACT", "MUL", "DIVIDE", "INPUT_1", "MIN", "MAX", "CROSSPRODUCT", "LERP"],
    VECTOR_FLOAT: ["DOTPRODUCT", "DISTANCE", "DISTANCESQR", "INPUT1_LENGTH", "INPUT1_LENGTHSQR", "INPUT1_NOISE"],
  };
  for (const [kind, names] of Object.entries(all)) {
    const choices = ["UNINITIALIZED", ...names].map((n) => `${kind}_EXPRESSION_${n}`);
    const shown = choiceNames(choices);
    assert.deepEqual(shown.map(([c]) => c), choices.slice(1));
    assert.equal(new Set(shown.map(([, name]) => name)).size, names.length);
    for (const choice of choices.slice(1)) assert.ok(formulaOf("C_OP_SetAttributeToScalarExpression", [{ field: "m_nExpression", value: { kind: "choice", choice }, state: "stored" }]), choice);
  }
});

test("a snapshot is told by its points and what they carry", () => {
  const shape = { file: "particles/models/sign_fx.vsnap", points: 1200, holds: ["position", "normal", "skinning"], size: [10.4, 0, 88.6], dots: [] };
  assert.deepEqual(shapeText(shape), { name: "sign fx", what: "1,200 points, 10 × 0 × 89 units, with directions and the bones of its model" });
});
