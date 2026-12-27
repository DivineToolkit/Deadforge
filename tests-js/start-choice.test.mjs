import test from "node:test";
import assert from "node:assert/strict";
import { setStartsGame, startsGame, watchStartsGame } from "../src/lib/startChoice.ts";

const kept = new Map();
globalThis.localStorage = { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => void kept.set(k, v) };
globalThis.window = new EventTarget();

test("unticked on one pack card, every card built already hears of it", () => {
  assert.equal(startsGame(), true);
  const cards = [[], []];
  const stop = cards.map((seen) => watchStartsGame(() => seen.push(startsGame())));
  setStartsGame(false);
  stop[0]();
  setStartsGame(true);
  assert.deepEqual(cards, [[false], [false, true]]);
  assert.equal(startsGame(), true);
  stop[1]();
});
