import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { canContinue, cardTitle, sidebarLine, speedText, timeLeft } from "../src/lib/cacheText.ts";

const info = (more) => ({ mode: "all", folder: "C:\\x", bytes: 5, free: null, game: true, running: false, done: 0, total: 0, time: null, a_minute: null, busy: false, error: null, ...more });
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
  const card = (more) => [cardTitle(info(more), null), canContinue(info(more))];
  assert.deepEqual(card(half), ["Paused", true]);
  // The cache was moved: none of it is in the new folder.
  assert.deepEqual(card({ done: 0, total: 999, bytes: 0 }), ["Paused", true]);
  // The first seconds after a start.
  for (const mode of ["all", "pictures"]) assert.deepEqual(card({ mode }), ["Not checked yet", true]);
  assert.deepEqual(card({ error: "the drive is full" }), ["Stopped", true]);
  assert.deepEqual(card({ error: "the drive is full", ...half }), ["Stopped", true]);
  assert.deepEqual(card({ done: 999, total: 999 }), ["Everything is preloaded", false]);
  assert.deepEqual(card({ mode: "pictures", done: 9, total: 9 }), ["Pictures are preloaded", false]);
  assert.deepEqual(card({ running: true }), ["Preloading the game: 0%", false]);
  assert.match(readFileSync(new URL("../src/components/GameCache.tsx", import.meta.url), "utf8"), /canContinue\(info\) && \(\s*<button className="primary"[^\n]*startCache\(\)/);
});

const running = (time, more) => info({ running: true, ...half, time: time && { least: time[0], most: time[1] }, ...more });

test("the time left is a range measured in this run, or a least when that says more", () => {
  const says = {
    "about 24 to 35 minutes left": [24, 35],
    "about 30 minutes left": [30, 30],
    "about a minute left": [0, 1],
    "less than 3 minutes left": [0, 3],
    "about 50 minutes to 2 hours left": [50, 120],
    "about 2 to 4 hours left": [130, 200],
    "more than 18 minutes left at this speed": [18, 458],
    "more than an hour left at this speed": [70, null],
    "more than 2 hours left at this speed": [150, 9000],
    "": [0, null],
  };
  for (const [text, time] of Object.entries(says)) assert.equal(timeLeft(running(time)), text);
  assert.equal(timeLeft(running([3, 4], { running: false })), "");
  for (const file of ["lib/gameCache.ts", "components/GameCache.tsx"])
    assert.doesNotMatch(readFileSync(new URL(`../src/${file}`, import.meta.url), "utf8"), /\d+ minutes/, file);
});

test("the card always says something of the time while it runs", () => {
  const says = (time, more) => speedText(running(time, more));
  assert.equal(says(null), "Working out how long it takes…");
  const rate = (n, of, left) => ({ a_minute: { n, of, left } });
  assert.equal(says(null, rate(5388, "pictures", 14040)), "Working out how long it takes… 14,040 pictures left to prepare, 5,388 a minute.");
  assert.equal(says([11, 32], rate(258, "drawings", 2850)), "About 11 to 32 minutes left. 2,850 models left to draw, 258 a minute.");
  assert.equal(says([0, 1], rate(1, "models", 1)), "About a minute left. 1 model left to prepare, 1 a minute.");
  assert.equal(says([18, 458], { ...rate(40, "models", 900), busy: true }), "More than 18 minutes left at this speed. 900 models left to prepare, 40 a minute. Other programs are using most of the processor, so it is slower.");
  assert.equal(says(null, rate(0, "drawings", 20)), "Working out how long it takes… 20 models left to draw, none done in the last minute.");
  // `null` until a whole minute was watched: then nothing is said of one.
  assert.doesNotMatch(says(null, { a_minute: null }), /minute|none/);
  assert.equal(speedText(info(half)), "");
  assert.match(sidebarLine(running([24, 35]), null).title, /999 done, about 24 to 35 minutes left\. Click/);
  assert.match(sidebarLine(running(null), null).title, /999 done, working out how long it takes\. Click/);
  assert.doesNotMatch(sidebarLine(info(half), null).title, /working out/);
});

test("the start of the app leaves a paused preload alone", () => {
  const code = readFileSync(new URL("../src/lib/gameCache.ts", import.meta.url), "utf8");
  assert.match(code, /setTimeout\(\(\) => void run\(call\("cache_start", \{ mode: null, launch: true \}\)\), 4000\)/);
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
