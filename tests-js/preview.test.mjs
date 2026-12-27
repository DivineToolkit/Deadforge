import assert from "node:assert/strict";
import test from "node:test";
import { packNotes, unplayedQuestion, unplayedText } from "../src/lib/pack.ts";
import { placeLabels, previewText, refusedText } from "../src/lib/preview.ts";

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
  const p = { ability: "a", field: "m_previewParticle", class: "", changed: false };
  assert.ok(!previewText(p, "Ice", 1).includes("other places"));
  assert.ok(previewText(p, "Ice", 2).includes("other places"));
  assert.match(previewText(p, "Ice", 1), /^Ice starts this effect while you aim\./);
  assert.match(previewText({ ...p, field: "m_Buff/m_strParticleEffect" }, "Ice", 1), /^Ice starts this effect\. With/);
  assert.match(previewText({ ...p, field: "m_skillshotMissParticle" }, "Ice", 1), /^Ice starts this effect when a cast is refused, .*out of range\. With/);
  // The server shows the game's own one to the others.
  assert.match(previewText(p, "Ice", 1), /only there\. Other players may still see the game's own effect\. Your mod/);
  assert.match(previewText({ ...p, field: "m_deploymentInfo/m_previewParticle", changed: true }, "Ice", 1), /Other players may still see/);
  assert.match(previewText({ ...p, field: "m_TargetPreviewParticle" }, "Ice", 1), /while you aim.*Other players may still see/);
  assert.ok(!previewText({ ...p, field: "m_PreviewPathParticle" }, "Ice", 1).includes("Other players"));
  // What the player's own setting decides is said.
  assert.match(previewText({ ...p, field: "m_skillshotMissParticle", quick: "on" }, "Ice", 1), /only for a player whose casting mode for this ability is Instant Cast or Quick Cast\./);
  assert.match(previewText({ ...p, field: "m_skillshotMissParticle", quick: "not_confirm" }, "Ice", 1), /does not play for a player .* is Confirm Cast\./);
  assert.match(previewText({ ...p, quick: "off", changed: true }, "Ice", 1), /is Confirm Cast or Quick Cast\. Other players/);
  assert.match(previewText({ ...p, quick: "not_instant" }, "Ice", 1), /does not show for a player .* is Instant Cast\. Other players/);
  assert.ok(!previewText(p, "Ice", 1).includes("casting mode"));
  // The warning about the ability data stays on the page of the copy.
  assert.match(previewText({ ...p, changed: true }, "Ice", 1), /^Ice plays this file of your mod.*after a game update.*pack the mod again\.$/);
});

test("an effect without a copy says why", () => {
  const p = { ability: "a", field: "m_CastParticle", class: "", changed: false };
  assert.equal(refusedText([]), null);
  assert.equal(refusedText([p]), null);
  assert.equal(refusedText([p, { ...p, refused: "Why." }]), null);
  assert.equal(refusedText([{ ...p, refused: "Why." }]), "Why.");
  assert.match(refusedText([{ ...p, refused: "Why." }, { ...p, field: "b", refused: "Else." }]), /^Why\. None of the 2 places/);
});

test("each place of an ability can be told apart", () => {
  const at = (ability, field, c = "") => ({ ability, field, class: c, changed: false });
  const labels = (all, name = (a) => a.toUpperCase()) => placeLabels(all, name).map((x) => [x.label, x.id]);
  assert.deepEqual(labels([at("b", "x"), at("a", "x")]), [["A", "a x"], ["B", "b x"]]);
  // Two abilities of one name, then places of one ability by class, field and at last a number.
  assert.deepEqual(labels([at("a", "x"), at("b", "x")], () => "Ice"), [["Ice (a)", "a x"], ["Ice (b)", "b x"]]);
  assert.deepEqual(
    labels([at("a", "l/[0]/m_strParticleEffect", "modifier_viscous_goo_aura"), at("a", "l/[1]/m_strParticleEffect", "CCitadel_Slow")]).map((x) => x[0]),
    ["A (ccitadel slow)", "A (viscous goo aura)"],
  );
  assert.deepEqual(labels([at("a", "m_HitParticle"), at("a", "m_strCastEffect")]).map((x) => x[0]), ["A (cast effect)", "A (hit particle)"]);
  assert.deepEqual(labels([at("a", "l/[0]/x", "c"), at("a", "l/[1]/x", "c")]).map((x) => x[0]), ["A (place 1)", "A (place 2)"]);
});

test("a pack says what it goes without and that its ability data is another one", () => {
  assert.equal(packNotes({}), "");
  assert.match(packNotes({ left_out: 1, unplayed: 1, other_data: true }), /nothing starts was left out\. One effect .* left out\. The ability data in your mod is not the game's of today\./);
});
