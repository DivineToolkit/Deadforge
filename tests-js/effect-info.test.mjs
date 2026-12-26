import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { countParts, countText, madeAlike, nothingSeen, nothingTogether, standText, tinyText, verdict, whyNotOver } from "../src/effects/info.ts";
import { inShort, remarks, RULES } from "../src/effects/remarks.ts";

const part = (c, state = "exact") => ({ index: 0, class: c, state, reasons: [], runs: "always", settings: [] });
const point = (n) => ({ point: n, is_place: true, is_value: false, classes: [], start: [0, 0, 0], from: "open", filed: null, code: null, hint: null, attach: null });
const info = (more = {}) => ({
  session: 1,
  table: { state: "verified", why: null },
  lists: [
    { name: "Emitters", parts: [part("C_OP_InstantaneousEmitter")] },
    { name: "Renderers", parts: [part("C_OP_RenderSprites")] },
  ],
  system: [],
  children: [],
  points: [],
  probe: { ends: 1, most_alive: 3, most_drawn: 3, reach: 10, distance: 40, lit: false },
  ...more,
});
test("what is turned off stays off only while the parts are the same", () => {
  const lists = (...classes) => [{ key: "m_Operators", name: "Operators", parts: classes.map((c, index) => ({ ...part(c), index })) }];
  const one = (...c) => ({ path: "a", lists: lists(...c) });
  const joint = (...c) => ({ members: [{ path: "a", place: [], lists: lists(...c) }] });
  for (const made of [one, joint]) {
    assert.equal(madeAlike(made("X", "Y"), made("X", "Y")), true);
    assert.equal(madeAlike(made("X", "Y"), made("Y")), false);
  }
  assert.equal(madeAlike(one("X"), joint("X")), false);
});

const unseen = { ends: null, most_alive: 0, most_drawn: 0, reach: 0, distance: 40, lit: false };

test("the parts are counted; what the file turns off does not count", () => {
  assert.equal(countText(countParts(info())), "All 2 parts run as in the game.");
  const lists = [{ name: "Operators", parts: [part("A"), part("B", "about"), part("C", "missing"), part("D", "off"), part("E", "unsure")] }];
  assert.equal(countText(countParts({ lists })), "1 of 4 parts run as in the game, 1 about right, 1 not compared with it, 1 missing.");
});

const said = (i) => remarks(i).map((r) => `${r.look}: ${r.text} ${r.todo ?? ""}`).join("\n");

test("everything that differs from the game is said, with what to do", () => {
  assert.deepEqual(remarks(info()), []);
  const child = (disabled) => ({ path: "a", found: true, disabled, end_cap: false, delay: 0 });
  assert.match(said(info({ children: [child(false), child(true)] })), /differs: You see one layer. The game plays another with it. Pick “Together”/);
  assert.deepEqual(remarks(info({ children: [child(true)] })), []);
  assert.match(said(info({ table: { state: "missing", why: "x" }, session: null })), /It does not play.*Settings/);
  assert.match(said(info({ table: { state: "missing", why: "x" } })), /plays with other random numbers/);
  assert.match(said(info({ table: { state: "new_build", why: null } })), /same: The game was updated/);
  const open = remarks(info({ points: [{ ...point(1), from: "file" }, point(4), point(5)] }));
  assert.deepEqual(open.map((r) => r.look), ["differs", "maybe"], "what is seen most first");
  assert.match(open[0].todo, /Control points/);
  assert.match(open[0].detail[0], /The game sets control points 4 and 5/);
  assert.match(open[1].detail[0], /Its file sets control point 1/);
  assert.match(said(info({ probe: { ...info().probe, lit: true } })), /light: The map lights it.*moon/);
});

test("a reason of the engine becomes a plain one, with the engine's own words behind it", () => {
  const of = (state, ...reasons) => remarks(info({ lists: [{ name: "Renderers", parts: [{ ...part("C_OP_RenderSprites", state), reasons }] }] }));
  const looks = (...of) => of.map((r) => r.look);
  const bent = of("about", "that it bends nothing where the solid world hides it is likely, not proven", "that one that only adds shows nothing is read from the game's code");
  assert.deepEqual([looks(...bent), bent[0].detail.length], [["same"], 2], "one text for both");
  const dark = of("about", "some of the game's programs for it only darken: when it uses them is not known, so that is left out");
  assert.ok(looks(...dark)[0] === "light" && /left out/.test(dark[0].text));
  const bound = remarks(info({ system: ["without a model that has hitboxes at control point 1, the game can leave behind particles that follow it here"] }));
  assert.ok(looks(...bound)[0] === "maybe" && /leave some of them behind/.test(bound[0].text), "no chance");
  assert.match(bent[0].detail[0], /^.+: that it bends nothing/);
  assert.deepEqual(looks(...of("about", "it lights the floor, the hero and models; how bright those are is only about right")), ["light"]);
  assert.deepEqual(looks(...of("about", "its texture x.vtex_c is not drawn: gone")), ["differs"]);
  assert.deepEqual([looks(...of("about", "m_bNew is set and not run")), looks(...of("unsure", "not proven: a")), looks(...of("missing"))], [["differs"], ["same"], ["differs"]], "what no rule names goes by how the part runs");
  for (const r of [...bent, ...of("missing"), ...of("unsure", "a")]) assert.doesNotMatch(r.text + (r.todo ?? ""), /proven|m_|control point/);
});

