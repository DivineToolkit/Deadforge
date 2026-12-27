import test from "node:test";
import assert from "node:assert/strict";
import { cardTitle, sidebarLine } from "../src/lib/cacheText.ts";

const info = (more) => ({ mode: "all", folder: "C:\\x", bytes: 5, free: null, game: true, running: false, done: 0, total: 0, error: null, ...more });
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

test("the sidebar is silent when nothing is left, nothing is wanted or nothing is known", () => {
  assert.equal(sidebarLine(null, null), null);
  assert.equal(sidebarLine(info({ done: 9, total: 9 }), null), null);
  assert.equal(sidebarLine(info(), null), null);
  assert.equal(sidebarLine(info({ mode: "off", running: true, ...half }), null), null);
});
