import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { blamed, isShown, reduce, stateText, unsaid } from "../src/lib/jobs.ts";
import { tellApart } from "../src/lib/modelHeroes.ts";

const source = (p) => readFileSync(new URL("../src/" + p, import.meta.url), "utf8");
const ev = (id, kind, outcome) => ({ id, kind, done: 0, total: 1, item: "", over: !!outcome, outcome });
const run = (events) => events.reduce((jobs, e) => reduce(jobs, e, 0), []);

test("an extract of a mod with nothing of its own is said once, and is no failure", () => {
  const jobs = run([ev(1, "pack", "failed"), ev(2, "pack", "cancelled"), ev(3, "export", "failed")]);
  assert.deepEqual(unsaid(jobs, "pack", "failed").map((j) => j.id), [2, 3]);
  const lib = source("lib/extract.ts");
  // By its kind: the words may change.
  assert.match(lib, /const empty = \(e: unknown\) => e instanceof CallError && e\.kind === "empty";/);
  assert.match(lib, /kind === "pack" && empty\(e\)\) \{\s+noted\(kind, "failed", e\);\s+toast\("Nothing to extract: the mod has no changes"\);/);
  assert.match(source("components/SideTools.tsx"), /editCall\("pack_vpk"[^\n]*\), "pack"\)/);
});

test("a failed row carries its reason, whether the event or the answer comes first", () => {
  const why = "the VPK would pass 3.5 GB";
  const [after] = blamed(run([ev(1, "extract", "failed")]), "extract", why);
  assert.equal(stateText(after), "Extract failed: the VPK would pass 3.5 GB");
  assert.equal(isShown(after, 9000), true);
  // The answer first: the running job keeps the reason for its end.
  const early = blamed(run([ev(2, "extract")]), "extract", why);
  assert.equal(stateText(early[0]), "Extract running.");
  assert.equal(stateText(reduce(early, ev(2, "extract", "failed"), 0)[0]), "Extract failed: " + why);
  // A reason goes to one job, and never to one that did well.
  const two = blamed(run([ev(3, "extract", "done"), ev(4, "extract", "failed"), ev(5, "extract")]), "extract", why);
  assert.deepEqual(two.map((j) => j.reason), [undefined, why, undefined]);
  for (const file of ["components/GameTest.tsx", "pages/Browser.tsx", "pages/Voicelines.tsx", "pages/Library.tsx"])
    assert.match(source(file), /(said|failed)\.ended\("\w+", e\)/, file);
});

test("two files of one hero are told apart, and the physics list takes the column", () => {
  const paths = ["models/heroes_staging/inferno_v4/inferno.vmdl_c", "models/heroes_wip/inferno/inferno.vmdl_c", "models/heroes_wip/geist/geist.vmdl_c"];
  const labels = tellApart(paths, (p) => (p.includes("geist") ? "Geist (geist)" : "Infernus (inferno)"));
  assert.deepEqual([...labels.values()], ["Infernus (inferno) · heroes_staging/inferno_v4", "Infernus (inferno) · heroes_wip/inferno", "Geist (geist)"]);
  assert.match(source("components/group-list.css"), /\.phys-choose \{ flex: 1; min-height: 0; display: flex; flex-direction: column;/);
  assert.match(source("components/group-list.css"), /\.gl \{ flex: 1; /);
});

test("a cancel a page notes is not said again by the strip", () => {
  for (const [file, kinds] of [["components/GameTest.tsx", ["export", "test"]], ["pages/Voicelines.tsx", ["pack"]], ["pages/Library.tsx", ["export"]]])
    for (const kind of kinds) assert.match(source(file), new RegExp(`wasCancelled\\(e\\)\\)[^;]*noted\\("${kind}", "cancelled", e\\)`), `${file} ${kind}`);
  assert.deepEqual(unsaid(run([ev(1, "export", "cancelled")]), "export"), []);
});

test("the browser's path is not squeezed by the tools beside it, at any width", () => {
  const css = source("styles.css");
  assert.ok(css.lastIndexOf(".crumbs { flex-wrap: wrap; row-gap: 4px;") > css.lastIndexOf(".crumbs { flex-wrap: nowrap;"));
  assert.doesNotMatch(css, /@media[^{]*\{ \.crumbs \{ flex-wrap: wrap;/);
});

test("the hero select title stays inside its selection box", () => {
  assert.match(source("styles.css"), /\.hs-title \{[^}]*height: 17%; grid-template: 100% \/ 100%; \}/);
});

test("a page's note keeps the row out of the strip, whether the event or the answer comes first", () => {
  for (const state of ["cancelled", "failed"]) {
    // The event first: the ended job is dropped.
    assert.deepEqual(unsaid(run([ev(1, "export", state)]), "export", state), []);
    // The answer first: the running job is marked, and its end is not shown.
    const early = unsaid(run([ev(2, "export")]), "export", state);
    assert.equal(isShown(early[0], 9000), true, "still running");
    const [ended] = reduce(early, ev(2, "export", state), 9000);
    assert.deepEqual([ended.state, isShown(ended, 9000)], [state, false]);
    // Ending another way, it is said.
    const [other] = reduce(early, ev(2, "export", state === "failed" ? "cancelled" : "failed"), 9000);
    assert.equal(isShown(other, 9000), true);
  }
  // Only one running job of the kind is marked, and none of another kind.
  const two = unsaid(run([ev(3, "export"), ev(4, "export"), ev(5, "pack")]), "export");
  assert.deepEqual(two.map((j) => j.said), [undefined, "cancelled", undefined]);
});

test("a second cancel while the first is still held is not said twice", () => {
  // The first was noted before its last event, so it stays in the list, hidden.
  const [first] = reduce(unsaid(run([ev(1, "export")]), "export"), ev(1, "export", "cancelled"), 0);
  const shown = (jobs) => jobs.filter((j) => j.state !== "running" && isShown(j, 1000)).map((j) => j.id);
  // The second, in both orders.
  const second = reduce([first], ev(2, "export"), 1000);
  assert.deepEqual(shown(reduce(unsaid(second, "export"), ev(2, "export", "cancelled"), 1000)), []);
  assert.deepEqual(shown(unsaid(reduce(second, ev(2, "export", "cancelled"), 1000), "export")), []);
});
