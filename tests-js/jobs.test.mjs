import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { countLabel, countText, isShown, jobName, nextChange, percent, prune, reduce, share, SHOW_AFTER, stateText, tooLate, unsaid, wasCancelled } from "../src/lib/jobs.ts";

const ev = (id, done, total, over = false, item = `f${done}`, kind = "pack") => ({ id, kind, done, total, item: over ? "" : item, over });
const run = (events, at = 0) => events.reduce((jobs, e) => reduce(jobs, e, at), []);

test("counts and percent", () => {
  // Written as the rest of the app writes numbers.
  assert.equal(countText(4200, 18022), `${(4200).toLocaleString()} of ${(18022).toLocaleString()}`);
  assert.equal(countText(9, 0), "");
  assert.equal(percent(4200, 18022), 23);
  assert.equal(percent(3, 2), 100);
  assert.equal(percent(1, 0), null);
  assert.deepEqual([jobName("pack"), jobName("anim_list")], ["Pack", "Anim list"]);
});

test("a bar comes only after a while", () => {
  const [j] = run([ev(1, 0, 10)]);
  assert.equal(isShown(j, SHOW_AFTER - 1), false);
  assert.equal(isShown(j, SHOW_AFTER), true);
  assert.equal(nextChange([j], 0), SHOW_AFTER);
  assert.equal(nextChange([j], SHOW_AFTER), null);
});

test("a quick job is never shown and is dropped", () => {
  const jobs = run([ev(1, 0, 2), ev(1, 2, 2, true)]);
  assert.equal(isShown(jobs[0], 0), false);
  assert.deepEqual(prune(jobs, nextChange(jobs, 0)), []);
});

test("events out of order do not go back", () => {
  let jobs = run([ev(1, 5, 10), ev(1, 3, 10)]);
  assert.deepEqual([jobs[0].done, jobs[0].item], [5, "f5"]);
  jobs = reduce(jobs, ev(1, 10, 10, true), 900);
  jobs = reduce(jobs, ev(1, 7, 10), 901);
  assert.deepEqual([jobs[0].state, jobs[0].done, jobs[0].item], ["done", 10, ""]);
  assert.equal(isShown(jobs[0], 901), true);
});

test("a new total starts its own count", () => {
  const [j] = run([ev(1, 9, 10), ev(1, 1, 500)]);
  assert.deepEqual([j.done, j.total], [1, 500]);
});

test("a last event short of the total does not claim success", () => {
  const [j] = run([ev(1, 3, 10), ev(1, 3, 10, true)]);
  assert.deepEqual([j.state, stateText(j)], ["ended", "Pack finished."]);
});

test("the last event's outcome is what is said", () => {
  for (const outcome of ["done", "failed", "cancelled"]) {
    const [j] = run([ev(1, 3, 10), { ...ev(1, 3, 10, true), outcome }]);
    assert.equal(j.state, outcome);
  }
});

test("after cancel was pressed, the last event means cancelled", () => {
  let jobs = run([ev(1, 3, 10)]);
  jobs = [{ ...jobs[0], stopping: true }];
  jobs = reduce(jobs, ev(1, 3, 10, true), 10);
  assert.equal(jobs[0].state, "cancelled");
  // Said even when it was too quick for a bar, for a few seconds.
  assert.equal(isShown(jobs[0], 10), true);
  assert.equal(prune(jobs, 4000).length, 1);
  assert.equal(prune(jobs, 5010).length, 0);
});

test("two jobs at once keep apart", () => {
  const jobs = run([ev(2, 1, 4, false, "b", "export"), ev(1, 5, 10, false, "a"), { ...ev(2, 1, 4, true, "", "export"), outcome: "cancelled" }]);
  assert.deepEqual(jobs.map((j) => [j.id, j.kind, j.done, j.state]), [[1, "pack", 5, "running"], [2, "export", 1, "cancelled"]]);
});

