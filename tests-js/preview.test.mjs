import assert from "node:assert/strict";
import test from "node:test";
import { previewText } from "../src/lib/preview.ts";

test("a preview says whom a change reaches", () => {
  const p = { ability: "a", field: "m_previewParticle", changed: false };
  assert.ok(!previewText(p, "Ice", 1).includes("Other abilities"));
  assert.ok(previewText(p, "Ice", 2).includes("Other abilities"));
  assert.equal(previewText({ ...p, changed: true }, "Ice", 1), "Ice plays this file of your mod, not the game's own effect.");
});
