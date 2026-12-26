import assert from "node:assert/strict";
import test from "node:test";
import { packNotes, unplayedQuestion, unplayedText } from "../src/lib/pack.ts";
import { previewText } from "../src/lib/preview.ts";

test("a pack without what never plays is a choice, never the first one", () => {
  const q = unplayedQuestion({ paths: ["particles/new.vpcf_c"], said: "Why." });
  assert.equal(q.title, "One effect most likely never plays");
  assert.ok(q.text.startsWith("Why.\n\n"));
  assert.deepEqual(q.choices.map((c) => [c.id, !!c.primary]), [["cancel", true], ["leave", false]]);
  // Nothing can be left out when the client plays the file and only the server does not.
  assert.equal(unplayedQuestion({ paths: [], said: "Why." }).choices[1].label, "Pack anyway");
  assert.equal(unplayedText({}), "");
  assert.equal(unplayedText({ unplayed: 2 }), " 2 effects that most likely never play were left out.");
});

test("a preview says whom a change reaches", () => {
  const p = { ability: "a", field: "m_previewParticle", changed: false };
  assert.ok(!previewText(p, "Ice", 1).includes("Other abilities"));
  assert.ok(previewText(p, "Ice", 2).includes("Other abilities"));
  // The warning about the ability data stays on the page of the copy.
  assert.match(previewText({ ...p, changed: true }, "Ice", 1), /^Ice plays this file of your mod.*after a game update.*pack the mod again\.$/);
});

test("a pack says what it goes without and that its ability data is another one", () => {
  assert.equal(packNotes({}), "");
  assert.match(packNotes({ left_out: 1, unplayed: 1, other_data: true }), /nothing starts any more was left out\. One effect .* left out\. The ability data in your mod is not the game's of today\./);
});
