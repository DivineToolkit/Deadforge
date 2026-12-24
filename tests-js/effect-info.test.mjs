import test from "node:test";
import assert from "node:assert/strict";
import { countParts, countText, differences, jointNotes, madeAlike, nothingSeen, standText, tinyText, verdict, whyNotOver } from "../src/effects/info.ts";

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
  assert.equal(countText(countParts({ lists })), "1 of 4 parts run as in the game, 1 about right, for 1 it cannot be said, 1 missing.");
});

test("everything that differs from the game is said", () => {
  assert.deepEqual(differences(info()), []);
  const child = (disabled) => ({ path: "a", found: true, disabled, end_cap: false, delay: 0 });
  assert.match(differences(info({ children: [child(false), child(true)] })).join(), /Its child effect is not played/);
  assert.deepEqual(differences(info({ children: [child(true)] })), []);
  assert.match(differences(info({ table: { state: "missing", why: "x" }, session: null })).join(), /does not play/);
  assert.match(differences(info({ table: { state: "missing", why: "x" } })).join(), /random number table was not found. It plays with other numbers/);
  assert.match(differences(info({ table: { state: "new_build", why: null } })).join(), /updated/);
  assert.match(differences(info({ points: [point(1), point(4)] })).join(), /sets control points 1 and 4, .* you place them/);
  const filed = differences(info({ points: [{ ...point(1), from: "file" }, point(4)] }));
  assert.match(filed[0], /control point 1\. It begins where the effect's file says/);
  assert.match(filed[1], /The game sets control point 4, and to what is not known/);
  assert.match(differences(info({ probe: { ...info().probe, lit: true } })).join(), /map lights it/);
});

test("only what is checked and untouched is called exact", () => {
  const of = (more, edited = false) => verdict(info(more), edited);
  assert.equal(of({ exact: true }), "exact");
  assert.equal(of({ exact: true }, true), "edited");
  assert.equal(verdict(info({ exact: true }), false, true), "unsure", "how abilities end an effect is inferred");
  assert.equal(verdict(info({ exact: true }), false, false, true), "seeded", "the game gives its effects no seed");
  assert.equal(verdict(info({ exact: true }), false, true, true), "unsure");
  assert.equal(verdict(info({ exact: false, points: [point(1)] }), false, false, true), "not");
  const guess = { exact: false, lists: [{ name: "Operators", parts: [part("C_OP_New", "unsure")] }] };
  assert.equal(of(guess), "unsure");
  assert.equal(of({ ...guess, points: [point(1)] }), "not");
  assert.equal(of({ exact: false, points: [point(1)] }), "not");
});

test("an effect with what it starts is judged by all its systems", () => {
  const counts = { exact: 9, about: 0, unsure: 0, missing: 0, off: 1 };
  const joint = (more = {}) => ({ ...info(), exact: false, counts, unproven: [], missing: [], system: [], members: [], ...more });
  assert.equal(verdict(joint({ exact: true }), false), "exact");
  assert.equal(verdict(joint({ exact: true }), true), "edited");
  assert.equal(verdict(joint({ counts: { ...counts, unsure: 1 } }), false), "unsure");
  assert.equal(verdict(joint({ counts: { ...counts, missing: 1 } }), false), "not");
  const order = joint({ unproven: ["Which lies on top is not proven."] });
  assert.deepEqual([verdict(order, false), jointNotes(order)], ["unsure", order.unproven]);
  assert.equal(verdict({ ...order, missing: ["a"] }, false), "not");
  const gone = joint({ missing: ["particles/a/gone.vpcf_c"], system: ["a snapshot"] });
  assert.deepEqual([verdict(gone, false), jointNotes(gone)], ["not", ["Not in the game's files: gone.", "a snapshot"]]);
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
  assert.match(why([part("E")], [part("R")]), /No particles are made/);
  assert.match(nothingSeen(info({ probe: { ...unseen, most_alive: 1 }, points: [point(1)] })), /come from control point 1,/);
});

test("sprites without a number are explained", () => {
  const broken = { ...info().probe, broken: true };
  assert.match(differences(info({ probe: broken, points: [point(4)] })).join(), /not a number here. That happens when a control point stands at zero/);
  assert.doesNotMatch(differences(info({ probe: broken })).join(), /control point/);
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
