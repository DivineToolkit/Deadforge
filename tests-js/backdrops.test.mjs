import assert from "node:assert/strict";
import { test } from "node:test";
import { nextPicture, shuffled } from "../src/lib/backdrops.ts";

const ready = async (url) => url;

test("a shuffled list keeps every entry and leaves the given one alone", () => {
  const list = ["a", "b", "c", "d"];
  assert.deepEqual(shuffled(list, () => 0).sort(), list);
  assert.deepEqual(list, ["a", "b", "c", "d"]);
});

test("pictures the game does not have, or that fail, are passed over", async () => {
  const picture = async (p) => {
    if (p === "bad") throw new Error("broken");
    return p === "none" ? "" : `url:${p}`;
  };
  assert.deepEqual(await nextPicture(["none", "bad", "haze", "wraith"], -1, picture, ready), { at: 2, url: "url:haze" });
  assert.deepEqual(await nextPicture(["haze", "none", "bad"], 0, picture, ready), { at: 0, url: "url:haze" });
});

test("without any picture there is none", async () => {
  assert.equal(await nextPicture(["a", "b"], -1, async () => "", ready), null);
  assert.equal(await nextPicture([], -1, async () => "x", ready), null);
});
