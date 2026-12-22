import test from "node:test";
import assert from "node:assert/strict";
import { whyNotListed } from "../src/lib/boneSearch.ts";

const bones = [
  { name: "Pelvis", hidden: "carries the body" },
  { name: "hair_0" },
  ...[1, 2, 3, 4].map((i) => ({ name: `skirt_${i}`, hidden: i < 4 ? "already has physics" : "carries the body" })),
];

test("a search for a bone that is not offered says why", () => {
  assert.equal(whyNotListed(" pelv", bones), "Pelvis carries the body.");
  assert.equal(whyNotListed("skirt", bones), "4 bones with that name can't be added: already has physics (3); carries the body (1).");
});

test("no reason for a free bone, an unknown name or no search", () => {
  for (const q of ["hair", "wing", "  "]) assert.equal(whyNotListed(q, bones), null);
});
