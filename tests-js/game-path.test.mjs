import test from "node:test";
import assert from "node:assert/strict";
import { rememberGame, savedGame } from "../src/lib/gamePath.ts";

const kept = new Map();
globalThis.localStorage = { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => void kept.set(k, String(v)) };
const GAME = "C:\\Steam\\steamapps\\common\\Deadlock\\game\\citadel\\pak01_dir.vpk";
const MOD = "C:\\Users\\me\\Downloads\\pak01_dir.vpk";

test("a mod that was once taken for the game is forgotten", () => {
  kept.clear();
  kept.set("dl.gameVpk", MOD);
  assert.equal(savedGame(), null);
  rememberGame(MOD);
  assert.equal(savedGame(), null);
  rememberGame(GAME);
  assert.equal(savedGame(), GAME);
  // A mod in the addons folder is no game file either.
  rememberGame(GAME.replace("pak01", "addons\\pak01"));
  assert.equal(savedGame(), GAME);
});

test("a path picked by hand counts wherever it is", () => {
  kept.clear();
  rememberGame(MOD, true);
  assert.equal(savedGame(), MOD);
  rememberGame(MOD);
  assert.equal(savedGame(), MOD);
  rememberGame(GAME);
  assert.equal(savedGame(), GAME);
});