test("every rule still fits a sentence of the backend", () => {
  const dir = new URL("../crates/dl-effect/src/", import.meta.url);
  const said = readdirSync(dir).filter((f) => f.endsWith(".rs") && f !== "tests.rs").map((f) => readFileSync(new URL(f, dir), "utf8")).join("\n").replace(/\{MAX_TEXTURES\}/g, "8");
  // The toolkit says the first, and the second is put together.
  const all = `${said}\nx is chosen by random numbers of the game's own\nstays behind: it is the hero`;
  for (const [rule] of RULES) for (const part of rule.source.split("|")) assert.ok(new RegExp(part).test(all), part);
});

test("the badge tells a small difference from one that is seen", () => {
  const of = (more, edited = false) => verdict(info(more), edited);
  assert.equal(of({ exact: true }), "exact");
  assert.equal(of({ exact: true }, true), "edited");
  assert.equal(verdict(info({ exact: true }), false, true), "close", "how abilities end an effect is inferred");
  assert.equal(verdict(info({ exact: true }), false, false, true), "seeded", "the game gives its effects no seed");
  assert.equal(verdict(info({ exact: true }), false, true, true), "close");
  assert.equal(verdict(null, false), "not");
  const lit = { exact: false, probe: { ...info().probe, lit: true } };
  assert.equal(of(lit), "close");
  assert.equal(inShort(info(lit), "close"), "Only its light or shading differs.");
  const guess = { exact: false, lists: [{ name: "Operators", parts: [part("C_OP_New", "unsure")] }] };
  assert.equal(of(guess), "close");
  assert.equal(inShort(info(guess), "close"), "It should look the same.");
  const moved = { ...lit, points: [{ ...point(1), from: "file" }] };
  assert.deepEqual([of(moved), /An ability can move it/.test(inShort(info(moved), "close"))], ["close", true]);
  assert.match(inShort(info(lit), "not"), /left out/, "a sprite without a number shows only while it plays");
  const carried = info({ ...lit, stand: { ...point(0), follows: true, classes: ["C_OP_PositionLock"] } });
  assert.match(inShort(carried, "close"), /^In the game it moves/);
  const both = { ...guess, points: [point(1)], system: ["It plays on a hero, and none is chosen."] };
  assert.equal(of(both), "not");
  assert.match(inShort(info(both), "not"), /not known here.* And 1 more\.$/);
  assert.equal(inShort(info(), "exact"), null);
});

test("an effect with what it starts is judged by all its systems", () => {
  const counts = { exact: 9, about: 0, unsure: 0, missing: 0, off: 1 };
  const joint = (more = {}) => ({ ...info(), exact: false, counts, lowered: [], unproven: [], missing: [], system: [], members: [], ...more });
  const lowered = (state, reason) => ({ class: "C_OP_New", state, reason, parts: 2 });
  assert.equal(verdict(joint({ exact: true }), false), "exact");
  assert.equal(verdict(joint({ exact: true }), true), "edited");
  assert.equal(verdict(joint({ lowered: [lowered("unsure", "not proven: a")] }), false), "close");
  const left = joint({ lowered: [lowered("missing", "the preview does not run this class yet")] });
  assert.equal(verdict(left, false), "not");
  assert.match(remarks(left)[0].detail[0], /\(2 parts\): the preview does not run/);
  const order = "Several of its systems draw, and which one lies over the others is worked out from the game's code, not proven.";
  assert.equal(verdict(joint({ unproven: [order] }), false), "close");
  assert.equal(verdict(joint({ unproven: [order + " For some it is a guess: they start at the same depth."] }), false), "not");
  const gone = joint({ missing: ["particles/a/gone.vpcf_c"] });
  assert.equal(verdict(gone, false), "not");
  assert.match(remarks(gone)[0].detail[0], /gone\.vpcf_c/);
});

