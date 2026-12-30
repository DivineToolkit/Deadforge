import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { countParts, countText, endedText, farText, isPlayed, lacksDrawing, madeAlike, mayGoOn, nothingSeen, nothingTogether, onlySound, quietText, standText, tinyText, verdict, whyNotOver } from "../src/effects/info.ts";
import { inShort, remarks, RULES, tagNote } from "../src/effects/remarks.ts";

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
  probe: { ends: 1, most_alive: 3, most_drawn: 3, reach: 10, fits: 40, distance: 40, lit: false },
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

const unseen = { ends: null, most_alive: 0, most_drawn: 0, reach: 0, fits: 40, distance: 40, lit: false };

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
  assert.match(said(info({ table: { state: "new_build", why: null } })), /same: Your game is not the version/);
  const order = (state) => said(info({ table: { state, why: null }, members: [], missing: [], lowered: [], unproven: ["The order of some of its sprites was measured in another build of the game than the one that is installed, so it can be wrong."] }));
  assert.match(order("verified"), /Only the order .* earlier version of the game.*everything else were checked with this version/);
  assert.match(order("new_build"), /Only the order .* another version of the game/);
  assert.doesNotMatch(order("new_build"), /everything else/);
  const both = (state) => remarks(info({ table: { state, why: null }, members: [], missing: [], lowered: [], unproven: ["It is worked out. For some it is a guess: a.", "It was measured in another build of the game than the one that is installed."] })).filter((r) => r.look === "differs");
  assert.deepEqual(both("verified").map((r) => [r.text, r.detail.length]), [["Some of its layers may lie over each other in another order than in the game: for some it is a guess, and the rest was measured with an earlier version of the game.", 2]], "the order is said once");
  assert.match(both("new_build")[0].text, /with another version/);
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
  const shaken = of("missing", "the game shakes the camera; the preview's camera stands still");
  assert.ok(looks(...shaken)[0] === "differs" && /shakes the screen/.test(shaken[0].text));
  const bound = remarks(info({ system: ["without a model that has hitboxes at control point 1, the game can leave behind particles that follow it here"] }));
  assert.ok(looks(...bound)[0] === "maybe" && /leave some of them behind/.test(bound[0].text), "no chance");
  assert.match(bent[0].detail[0], /^.+: that it bends nothing/);
  assert.deepEqual(looks(...of("about", "it lights the floor, the hero and models; how bright those are is only about right")), ["light"]);
  assert.deepEqual(looks(...of("about", "its texture x.vtex_c is not drawn: gone")), ["differs"]);
  assert.deepEqual([looks(...of("about", "m_bNew is set and not run")), looks(...of("unsure", "not proven: a")), looks(...of("missing"))], [["differs"], ["same"], ["differs"]], "what no rule names goes by how the part runs");
  for (const [why, text] of [
    ["it goes by the camera, and here that is the one of this picture, not a player's", /where you look from/],
    ["the wind of a map is not here", /^Wind/],
    ["its solid outline is read from the game's code and was not compared with the game, where it can be darker", /not compared/],
  ]) {
    const [r] = of("unsure", why);
    assert.ok(r.look === "maybe" && text.test(r.text), why);
  }
  for (const r of [...bent, ...of("missing"), ...of("unsure", "a")]) assert.doesNotMatch(r.text + (r.todo ?? ""), /proven|m_|control point/);
});

