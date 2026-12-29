import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { canContinue, canDelete, cardTitle, moveQuestion, rangeLeft, sidebarLine, speedText, timeLeft } from "../src/lib/cacheText.ts";

const info = (more) => ({ mode: "all", folder: "C:\\x", bytes: 5, free: null, game: true, running: false, done: 0, total: 0, time: null, a_minute: null, busy: false, error: null, ...more });
const source = (file) => readFileSync(new URL(`../src/${file}`, import.meta.url), "utf8");
const card = source("components/GameCache.tsx");
const half = { done: 500, total: 999 };

test("a delete is told at once, also while it is still preloading", () => {
  const now = info({ running: true, ...half });
  assert.equal(cardTitle(now, null), "Preloading the game: 50%");
  assert.equal(cardTitle(now, "deleting"), "Deleting the preloaded files…");
  assert.equal(cardTitle(now, "pausing"), "Pausing…");
  assert.deepEqual([sidebarLine(now, "deleting").label, sidebarLine(now, "deleting").percent], ["Deleting preload…", undefined]);
});

test("a preload that is not finished stays in the sidebar with how far it got", () => {
  const line = (more, doing = null) => {
    const l = sidebarLine(info({ ...half, ...more }), doing);
    return l && [l.label, l.percent];
  };
  assert.deepEqual(line({ running: true }), ["Preloading game", 50]);
  assert.deepEqual(line({}), ["Preload paused", 50]);
  assert.deepEqual(line({ error: "the drive is full" }), ["Preload stopped", 50]);
  assert.match(sidebarLine(info(half), null).title, /500 of 999 done\. Click to continue/);
});

