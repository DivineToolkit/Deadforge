import assert from "node:assert/strict";
import { test } from "node:test";
import { LOOK, withNewLook } from "../src/lib/look.ts";

const defaults = { theme: "sandbox", corners: "sharp", scale: 1, look: LOOK };

test("settings from before the new look get its theme and corners, and keep the rest", () => {
  assert.deepEqual(withNewLook({ theme: "league", corners: "round", scale: 1.1 }, defaults), { theme: "sandbox", corners: "sharp", scale: 1.1, look: LOOK });
});

test("a theme picked in the new look stays", () => {
  const picked = { theme: "league", corners: "round", scale: 1, look: LOOK };
  assert.deepEqual(withNewLook(picked, defaults), picked);
});

test("a first start gets the defaults", () => {
  assert.deepEqual(withNewLook({}, defaults), defaults);
});