test("cancel that comes too late does not hide how the job went", () => {
  const [pressed] = run([ev(1, 9, 10)]).map((j) => ({ ...j, stopping: true }));
  const late = tooLate(pressed);
  assert.deepEqual([late.state, late.stopping], ["running", false]);
  const [j] = reduce([late], { ...ev(1, 9, 10, true), outcome: "failed" }, 5);
  assert.equal(stateText(j), "Pack failed.");
  // Already ended when the answer comes: left as it was said.
  assert.equal(tooLate({ ...j, stopping: true }).state, "failed");
});

test("each kind has its name, and the Preload is not in the strip", () => {
  assert.deepEqual(["extract", "pack", "export", "test"].map(jobName), ["Extract", "Pack", "Export", "Test in game"]);
  assert.deepEqual(run([ev(1, 1, 5, false, "a", "cache"), ev(1, 5, 5, true, "", "cache")]), []);
});

test("a total of 0 reads as gathering", () => {
  const [j] = run([ev(1, 0, 0, false, "models/x.vmdl_c", "extract")]);
  assert.equal(countLabel(j), "gathering");
  assert.equal(percent(j.done, j.total), null);
  assert.equal(countLabel({ ...j, done: 2, total: 8 }), "2 of 8");
  assert.equal(countLabel({ ...j, kind: "pack" }), "");
});

test("bytes move the bar while the count of files stands still", () => {
  const MB = 1024 * 1024;
  const at = (done) => ({ ...ev(1, 0, 2, false, "pak05_000.vpk", "export"), bytes: [done * MB, 880 * MB] });
  const [j] = run([at(0), at(220)]);
  assert.deepEqual([share(j), countLabel(j)], [25, "220.0 MB of 880.0 MB"]);
  const [files] = run([ev(1, 1, 2)]);
  assert.deepEqual([share(files), countLabel(files)], [50, "1 of 2"]);
  assert.equal(share({ ...files, bytes: [0, 0] }), 50);
});

test("the answer of a cancelled command is told apart from an error", () => {
  assert.equal(wasCancelled("Cancelled."), true);
  assert.equal(wasCancelled(new Error("Cancelled.")), false);
  assert.equal(wasCancelled("Nothing was packed."), false);
});

test("the voice jobs have names, and the strip says how one ended until its page does", () => {
  const kinds = ["voice_open", "voice_mute", "voice_replace"];
  assert.deepEqual(kinds.map(jobName), ["Read voicelines", "Mute voicelines", "Replace voicelines"]);
  const last = (kind, outcome) => run([ev(1, 1, 5, false, "a", kind), { ...ev(1, 1, 5, true, "", kind), outcome }])[0];
  // A page notes how a job ended while it is on screen (page-rows.test.mjs, animations-read.test.mjs).
  for (const kind of kinds) assert.equal(isShown(last(kind, "failed"), 0), true);
  assert.equal(isShown(last("animations", "cancelled"), 0), true);
  assert.equal(isShown(last("animations", "failed"), 0), true);
  assert.equal(isShown(last("pack", "failed"), 0), true);
  assert.equal(isShown(last("pack", "cancelled"), 0), true);
});

test("the voice page tells a cancel from an error", () => {
  const page = readFileSync(new URL("../src/pages/Voicelines.tsx", import.meta.url), "utf8");
  const part = (from, to) => page.slice(page.indexOf(from), page.indexOf(to));
  assert.match(part("const load = useCallback", "const seenEpoch"), /wasCancelled\(e\) \? READ_CANCELLED/);
  assert.match(part("async function muteBranch", "async function saveClip"), /if \(wasCancelled\(e\)\)[^;]+Muting cancelled/);
  assert.match(part("async function spread", "async function resetBranch"), /if \(wasCancelled\(e\)\)[^;]+Replacing cancelled/);
  // Without a message the page would start reading again at once.
  assert.match(page, /!loading && !loadError\) load\(\)/);
});