/** Sentences of the backend that a general remark tells rightly. */
const GENERAL = [
  "A system of this effect has no file.",
  "It plays on a hero, and none is chosen.",
  "It plays on a hero and leaves particles behind. Here the hero stays in one place; in the game they are drawn out behind the hero.",
  "It plays on a hero. Here the hero is in the pose the author of the effect looked at it in ({}); in the game the hero also runs, turns and casts.",
  "It plays on a hero. Here the hero stands idle; in the game the hero also runs, turns and casts.",
  "It plays on a hero, who moves in the game. Here the hero stands still, as the model was built.",
  "PF_TYPE_INVALID counts as 0",
  "PVEC_TYPE_INVALID counts as 0",
  "a control point has no fourth component and the game reads what was in memory",
  "an attribute the engine does not have counts as 0",
  "an input reads {a}, which nothing stores, and the engine reads past its memory",
  "control points go with the models it draws, which have to be given",
  "draws nothing, but {what}",
  "how it blends with what is behind it",
  "how it picks the parts of its model is not known to the preview yet",
  "how well it runs is not known to the preview yet",
  "how {shader} draws is not known to the preview yet",
  "how {shader} lies on the floor is not known to the preview yet",
  "in groups of four the game reads its inputs past their end, whatever is in memory there",
  "its ripples are not drawn",
  "not proven: {what}",
  "nothing of it is drawn",
  "the box round the model is the one things collide with in the game, and here the one it is seen by",
  "sprites show the angle in the frame after the one it is made in",
  "the class is not implemented",
  "the light style by which it flickers has to be given",
  "the object's scale is taken as its absolute one",
  "the preview does not draw this yet",
  "the preview does not run this class yet",
  "the size of the models it draws has to be given",
  "the times of the sheets it draws with have to be given",
  "which way it faces",
  "{field} is a {kind}, which is not evaluated",
  "{field} is not proven: {why}",
  "{field} is set and not run",
  "{what} is not known to the preview yet",
];
/** What else the same files say: faults, names of places, and what does not run in the game either. */
const NO_REASON = [
  "The effect has no such system.",
  "a gradient of the file",
  "a place only the game knows",
  'follows \\"{name}\\" on the hero',
  "a point above {whose}",
  "it is turned off in the file",
  "the centre of {whose}",
  "the engine drops the function on load",
  "the eyes of {whose}",
  "the game drops it when it loads the file",
  "the health bar of {whose}",
  "the origin of {whose}",
  "the root bone of {whose}",
  "the water below {whose}",
  "what the effect plays on",
  "{path} cannot be run: {e}",
  "{path} was made by a newer version of the game than this version of the app knows. Look for an update of the app.",
];

