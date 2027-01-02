import assert from "node:assert/strict";
import test from "node:test";
import { noMod } from "../src/lib/addMods.ts";

test("a drop that can't be taken says what to do instead", () => {
  assert.match(noMod(false, ["Haze skin.RAR"]), /Unpack it first/);
  assert.match(noMod(false, ["a.png", "skin.7z"]), /Unpack it first/);
  assert.match(noMod(true, ["My mod"]), /Open that folder/);
  assert.equal(noMod(false, ["a.png"]), null, "the page knows what to do with a picture");
  assert.equal(noMod(false, []), null);
});
