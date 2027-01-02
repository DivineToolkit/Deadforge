import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { isShown, LINGER, SHOW_AFTER } from "../src/lib/jobs.ts";
import { clipLabel, families, inFamily } from "../src/lib/physParts.ts";
import { pictureNames } from "../src/lib/abilityNames.ts";
import { abilitiesOf, parentsIn } from "../src/vfx/effectList.ts";
import { darkPixels } from "../src/lib/picture.ts";
import { mainSpan } from "../src/lib/span.ts";

const source = (p) => readFileSync(new URL("../src/" + p, import.meta.url), "utf8").replaceAll("\r\n", "\n");

test("a page that has read its list does not say so", () => {
  const job = (kind, state) => ({ id: 1, kind, done: 1, total: 1, item: "", state, stopping: false, since: 0, endedAt: state === "running" ? null : 5000 });
  for (const kind of ["voice_open", "animations"]) {
    assert.ok(isShown(job(kind, "running"), SHOW_AFTER), `${kind} says that it runs`);
    assert.ok(!isShown(job(kind, "done"), 5001), `${kind} is seen on its page`);
    assert.ok(isShown(job(kind, "failed"), 5001), `${kind} says that it failed`);
  }
  assert.ok(isShown(job("voice_replace", "done"), 5000 + LINGER.done - 1), "a change is said");
});

test("only dark shapes on nothing lie on light", () => {
  const picture = (pixels) => pixels.flat();
  const [clear, black, white] = [[0, 0, 0, 0], [0, 0, 0, 255], [255, 255, 255, 255]];
  assert.ok(darkPixels(picture([black, clear, clear, clear])));
  assert.ok(!darkPixels(picture([white, clear, clear, clear])), "seen on black as it is");
  assert.ok(!darkPixels(picture([black, white, clear, clear])), "the white in it is seen");
  assert.ok(!darkPixels(picture([black, black, black, black])), "a full picture has its own ground");
  assert.ok(!darkPixels(picture([clear, clear, clear, clear])), "nothing at all");
});

test("the window never scrolls, and the cells of the joint table stand under their headings", () => {
  const css = source("styles.css");
  assert.match(css, /\nhtml, body \{ overflow: hidden; \}/);
  assert.match(css, /\.shell \{[^}]*overflow: clip;/);
  // Tracks of one size in every row: a header sized by its words would stand beside its column.
  const row = source("components/joint-table.css").match(/\n\.jt-row \{[^}]*\}/)[0];
  assert.match(row, /grid-template-columns: var\(--name\) repeat\(var\(--cols\), minmax\(var\(--cell\), 1fr\)\); min-width: calc\(/);
  assert.doesNotMatch(row, /max-content/);
});

test("short messages lie above the bars at the bottom, and a click goes through them", () => {
  const toast = source("styles.css").match(/\n\.edit-toast \{[^}]*\}/)[0];
  assert.match(toast, /bottom: 76px;/);
  assert.match(toast, /pointer-events: none;/);
});

test("Test in game saves before it packs, and a save that failed packs nothing", () => {
  const go = source("components/GameTest.tsx").split("async function go()")[1].split("async function putBack")[0];
  assert.ok(go.indexOf("await saveEdits()") > 0 && go.indexOf("await saveEdits()") < go.indexOf('editCall("test_in_game"'));
  assert.match(go, /setNote\(\{ ok: false, text: String\(e\) \}\);\s+return setBusy\(false\);/);
});

test("parts of one kind fold into one row, in a long list", () => {
  const part = (label) => ({ label });
  const few = ["hair_l", "hair_r", "apron_0_L", "apron_0_R", "apron_1_L"].map(part);
  assert.ok(families(few).every((f) => f.name === null && f.parts.length === 1));
  const many = [...few, ...["apron_1_R", "apron_2_L", "apron_2_R", "scarf"].map(part)];
  assert.deepEqual(
    families(many).map((f) => [f.name, f.parts.length]),
    [[null, 1], [null, 1], ["Apron", 6], [null, 1]],
  );
  assert.equal(inFamily("Apron", "apron_1_L"), "1 left");
  assert.equal(inFamily("Apron", "apron"), "Apron");
});

test("an animation's name says where it goes", () => {
  assert.equal(clipLabel("item_run_n"), "Item run forward");
  assert.equal(clipLabel("primary_run_SW"), "Primary run back left");
  assert.equal(clipLabel("idle_loadout"), "Idle loadout");
});

test("what lies apart from a body is left out of its span", () => {
  const body = Array.from({ length: 100 }, (_, i) => 100 + i);
  assert.deepEqual(mainSpan([...body, 2, 3, 4]), [100, 199]);
  assert.deepEqual(mainSpan(body), [100, 199]);
  assert.deepEqual(mainSpan([5]), [5, 5]);
});

test("an effect belongs to the one ability whose effects start it", () => {
  const abilities = [
    { name: "Living Ink", effects: ["ink", "both"] },
    { name: "Flow State", effects: ["flow", "both"] },
    { name: null, effects: ["bare"] },
  ];
  const known = new Map(Object.entries({ ink: [], flow: [], drip: ["ink", "drip"], drop: ["drip"], shared: ["ink", "flow"], child: ["bare"], lone: [] }).map(([path, parents]) => [path, { parents }]));
  assert.deepEqual(Object.fromEntries(abilitiesOf(abilities, known)), { ink: "Living Ink", flow: "Flow State", drip: "Living Ink", drop: "Living Ink" });
  assert.deepEqual(Object.fromEntries(abilitiesOf(abilities, null)), { ink: "Living Ink", flow: "Flow State" });
});

test("an ability's picture goes by the ability's name", () => {
  const heroes = [{ pictures: [{ role: "card", path: "card", ability: null }, { role: "ability", path: "livingink", ability: "ink" }, { role: "ability", path: "x", ability: "unnamed" }] }];
  assert.deepEqual([...pictureNames(heroes, [{ code: "ink", name: "Living Ink" }, { code: "unnamed", name: null }])], [["livingink", "Living Ink"]]);
});

test("the trees of a few effects tell who starts whom", () => {
  const n = (path, ...children) => ({ path, children });
  const got = parentsIn([n("ink", n("drip", n("drop")), n("drip")), n("flow", n("drop"), n("flow"))]);
  assert.deepEqual(Object.fromEntries([...got].map(([p, k]) => [p, k.parents.sort()])), { drip: ["ink"], drop: ["drip", "flow"], flow: [] });
});