test("the rules and the sentences of the backend still fit", (t) => {
  const sim = "../../DTK/deadlock-toolkit/crates/s2-particle-sim/src/";
  if (!existsSync(new URL(sim, import.meta.url))) {
    const why = "the toolkit is not beside the app (../DTK/deadlock-toolkit), so its sentences cannot be read";
    if (process.env.CI) assert.fail(why);
    return t.skip(why);
  }
  const read = (dir, skip = []) => readdirSync(new URL(dir, import.meta.url), { recursive: true }).filter((f) => f.endsWith(".rs") && !skip.includes(f.split(/[\\/]/).pop()))
    .map((f) => readFileSync(new URL(dir + f.replaceAll("\\", "/"), import.meta.url), "utf8").split(/#\[cfg\(test\)\]\r?\nmod \w+ \{/)[0].replace(/^\s*\/\/.*$/gm, "")).join("\n");
  const texts = (code, by) => [...code.matchAll(by)].map((m) => m[1].replace("{MAX_TEXTURES}", "5"));
  // These name settings, places and faults, and no difference.
  const app = texts(read("../crates/dl-effect/src/", ["tests.rs", "testutil.rs", "driving.rs", "written.rs", "settings.rs", "session.rs", "texture.rs", "tree.rs"]), /"((?:[^"\\\n]|\\.)*)"/g).filter((t) => t.trim().split(" ").length > 3);
  const toolkit = read(sim);
  const shown = toolkit.match(/impl fmt::Display for Reason \{[^]*?\n\}/)[0];
  const engine = [...texts(shown, /(?:write_str\(|write!\(f, )"([^"]+)"/g), ...texts(toolkit, /Unproven\(\s*"([^"]+)"/g), ...texts(toolkit, /Unseen\(\s*"([^"]+)"/g), ...texts(toolkit, /unproven\.push\(\s*"([^"]+)"/g), ...texts(toolkit, /const IN_\w+: &str = "([^"]+)"/g)];
  const all = [...new Set([...app, ...engine])];
  for (const [rule] of RULES) for (const part of rule.source.split("|")) assert.ok(all.some((t) => new RegExp(part).test(t)), `nobody says ${part}`);
  assert.deepEqual(all.filter((t) => !RULES.some(([rule]) => rule.test(t))).sort(), [...GENERAL, ...NO_REASON].sort(), "a new sentence needs a rule, or a line above");
});

test("an effect that nobody starts is graded apart", () => {
  const i = info({ exact: true, unstarted: true });
  assert.deepEqual([verdict(i, false), verdict(i, false, true, true), verdict(i, true)], ["unused", "unused", "edited"]);
  assert.match(inShort(i, "unused"), /No starter was found for it in the game's data and code.*were not searched/);
  const open = info({ exact: false, unstarted: true, points: [point(1)] });
  assert.equal(verdict(open, false), "unused");
  assert.deepEqual(remarks(open).map((r) => r.look), ["maybe"], "no point of it is called one that the game sets");
  assert.match(remarks(open)[0].detail[0], /^Nothing was found that sets control point 1/);
  assert.equal(verdict(info({ exact: false, points: [point(1)] }), false), "not");
});

test("a sound is no difference that is seen", () => {
  const of = (reason) => remarks(info({ exact: false, lists: [{ name: "Renderers", parts: [{ ...part("C_OP_New", "about"), reasons: [reason] }] }] }));
  assert.deepEqual(of("draws nothing, but plays a sound at its particles").map((r) => [r.look, /not heard here/.test(r.text)]), [["same", true]]);
  assert.deepEqual(of("draws nothing, but the game can turn its particles into bodies of its physics").map((r) => r.look), ["maybe"]);
});

test("what the game saves past the end of a bolt is not known", () => {
  const reasons = ["past the last corner of the bolt the game saves whatever is in memory there"];
  const of = info({ exact: false, lists: [{ name: "Before emission", parts: [{ ...part("C_OP_LightningSnapshotGenerator", "unsure"), reasons }] }] });
  assert.deepEqual([verdict(of, false), remarks(of).map((r) => [r.look, /anywhere in the game/.test(r.text)])], ["close", [["maybe", true]]]);
});

test("what a texture of motion moves is close, never exact", () => {
  const of = info({ exact: false, lists: [{ name: "Renderers", parts: [{ ...part("C_OP_RenderSprites", "unsure"), reasons: ["how its texture of motion moves its pictures between two frames was not compared with the game"] }] }] });
  assert.deepEqual(remarks(of).map((r) => [r.look, r.text]), [["maybe", "How its pictures move into each other was not compared with the game."]]);
  assert.equal(verdict(of, false), "close");
});

test("what is only a sound says so and is not graded by its look", () => {
  const sound = { ...part("C_OP_RenderSound", "about"), reasons: ["draws nothing, but plays a sound at its particles"] };
  const lists = (...r) => [{ name: "Emitters", parts: [part("E")] }, { name: "Renderers", parts: r }];
  const one = (more, ...r) => info({ exact: false, probe: { ...unseen, most_alive: 1 }, lists: lists(...r), ...more });
  const alone = one({}, sound);
  assert.deepEqual([verdict(alone, false), verdict(alone, true), verdict({ ...alone, unstarted: true }, false)], ["sound", "edited", "unused"]);
  for (const said of [nothingSeen(alone), inShort(alone, "sound"), nothingSeen({ ...alone, points: [point(1)] })]) assert.match(said, /^It is only a sound: there is nothing to see in the game either/);
  const layer = one({ children: [{ disabled: false }] }, sound);
  assert.match(nothingSeen(layer), /child effects may draw/);
  assert.equal(verdict(layer, false), "not", "what it starts may draw");
  const off = one({ children: [{ disabled: true }] }, sound);
  assert.deepEqual([verdict(off, false), nothingSeen(off)], ["sound", nothingSeen(alone)]);
  assert.equal(onlySound(one({}, sound, part("C_OP_RenderSprites"))), false);
  assert.equal(onlySound(one({}, sound, part("C_OP_RenderSprites", "off"))), true, "what is off does not draw");
  assert.equal(onlySound(one({})), false, "one without a renderer may do anything");
  const member = (place, ...r) => ({ path: "a", place, delay: 0, at_end: false, lists: lists(...r) });
  const joint = (members, more = {}) => ({ ...alone, part: [], missing: [], unproven: [], lowered: [], members, ...more });
  assert.match(nothingTogether(joint([member([]), member([0], sound)])), /^It is only a sound/);
  assert.equal(verdict(joint([member([], sound), member([0], part("C_OP_RenderSprites"))]), false) === "sound", false);
  assert.equal(onlySound(joint([member([], sound)], { missing: ["b"] })), false, "nobody knows what the missing one does");
});

test("a moment without a picture is told", () => {
  const said = (more) => quietText({ best: null, playing: true, lacks: false, changed: false, ...more });
  assert.equal(said({ best: 44 / 60 }), "Nothing is drawn at this moment. It shows most at about 0.7 s. Start it over or drag the time slider to see it.");
  assert.equal(said({ playing: false }), "Nothing is drawn at this moment. Play it or drag the time slider to see it.");
  assert.doesNotMatch(said({ best: 0 }), /about/);
  assert.equal(said({ best: 1, changed: true }), "Nothing is drawn at this moment.", "with what was changed it may never show");
  assert.match(said({ lacks: true }), /^Nothing is drawn here at this moment\. Start/);
});

test("an end is claimed for the game only where it is known", () => {
  const said = (more) => endedText({ seconds: 1.5, byYou: false, unsure: false, ...more });
  assert.equal(said(), "It has ended, after 1.50 s. The game shows nothing more of it either.");
  assert.equal(said({ unsure: true }), "The preview has ended, after 1.50 s.");
  for (const unsure of [false, true]) assert.equal(said({ byYou: true, unsure }), "You ended it, and the preview is over after 1.50 s.");
});

test("after its end here an effect may go on in the game", () => {
  const of = (name, ...parts) => ({ lists: [{ name, parts }], children: [] });
  const sound = { ...part("C_OP_RenderSound", "missing"), reasons: ["it plays a sound at its particles"] };
  assert.equal(mayGoOn(info()), false);
  for (const name of ["Renderers", "Emitters", "Operators"]) assert.equal(mayGoOn(of(name, part("C_OP_New", "missing"))), true, name);
  assert.deepEqual([part("C_OP_New", "off"), part("C_OP_New", "unsure"), sound].map((p) => mayGoOn(of("Renderers", p))), [false, false, false]);
  assert.deepEqual([false, true].map((disabled) => mayGoOn(info({ children: [{ disabled }] }))), [true, false], "a layer alone");
  const joint = (more) => ({ part: [], missing: [], members: [{ place: [0], ...of("Renderers") }, { place: [1], ...of("Renderers", part("C_OP_New", "missing")) }], ...more });
  assert.deepEqual([joint(), joint({ part: [0] }), joint({ part: [0], missing: ["b"] })].map(mayGoOn), [true, false, true]);
});

test("no end is claimed for what the game may never play", () => {
  const said = (known, unstarted = false) => endedText({ seconds: 1, byYou: false, unsure: !isPlayed({ unstarted }, known) });
  assert.match(said({ unnamed: false }), /The game shows nothing more/);
  for (const text of [said({ unnamed: true }), said({ unnamed: false }, true), said(undefined)]) assert.equal(text, "The preview has ended, after 1.00 s.");
});

test("changes by hand and an end by hand reach the note", () => {
  const read = (p) => readFileSync(new URL(`../src/${p}`, import.meta.url), "utf8");
  const page = read("pages/Effects.tsx");
  assert.match(page, /const edited = off\.length > 0 \|\| Object\.keys\(hand\)\.length > 0 \|\| !allShown\(shown\);/);
  assert.match(page, /unsure=\{edited \|\| mayGoOn\(play\) \|\| !isPlayed\(play, known\?\.get\(path \?\? ""\)\)\}/);
  assert.match(read("effects/EffectStage.tsx"), /endedText\(\{ seconds: hud\.seconds, byYou: ends != null, unsure \}\)/);
});

test("what the preview cannot draw may be drawing in the game", () => {
  const of = (...parts) => ({ lists: [{ name: "Renderers", parts }] });
  const [light, sound] = [part("C_OP_New", "missing"), { ...part("C_OP_RenderSound", "missing"), reasons: ["it plays a sound at its particles"] }];
  assert.deepEqual([of(light), of(part("C_OP_New", "off")), of(sound), of(part("C_OP_RenderSprites"))].map(lacksDrawing), [true, false, false, false]);
  const member = (n) => ({ place: [n], ...(n ? of(light) : of()) });
  assert.deepEqual([[], [0], [1]].map((shown) => lacksDrawing({ part: shown, members: [member(0), member(1)] })), [true, false, true]);
});

test("the tags and the verdict tell one story", () => {
  const lists = (reasons, state = "missing") => ({ exact: false, lists: [{ name: "Operators", parts: [part("C_OP_BasicMovement"), { ...part("C_OP_New", state), reasons }] }] });
  const note = (more, each = "part") => tagNote(info(more), verdict(info(more), false), each);
  assert.equal(note({ exact: true }), null);
  assert.match(note(lists([])), /^Each tag is for one part alone\..*whole effect\. The parts that differ: New\./);
  const placed = { exact: false, points: [point(1)] };
  assert.match(note(placed), /No part is what differs here: the list at the top says what does/, "every part exact, and the effect differs");
  assert.doesNotMatch(note(lists(["not proven: a"], "unsure")), /differ/, "close");
  assert.doesNotMatch(note(lists([]), "system"), /differ/, "one system does not speak for the others");
  const lowered = ["A", "B", "C", "D"].map((c) => ({ class: `C_OP_${c}x`, state: "missing", reason: "the preview does not run this class yet", parts: 1 }));
  const joint = { ...info({ exact: false }), members: [], missing: [], unproven: [], lowered };
  assert.match(tagNote(joint, "not", "system"), /one system alone.*The parts that differ: .+, .+, .+ and 1 more\./);
  assert.match(tagNote(info(), "edited", "part"), /before your changes/);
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
  assert.deepEqual([of(moved), /The game can move it/.test(inShort(info(moved), "close"))], ["close", true]);
  assert.match(inShort(info(lit), "not"), /left out/, "a sprite without a number shows only while it plays");
  const carried = info({ ...lit, stand: { ...point(0), follows: true, classes: ["C_OP_PositionLock"] } });
  assert.match(inShort(carried, "close"), /^In the game it moves.* Its light or shading differs too\.$/);
  assert.match(inShort(carried, "exact"), /^In the game it moves/);
  const both = { ...guess, points: [point(1)], system: ["It plays on a hero, and none is chosen."] };
  assert.equal(of(both), "not");
  assert.match(inShort(info(both), "not"), /nobody stands here\. And 1 more\.$/);
  assert.equal(inShort(info(), "exact"), null);
});

const IDLE = "It plays on a hero. Here the hero stands idle; in the game the hero also runs, turns and casts.";
const STOOD = "It plays on a hero, and nobody chose one: this one stands in.";

test("the badge names the hero first", () => {
  const filed = { exact: false, points: [{ ...point(1), from: "file" }], probe: { ...info().probe, lit: true } };
  const of = (...system) => { const i = info({ ...filed, system }); return [verdict(i, false), inShort(i, "close")]; };
  assert.match(of(IDLE)[1], /^The hero stands idle here\..* And 1 more\. Its light/);
  const [badge, line] = of(IDLE, STOOD);
  assert.equal(badge, "close");
  assert.match(line, /^Nobody chose a hero, so this one was picked for you and stands idle\..* And 1 more\./, "in one sentence");
  const posed = "It plays on a hero. Here the hero is in the pose the author of the effect looked at it in (ability_leap); in the game the hero also runs, turns and casts.";
  assert.match(of(posed)[1], /^The hero is in the pose that the author of the effect used, over and over\. The game was not seen to use that pose/);
  assert.equal(of(posed)[0], "close");
  assert.equal(remarks(info({ system: [IDLE, STOOD] }))[0].detail.length, 2);
});

test("a hero that is not whom or how the game plays it on is a difference", () => {
  const of = (...system) => { const i = info({ exact: false, points: [{ ...point(1), from: "file" }], system }); return [verdict(i, false), inShort(i, "not")]; };
  const creature = of(IDLE, "In the game it plays on a creature, a thing or a part of the map, and a hero stands in for that.");
  assert.ok(creature[0] === "not" && /not on a hero/.test(creature[1]), creature[1]);
  const left = of("It plays on a hero and leaves particles behind. Here the hero stays in one place; in the game they are drawn out behind the hero.", STOOD);
  assert.ok(left[0] === "not" && /drawn out behind the hero/.test(left[1]), left[1]);
  const still = of("It plays on a hero, who moves in the game. Here the hero stands still, as the model was built.");
  assert.equal(still[0], "not");
});

test("a point that no code sets is known", () => {
  const code = (what) => ({ from: "code", code: { what, sure: true, known: true, enough: true } });
  const i = info({ exact: false, points: [{ ...point(1), ...code("") }, { ...point(2), ...code("the radius") }] });
  assert.equal(verdict(i, false), "close");
  const [r] = remarks(i);
  assert.match(r.detail[0], /The game sets control point 2\./);
  assert.match(r.detail[1], /^Nothing in the game's code sets control point 1, so it stays at 0/);
});

test("a point the page chose or worked out is said, and never passes for a known one", () => {
  const at = (n, more) => ({ ...point(n), from: "code", code: { what: "where the other one stands", sure: false, known: true, enough: true, chosen: true, ...more } });
  const i = info({ exact: false, points: [at(1), at(2), at(3, { what: "", chosen: false })] });
  assert.equal(verdict(i, false), "close");
  const said = remarks(i).filter((r) => r.look === "maybe");
  assert.deepEqual(said.map((r) => r.detail), [
    ["In play control points 1 and 2 change. Here you see one case; move them on the right to see others."],
    ["No code that was found sets control point 3, so it stays at 0."],
  ]);
  assert.equal(remarks(i).some((r) => /are those that the game gives it/.test(r.text)), false);
  assert.match(inShort(i, "close"), /^Some of its places or sizes change in play\. The preview picked one case/);
  const one = (more) => inShort(info({ exact: false, points: [at(1, more)] }), "close");
  assert.match(one({}), /picked one case/);
  assert.match(one({ chosen: false }), /worked out, not read from the game/);
  assert.match(one({ chosen: false, sure: true }), /^It should look the same/);
});

test("a point with a number that is missing is not known", () => {
  const code = (from, enough) => ({ from, code: { what: "its radii", sure: true, known: false, enough } });
  for (const from of ["code", "file"]) {
    const i = info({ exact: false, points: [{ ...point(1), ...code(from, false) }] });
    assert.equal(verdict(i, false), "not");
    assert.match(remarks(i)[0].detail[0], /^The game sets control point 1, and not all of what it puts there is known here/);
  }
  assert.equal(verdict(info({ exact: false, points: [{ ...point(1), ...code("code", true) }] }), false), "close", "nothing reads the missing one");
});

test("what was never compared is said beside the badge", () => {
  const of = (reasons, more = {}) => {
    const i = info({ exact: false, lists: [{ name: "Renderers", parts: [{ ...part("C_OP_RenderModels", "unsure"), reasons }] }], ...more });
    return [verdict(i, false), inShort(i, "close")];
  };
  const outline = "its outline is read from the game's code and was not compared with the game";
  assert.deepEqual(of([outline]), ["close", "Its outline was not compared with the game."]);
  assert.match(of([outline], { system: [IDLE], points: [{ ...point(1), from: "file" }] })[1], /^The hero stands idle.* Its outline was not compared with the game\. And 1 more\.$/);
  assert.match(of(["its outline is left out while it is put in order with sprites, and whether the game keeps it is not proven"])[1], /^Its outline is left out here/);
  for (const r of ["its texture of details is read from the game's shader and was not compared with the game", "how its surface shakes is read from the game's shader and was not compared with the game"]) assert.match(of([r])[1], /was not compared with the game/);
});

test("an effect with what it starts is judged by all its systems", () => {
  const counts = { exact: 9, about: 0, unsure: 0, missing: 0, off: 1 };
  const joint = (more = {}) => ({ ...info(), exact: false, counts, lowered: [], unproven: [], missing: [], system: [], part: [], members: [], ...more });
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
  const last = joint({ unproven: [order + " For some the last part of the number they are sorted by decides, and that was not checked in the game."] });
  assert.equal(verdict(last, false), "close");
  assert.match(remarks(last)[0].text, /not checked in the game/);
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
  const why = (members, more = {}) => nothingTogether({ part: [], missing: [], ...info({ probe: unseen, ...more }), members });
  const root = member([], null);
  assert.equal(why([root], { probe: { ...unseen, most_drawn: 1 } }), null);
  assert.match(why([root]), /None of its systems draws/);
  assert.match(why([root, member([0], "missing")]), /cannot draw/);
  assert.match(why([root, member([0], "exact", { lists: lists("exact", "off") })]), /makes particles/);
  assert.match(why([root, member([0], null, { at_end: true }), member([0, 1], "exact")]), /End it now/);
  assert.match(why([root, member([0], null, { delay: 4 }), member([0, 1], "exact", { delay: 2.5 })]), /only after 6.5 s/);
  assert.match(why([root, member([0], "exact")], { points: [point(4)] }), /wait for the ability, which sets control point 4/);
  assert.match(why([root, member([0], "exact")], { points: [{ ...point(4), from: "file" }] }), /reason is not known here/);
  assert.match(why([root, member([0], null), member([1], "exact")], { part: [0] }), /None of its systems draws/, "what draws beside it does not count");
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
  assert.match(tinyText(info({ probe, points: [size, point(2)] })), /control point 1, a number the game sets/);
  assert.equal(tinyText(info({ probe, points: [point(2)] })), null);
  assert.equal(tinyText(info({ points: [size] })), null);
});

test("a view from far away has a reason", () => {
  const of = (fits, distance, most_drawn = 3) => farText(info({ probe: { ...info().probe, fits, distance, most_drawn } }));
  assert.equal(of(40, 100), null);
  assert.match(of(40, 200), /from about 5\.1 m/);
  assert.match(of(3000, 6000), /from about 152 m/);
  assert.equal(of(6, 4000, 0), null);
  assert.doesNotMatch(of(400, 4100), /speck/);
  assert.match(of(400, 12000), /only a speck from there/);
  const far = info({ exact: false, probe: { ...info().probe, fits: 400, distance: 12000, lit: true } });
  assert.equal(verdict(far, false), "close");
  for (const v of ["close", "exact"]) assert.match(inShort(far, v), /^It is only a speck/);
});

test("an effect that does not finish has a reason", () => {
  const of = (parts, alive = 1) => whyNotOver(info({ lists: [{ name: "Operators", parts }] }), alive);
  assert.match(of([part("C_OP_Decay")], 0), /never comes/);
  assert.match(of([part("C_OP_Decay"), part("C_OP_New", "missing")]), /does not run New yet/);
  assert.match(of([part("C_OP_Decay", "off")]), /Nothing in this file removes/);
  assert.match(of([part("C_OP_Decay")]), /live longer/);
  assert.match(whyNotOver(null, 3), /which systems/);
});
