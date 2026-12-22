import test from "node:test";
import assert from "node:assert/strict";
import { startHero } from "../src/lib/heroChoice.ts";

const code = (x) => ({ abrams: "atlas", bull: "atlas" })[x.toLowerCase()] ?? x.toLowerCase();

test("a page starts on the hero picked last, whatever name it goes by there", () => {
  assert.equal(startHero(["haze", "Atlas"], [], "haze", code), "haze");
  assert.equal(startHero(["haze", "Atlas"], [], "abrams", code), "Atlas");
});

test("the mod's own hero comes first", () => {
  assert.equal(startHero(["haze", "atlas"], ["atlas"], "haze", code), null);
});

test("nothing is picked for a hero the page does not have, or with none remembered", () => {
  assert.equal(startHero(["haze"], [], "atlas", code), null);
  assert.equal(startHero(["haze"], [], undefined, code), null);
});
