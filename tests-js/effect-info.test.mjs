import test from "node:test";
import assert from "node:assert/strict";
import { countParts, countText, differences, nothingSeen } from "../src/effects/info.ts";

const part = (c, state = "exact") => ({ class: c, state, reasons: [] });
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
const unseen = { ends: null, most_alive: 0, most_drawn: 0, reach: 0, distance: 40, lit: false };

test("the parts are counted; what the file turns off does not count", () => {
  assert.equal(countText(countParts(info())), "All 2 parts run as in the game.");
  const lists = [{ name: "Operators", parts: [part("A"), part("B", "about"), part("C", "missing"), part("D", "off")] }];
  assert.equal(countText(countParts({ lists })), "1 of 3 parts run as in the game, 1 about right, 1 missing.");
});

test("everything that differs from the game is said", () => {
  assert.deepEqual(differences(info()), []);
  const child = (disabled) => ({ path: "a", found: true, disabled, end_cap: false, delay: 0 });
  assert.match(differences(info({ children: [child(false), child(true)] })).join(), /Its child effect is not played/);
  assert.deepEqual(differences(info({ children: [child(true)] })), []);
  assert.match(differences(info({ table: { state: "missing", why: "x" }, session: null })).join(), /does not play/);
  assert.match(differences(info({ table: { state: "missing", why: "x" } })).join(), /random number table was not found. It plays with other numbers/);
  assert.match(differences(info({ table: { state: "new_build", why: null } })).join(), /updated/);
  assert.match(differences(info({ points: [1, 4] })).join(), /control points 1 and 4, .* they are zero/);
  assert.match(differences(info({ probe: { ...info().probe, lit: true } })).join(), /map lights it/);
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
  assert.match(nothingSeen(info({ probe: { ...unseen, most_alive: 1 }, points: [1] })), /come from control point 1,/);
});