test("the card says that it is preloaded only when all is known to be done", () => {
  const says = (more, doing = null) => [cardTitle(info(more), doing), canContinue(info(more), doing)];
  assert.deepEqual(says(half), ["Paused", true]);
  // The cache was moved: none of it is in the new folder.
  assert.deepEqual(says({ done: 0, total: 999, bytes: 0 }), ["Paused", true]);
  for (const mode of ["all", "pictures"]) {
    // The first seconds after a start.
    assert.deepEqual(says({ mode }, "checking"), ["Checking what is preloaded…", false]);
    assert.deepEqual(says({ mode, running: true }), ["Checking what is preloaded…", false]);
    // The check failed.
    assert.deepEqual(says({ mode }), ["Not checked yet", true]);
  }
  // What a pause left behind is known at once.
  assert.deepEqual(says(half, "checking"), ["Paused", true]);
  assert.deepEqual(says({ error: "the drive is full" }, "checking"), ["Stopped", true]);
  assert.deepEqual(says({ error: "the drive is full" }), ["Stopped", true]);
  assert.deepEqual(says({ error: "the drive is full", ...half }), ["Stopped", true]);
  assert.deepEqual(says({ done: 999, total: 999 }), ["Everything is preloaded", false]);
  assert.deepEqual(says({ mode: "pictures", done: 9, total: 9 }), ["Pictures are preloaded", false]);
  assert.deepEqual(says({ running: true, total: 999 }), ["Preloading the game: 0%", false]);
  assert.equal(speedText(info({ running: true })), "");
  assert.match(readFileSync(new URL("../src/components/GameCache.tsx", import.meta.url), "utf8"), /canContinue\(info, doing\) && \(\s*<button className="primary"[^\n]*startCache\(\)/);
});

test("a delete is offered only when it frees something", () => {
  const offered = (bytes, doing = null) => canDelete(info({ ...half, bytes }), doing);
  assert.deepEqual([0, 499_999, 500_000, 2e9].map((b) => offered(b)), [false, false, true, true]);
  assert.equal(offered(0, "deleting"), true, "it still says that it deletes");
  assert.match(card, /const remove = canDelete\(info, doing\) && \(\s*<div className="set-row">\s*<div className="set-text">\s*<b>Delete the preloaded files/);
  assert.equal(card.match(/^ +\{remove\}$/gm).length, 2, "also once it is turned off");
});

test("a preload can be turned off at any time, and that deletes nothing", () => {
  // Right in the part for a preload that is on, under no other condition.
  assert.match(card, /\n {10}<div className="set-row">\s*<div className="set-text">\s*<b>Turn off preloading<\/b>[^]*?<button disabled=\{held\} onClick=\{\(\) => wait\(turnOffCache\)\}>/);
  assert.match(card, /held = busy \|\| \(doing !== null && doing !== "checking"\);/);
  assert.match(source("lib/gameCache.ts"), /turnOffCache = \(\) => during\("turning off", startCache\("off"\)\)/);
  assert.equal(cardTitle(info({ running: true, ...half }), "turning off"), "Turning off…");
});

test("the folder can be changed while a preload is there, but not while it runs", () => {
  assert.match(card, /<b>Folder<\/b>[^]*?<ChangeFolder info=\{info\} \/>\s*<\/div>\s*<div className="set-row">\s*<div className="set-text">\s*<b>Turn off/);
  assert.match(card, /disabled=\{info\.running \|\| doing !== null\} onClick=\{\(\) => void change\(\)\}/);
  assert.match(source("lib/gameCache.ts"), /moveCache = .*during\("moving", run\(call\("cache_folder"/);
  assert.equal(cardTitle(info(half), "moving"), "Changing the folder…");
});

test("a change of the folder asks first when it deletes something", () => {
  const asked = (more) => moveQuestion(info({ ...half, ...more }), (b) => `${b / 1e6} MB`);
  assert.equal(asked({ bytes: 499_999 }), null);
  assert.match(asked({ bytes: 2e6 }).text, /^The 2 MB in the folder used now are deleted, not moved\. .* once you press Continue\.$/);
  assert.match(asked({ bytes: 2e6, mode: "off" }).text, /once you preload the game again\.$/);
  assert.match(card, /if \(question && \(await ask\(question\)\) !== "yes"\) return;\s*const d = await open\(/);
});

const running = (time, more) => info({ running: true, ...half, time: time && { minutes: time[0], more: time[1] }, ...more });

test("the time left is told in minutes or hours, or as a least while more is to come", () => {
  const says = {
    "about a minute left": [1, false],
    "about 30 minutes left": [30, false],
    "about 90 minutes left": [90, false],
    "about 2 hours left": [120, false],
    "about 8 to 9 hours left": [482, false],
    "more than a minute left at this speed": [1, true],
    "more than 18 minutes left at this speed": [18, true],
    "more than an hour left at this speed": [119, true],
    "more than 8 hours left at this speed": [482, true],
  };
  for (const [text, time] of Object.entries(says)) assert.equal(timeLeft(running(time)), text);
  assert.equal(timeLeft(running([3, false], { running: false })), "");
  for (const file of ["lib/gameCache.ts", "components/GameCache.tsx"])
    assert.doesNotMatch(readFileSync(new URL(`../src/${file}`, import.meta.url), "utf8"), /\d+ minutes/, file);
});

test("a range of minutes is told by both ends, or by its least when they are far apart", () => {
  const says = { "about 24 to 35 minutes left": [24, 35], "less than 3 minutes left": [0, 3], "about 50 minutes to 2 hours left": [50, 120], "about 2 to 4 hours left": [130, 200], "more than 18 minutes left at this speed": [18, 458] };
  for (const [text, [least, most]] of Object.entries(says)) assert.equal(rangeLeft({ least, most }), text);
});

test("the card always says something of the time while it runs", () => {
  const says = (time, more) => speedText(running(time, more));
  assert.equal(says(null), "Working out how long it takes…");
  const rate = (n, of, left, minutes = 1) => ({ a_minute: { n, minutes, of, left } });
  assert.equal(says(null, rate(5388, "pictures", 14040)), "Working out how long it takes… 14,040 pictures left to prepare, 5,388 a minute.");
  assert.equal(says([11, false], rate(258, "drawings", 2850)), "About 11 minutes left. 2,850 models left to draw, 258 a minute.");
  assert.equal(says([1, false], rate(1, "models", 1)), "About a minute left. 1 model left to prepare, 1 a minute.");
  assert.equal(says([482, true], { ...rate(35, "pictures", 16891), busy: true }), "More than 8 hours left at this speed. 16,891 pictures left to prepare, 35 a minute. Other programs are using most of the processor, so it is slower.");
  assert.equal(says(null, rate(0, "drawings", 20)), "Working out how long it takes… 20 models left to draw, none done in the last minute.");
  assert.equal(says([300, false], rate(3, "drawings", 100, 9)), "About 5 hours left. 100 models left to draw, 3 in the last 9 minutes.");
  assert.equal(says(null, rate(1, "drawings", 100, 30)), "Too slow to tell how long it takes. 100 models left to draw, 1 in the last 30 minutes.");
  assert.equal(says(null, rate(0, "pictures", 100, 5)), "Too slow to tell how long it takes. 100 pictures left to prepare, none done in the last 5 minutes.");
  // `null` until a whole minute was watched: then nothing is said of one.
  assert.doesNotMatch(says(null, { a_minute: null }), /minute|none/);
  assert.equal(speedText(info(half)), "");
  assert.match(sidebarLine(running([24, false]), null).title, /999 done, about 24 minutes left\. Click/);
  assert.match(sidebarLine(running(null), null).title, /999 done, working out how long it takes\. Click/);
  assert.doesNotMatch(sidebarLine(info(half), null).title, /working out/);
});

test("the start of the app leaves a paused preload alone", () => {
  const code = readFileSync(new URL("../src/lib/gameCache.ts", import.meta.url), "utf8");
  assert.match(code, /during\("checking", later\(4000\)\.then\(\(\) => \(doing === "checking" \? run\(call\("cache_start", \{ mode: null, launch: true \}\)\) : undefined\)\)\)/);
  assert.match(code, /startCache = .*launch: false/);
});

test("the highlight follows rows that only change their padding", () => {
  assert.match(readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8"), /observe\(row, \{ box: "border-box" \}\)/);
});

test("the sidebar is silent when nothing is left, nothing is wanted or nothing is known", () => {
  assert.equal(sidebarLine(null, null), null);
  assert.equal(sidebarLine(info({ done: 9, total: 9 }), null), null);
  assert.equal(sidebarLine(info(), null), null);
  assert.equal(sidebarLine(info({ mode: "off", running: true, ...half }), null), null);
});