test("an effect that is carried around says that it stands still here", () => {
  const stand = (classes, follows) => ({ stand: { ...point(0), classes, follows } });
  assert.match(standText(stand(["C_OP_PositionLock"], true)), /moves with what it is attached to/);
  assert.equal(standText(stand([], true)), null);
  assert.equal(standText(stand(["C_OP_PositionLock"], false)), null, "it is put somewhere in the world");
  assert.equal(verdict(info({ exact: true, ...stand(["C_OP_PositionLock"], true) }), false), "exact");
});

test("an empty picture has a reason", () => {
  assert.equal(nothingSeen(info()), null);
  assert.match(nothingSeen(info({ session: null, probe: null })), /table was not found/);
  const lists = (emitters, renderers) => [{ name: "Emitters", parts: emitters }, { name: "Renderers", parts: renderers }];
  const why = (e, r) => nothingSeen(info({ probe: unseen, lists: lists(e, r) }));
  assert.match(why([part("E")], []), /draws nothing itself/);
  assert.match(why([part("E")], [part("C_OP_RenderRopes", "missing")]), /cannot draw RenderRopes yet/);
  assert.match(why([part("C_OP_NoiseEmitter", "missing")], [part("R")]), /cannot run NoiseEmitter yet/);
  assert.match(why([], [part("R")]), /no emitter/);
  assert.match(why([part("E")], [part("R")]), /No particles are made.*reason is not known here/);
  const from = (value) => ({ ...part("E"), settings: [{ field: "m_flStartTime", value: { kind: "number", value } }] });
  assert.match(why([from(6)], [part("R")]), /only after 6 s/);
  assert.match(why([from(6), part("E")], [part("R")]), /not known/, "one of them starts at once");
  assert.match(nothingSeen(info({ probe: { ...unseen, most_alive: 1 }, points: [point(1)] })), /come from control point 1,/);
});

test("an empty picture of several systems has a reason too", () => {
  const lists = (r, e = "exact") => [{ name: "Emitters", parts: [part("E", e)] }, { name: "Renderers", parts: r ? [part("C_OP_RenderSprites", r)] : [] }];
  const member = (place, r, more = {}) => ({ path: "a", place, delay: 0, at_end: false, lists: lists(r), ...more });
  const why = (members, more = {}) => nothingTogether({ ...info({ probe: unseen, ...more }), members });
  const root = member([], null);
  assert.equal(why([root], { probe: { ...unseen, most_drawn: 1 } }), null);
  assert.match(why([root]), /None of its systems draws/);
  assert.match(why([root, member([0], "missing")]), /cannot draw/);
  assert.match(why([root, member([0], "exact", { lists: lists("exact", "off") })]), /makes particles/);
  assert.match(why([root, member([0], null, { at_end: true }), member([0, 1], "exact")]), /End it now/);
  assert.match(why([root, member([0], null, { delay: 4 }), member([0, 1], "exact", { delay: 2.5 })]), /only after 6.5 s/);
  assert.match(why([root, member([0], "exact")], { points: [point(4)] }), /wait for the ability, which sets control point 4/);
  assert.match(why([root, member([0], "exact")], { points: [{ ...point(4), from: "file" }] }), /reason is not known here/);
});

test("sprites without a number are explained", () => {
  const broken = { ...info().probe, broken: true };
  assert.match(said(info({ probe: broken, points: [point(4)] })), /cannot be worked out here. That happens when a control point stands at zero/);
  assert.doesNotMatch(said(info({ probe: broken })), /control point/);
  assert.match(nothingSeen(info({ probe: { ...broken, most_drawn: 0 } })), /left out/);
  assert.match(nothingSeen(info({ on_hero: true, hero: null, probe: { ...unseen, most_alive: 1 }, points: [point(1)] })), /Pick a hero/);
});

test("a dot says which number may make it greater", () => {
  const probe = { ...info().probe, reach: 0.5 };
  const size = { ...point(1), is_value: true };
  assert.match(tinyText(info({ probe, points: [size, point(2)] })), /control point 1, a number an ability sets/);
  assert.equal(tinyText(info({ probe, points: [point(2)] })), null);
  assert.equal(tinyText(info({ points: [size] })), null);
});

test("an effect that does not finish has a reason", () => {
  const of = (parts, alive = 1) => whyNotOver(info({ lists: [{ name: "Operators", parts }] }), alive);
  assert.match(of([part("C_OP_Decay")], 0), /never comes/);
  assert.match(of([part("C_OP_Decay"), part("C_OP_New", "missing")]), /does not run New yet/);
  assert.match(of([part("C_OP_Decay", "off")]), /Nothing in this file removes/);
  assert.match(of([part("C_OP_Decay")]), /live longer/);
  assert.match(whyNotOver(null, 3), /which systems/);
});
