import test from "node:test";
import assert from "node:assert/strict";
import { isGamePak, movedTo, reloadedText, shortFolder, withMoved, withOpened } from "../src/lib/recent.ts";

const ON = "C:\\addons\\pak05_dir.vpk";
const OFF = "C:\\addons\\_disabled\\pak05_dir.vpk";
const at = (path, n) => ({ path, files: n, at: n });

test("a mod turned off while it is open keeps its place in the recent list, under its new path", () => {
  const list = [at("C:\\a.vpk", 3), at(ON, 2), at("C:\\b.vpk", 1)];
  assert.deepEqual(withMoved(list, ON, OFF), [list[0], { ...list[1], path: OFF }, list[2]]);
  // It was there before: one line of it stays.
  assert.deepEqual(withMoved([at(ON, 2), at(OFF, 1)], ON, OFF), [at(OFF, 2)]);
  assert.deepEqual(withMoved(list, "C:\\c.vpk", OFF), list);
  assert.deepEqual(withMoved(list, ON, ON), list);
});

test("the window shows the open mod where it is now", () => {
  assert.deepEqual(movedTo({ path: ON, files: 7, game: "C:\\pak01_dir.vpk" }, OFF), { path: OFF, files: 7, game: "C:\\pak01_dir.vpk" });
  assert.equal(movedTo(null, OFF), null);
});

test("an update of the game is not told as a change of the mod", () => {
  const game = "C:\\Deadlock\\game\\citadel\\pak01_dir.vpk";
  assert.equal(reloadedText(game, game), "The game was updated: the view was reloaded.");
  assert.equal(reloadedText(ON, game), "The VPK changed on disk: reloaded.");
  // The game itself is open: nothing lies under it.
  for (const none of [null, undefined]) assert.equal(reloadedText(game, none), "The VPK changed on disk: reloaded.");
});

test("an opened mod comes first, once, and eight are kept", () => {
  const list = Array.from({ length: 8 }, (_, n) => at(`C:\\${n}.vpk`, n));
  const now = withOpened(list, "C:\\3.vpk", 9, 99);
  assert.deepEqual([now.length, now[0], now.filter((r) => r.path === "C:\\3.vpk").length], [8, { path: "C:\\3.vpk", files: 9, at: 99 }, 1]);
  assert.equal(withOpened(list, "C:\\new.vpk", 1, 1).length, 8);
});

test("the game's pak is told from a mod of the same name", () => {
  assert.equal(isGamePak("C:\\Steam\\Deadlock\\game\\citadel\\pak01_dir.vpk"), true);
  assert.equal(isGamePak("C:\\Steam\\Deadlock\\game\\citadel\\addons\\pak01_dir.vpk"), false);
  assert.equal(shortFolder("C:\\Steam\\Deadlock\\game\\citadel\\addons\\pak01_dir.vpk"), "…/game/citadel/addons");
  assert.equal(shortFolder("C:\\mods\\a.vpk"), "C:/mods");
});