test("a cancelled reading of the animations is no error and can be tried again", () => {
  assert.equal(jobName("animations"), "Read animations");
  const page = readFileSync(new URL("../src/pages/Animations.tsx", import.meta.url), "utf8");
  assert.match(page, /setErr\(wasCancelled\(e\) \? READ_CANCELLED : String\(e\)\);/);
  // Every path that reads the heroes goes through it.
  assert.doesNotMatch(page, /(reload|loadHeroes)\(\)[^;]*setErr\(String/);
  assert.match(page, /stopped \? <p className="muted">\{err\} \{tryAgain\}<\/p>/);
});

test("a recolor that failed or was cancelled is noted on its page", () => {
  const last = (outcome) => run([ev(1, 1, 5, false, "a", "recolor"), { ...ev(1, 1, 5, true, "", "recolor"), outcome }])[0];
  assert.equal(isShown(last("failed"), 0), true);
  assert.equal(isShown(last("cancelled"), 0), true);
  assert.equal(jobName("recolor"), "Recolor");
  const [running] = run([ev(1, 1, 5, false, "a", "recolor")]);
  assert.equal(isShown(running, SHOW_AFTER), true);
  const page = readFileSync(new URL("../src/pages/VfxRecolor.tsx", import.meta.url), "utf8");
  for (const said of ["Recolor cancelled.", "Hiding cancelled."]) assert.ok(page.includes(`wasCancelled(e) ? { ok: false, muted: true, text: "${said}" }`), said);
  assert.match(page, /saveNote\.muted \? "muted"/);
});

test("a cancel the page noted leaves the strip", () => {
  const jobs = run([ev(1, 1, 5, false, "a", "extract"), { ...ev(1, 1, 5, true, "", "extract"), outcome: "cancelled" }, ev(2, 1, 5, false, "b", "extract"), ev(3, 1, 5)]);
  assert.deepEqual(unsaid(jobs, "extract").map((j) => j.id), [2, 3]);
  const page = readFileSync(new URL("../src/pages/Browser.tsx", import.meta.url), "utf8");
  const extract = page.slice(page.indexOf("async function extractPaths"), page.indexOf("const searching ="));
  assert.match(extract, /if \(!wasCancelled\(e\)\) return said\.ended\("extract", e\), setStatus\(`Error: \$\{e\}`\);\s+noted\("extract", "cancelled", e\);\s+setStatus\(EXTRACT_CANCELLED\);/);
  assert.doesNotMatch(extract, /Extracting…/);
});

test("the extractor says once that it was cancelled, and how far it came", () => {
  const page = readFileSync(new URL("../src/pages/Extractor.tsx", import.meta.url), "utf8");
  assert.match(page, /startsWith\("Cancelled\."\)\) return said\.ended\("extract", e\), setErr\(String\(e\)\);\s+noted\("extract", "cancelled", e\);\s+setStopped\(String\(e\)\);/);
});

test("the extractor says which models got another name", () => {
  const page = readFileSync(new URL("../src/pages/Extractor.tsx", import.meta.url), "utf8");
  assert.match(page, /\.filter\(\(r\) => r\.saved_as\)[\s\S]+?was saved as <span className="mono">\{r\.saved_as\}<\/span>, so that nothing with its name was replaced\./);
});

test("another mod's animations page does not keep the last mod's heroes", () => {
  const page = readFileSync(new URL("../src/pages/Animations.tsx", import.meta.url), "utf8");
  assert.match(page, /setHeroes\(null\);[^}]*readAll\(\);\s+\}, \[epoch\]\);/);
  // The older read's late failure is not said over the newer one.
  assert.match(page, /editCall\("anim_heroes"\)\.catch\(\(e\) => \{\s+if \(!newest\(\)\) \{[^}]*blame\("animations", e\);\s+return null;/);
});
