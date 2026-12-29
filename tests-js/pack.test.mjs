import test from "node:test";
import assert from "node:assert/strict";
import { asideLine, backupChoices, backupsSize, editList, editsCard, editTotal, forSavesLine, freedText, freeQuestion, installedText, packChoice, packLine, putBackMoves, savedQuestion, saveOverQuestion } from "../src/lib/pack.ts";

const none = { voice_edits: 0, vfx_edits: 0, tex_edits: 0, anim_edits: 0, clip_edits: 0, camera_edits: 0, model_edits: 0, phys_edits: 0, data_edits: 0 };
const info = (more) => ({ paks: [{ name: "pak01_dir.vpk" }, { name: "pak05_dir.vpk" }], opened: null, free: "pak02_dir.vpk", vpk: "C:/a.vpk", game: false, ...none, ...more });

test("another mod never stays the target after a mod is opened", () => {
  const first = packChoice(null, info({ vpk: "C:/addons/pak01_dir.vpk", opened: "pak01_dir.vpk" }));
  assert.equal(first.name, "pak01_dir.vpk");
  assert.equal(packChoice(first, info({ vpk: "C:/addons/pak05_dir.vpk", opened: "pak05_dir.vpk" })).name, "pak05_dir.vpk");
  assert.equal(packChoice(first, info({ vpk: "C:/mods/b.vpk" })).name, "pak02_dir.vpk");
});

test("your own choice stays while the same mod is open", () => {
  const cur = { vpk: "C:/a.vpk", name: "pak05_dir.vpk" };
  assert.equal(packChoice(cur, info({})), cur);
  assert.equal(packChoice({ ...cur, name: "pak09_dir.vpk" }, info({})).name, "pak02_dir.vpk");
  assert.equal(packChoice(null, info({ free: null })).name, "");
});

test("every kind of change is counted and named", () => {
  assert.equal(editTotal(info({ phys_edits: 1 })), 1);
  assert.equal(packLine(info({ phys_edits: 1 })), "Your changes: 1 physics change.");
  const all = info({ voice_edits: 1, vfx_edits: 2, tex_edits: 1, anim_edits: 1, clip_edits: 3, camera_edits: 1, model_edits: 1, phys_edits: 2 });
  assert.equal(editTotal(all), 12);
  assert.equal(editList(all), "1 voiceline, 2 effects, 1 image or title, 1 animation set, 3 animation clips, 1 camera fix, 1 replaced model, 2 physics changes");
});

test("the card says what goes into the game when nothing changed", () => {
  assert.match(packLine(info({})), /Installs the mod as it is/);
  assert.match(packLine(info({ game: true })), /Change something first/);
  assert.match(packLine(info({ game: true, voice_edits: 1 })), /not the game's own files/);
});

const AT = new Date(2026, 11, 22, 14, 5).getTime();
const kept = (...ours) => ours.map((o, n) => ({ name: `pak05_dir.vpk.bak${n ? n + 1 : ""}`, bytes: 3, ours: o, at: AT }));

test("a backup is called what the record proves", () => {
  const files = [{ from: "before" }, { from: "earlier" }, {}, { ours: true }].map((b) => ({ ...kept(false)[0], ...b }));
  const told = backupChoices({ backups: { "pak05_dir.vpk": files } }).map((b) => b.what.replace(/, 22 December 2026.*/, ""));
  assert.deepEqual(told, ["the oldest copy from before Deadforge", "an earlier copy", "another file", "your earlier pack"]);
  assert.match(backupChoices({ backups: { "pak05_dir.vpk": kept(true) } })[0].what, /22 December 2026.*14:05/);
  assert.deepEqual(backupChoices({}), []);
  assert.equal(backupsSize(files.map((b) => ({ ...b, bytes: 1024 * 1024 }))), "4, 4.0 MB");
});

test("putting a file back says when your changes will lie on it", () => {
  const b = { ...kept(true)[0], pak: "pak05_dir.vpk" };
  const mine = info({ opened: "pak05_dir.vpk", vfx_edits: 1 });
  assert.match(putBackMoves(mine, b), /lie on this file.*adds to it/);
  assert.doesNotMatch(putBackMoves(mine, { ...b, ours: false }), /adds to it/);
  assert.equal(putBackMoves(mine, { ...b, base: true }), "");
  assert.equal(putBackMoves(info({ opened: "pak05_dir.vpk" }), b), "");
  assert.equal(putBackMoves(info({ opened: "pak07_dir.vpk", vfx_edits: 1 }), b), "");
});

test("a pack with your saved changes in it offers to go on with them or to start from it", () => {
  const own = { at: AT, has_saved: true, base: true, newer: false };
  const q = (own_pack, more) => savedQuestion({ unloaded_save: true, own_pack, ...more });
  const ids = (x) => x.choices.map((c) => c.id);
  const full = q(own);
  assert.equal(full.title, "This file already contains your saved changes");
  assert.deepEqual(full.choices.map((c) => c.label), ["Keep editing them", "Start from this file as it is", "Not now"]);
  assert.match(full.text, /further changes add to what is in it.*stay on disk/);
  // No copy of the mod under it: said, and not offered.
  const bare = q({ ...own, base: false });
  assert.deepEqual(ids(bare), ["start", "later"]);
  assert.match(bare.text, /no whole copy/);
  // The mod under it comes in several files: how to get to it is said.
  const parts = q({ ...own, base: false, parts: true, newer: true });
  assert.deepEqual(ids(parts), ["later", "start"]);
  assert.equal(parts.choices.find((c) => c.primary).id, "later", "Enter does what the text advises");
  assert.match(parts.text, /put that file back/);
  assert.doesNotMatch(parts.text, /no whole copy|on this file:/);
  // What was saved after the install is never out of reach.
  assert.deepEqual(ids(q({ ...own, base: false, newer: true })), ["restore", "start", "later"]);
  assert.match(q({ ...own, newer: true }).text, /saved after that is not in it/);
  // A pack of another mod, with and without a save for the file that was here.
  const other = { at: AT, from: "C:/mods/a.vpk", has_saved: false, base: false, newer: false };
  assert.deepEqual(ids(savedQuestion({ own_pack: other })), ["start", "later"]);
  assert.match(savedQuestion({ own_pack: other }).text, /open C:\/mods\/a\.vpk instead/);
  assert.deepEqual(ids(q(other, { other_mod: true })), ["restore", "later"]);
  assert.match(q(other, { other_mod: true }).text, /not made on it/);
  assert.match(q({ ...other, base: true }).text, /still in your backups.*lie on it/);
  assert.match(q(undefined, { other_mod: true }).text, /another mod/);
  assert.equal(savedQuestion({}), null);
});

test("restoring over newer changes says what happens to them", () => {
  assert.doesNotMatch(savedQuestion({ unloaded_save: true }).text, /take the place/);
  assert.match(savedQuestion({ unloaded_save: true, dirty: true }).text, /Your saved changes take the place of the changes made since.*Undo brings those back/);
  const bare = { at: AT, has_saved: true, base: false, newer: false };
  assert.doesNotMatch(savedQuestion({ unloaded_save: true, dirty: true, own_pack: bare }).text, /take the place/);
});

test("undoing a restore over a pack says what the newer changes lie on then", () => {
  const own = { at: AT, has_saved: true, base: true, newer: false };
  assert.match(savedQuestion({ unloaded_save: true, dirty: true, own_pack: own }).text, /Undo brings those back, but they lie on that other file then, not on this pack/);
});

test("a pack whose changes were set aside says where they are", () => {
  const own = { at: AT, has_saved: false, emptied: true, base: true, newer: false };
  const q = savedQuestion({ own_pack: own });
  assert.equal(q.title, "This file already contains your changes");
  assert.match(q.text, /set aside.*under Backups/);
  assert.doesNotMatch(q.text, /your saved changes/i);
  assert.deepEqual([q.choices.map((c) => c.id), q.choices[0].primary], [["later", "restore", "start"], true]);
  assert.match(savedQuestion({ own_pack: own, dirty: true }).text, /none of the changes made since.*Undo brings those back/);
  assert.deepEqual(savedQuestion({ own_pack: { ...own, base: false } }).choices.map((c) => c.id), ["later", "start"]);
});

test("a pack that another program changed is not called the one Deadforge made", () => {
  for (const own of [{ has_saved: true, base: true, newer: false }, { has_saved: false, emptied: true, base: true, newer: false }]) {
    assert.match(savedQuestion({ own_pack: { ...own, at: AT } }).text, /It is the pack Deadforge made on 22 December/);
    assert.match(savedQuestion({ own_pack: own }).text, /no note of making exactly this file: another program may have changed it/);
  }
});

test("an install says which files were gone from your pack", () => {
  const r = { path: "C:/addons/pak05_dir.vpk", files: 9, edited: 1, bytes: 1024, backup: null, launched: false };
  assert.equal(installedText(r, "pak05_dir.vpk"), "Installed C:/addons/pak05_dir.vpk (9 files, 1 edited, 1 KB).");
  assert.match(installedText({ ...r, put_back: ["a.vmdl_c"] }, "pak05_dir.vpk"), / pak05_dir\.vpk was changed after Deadforge installed it\. These files were not in it any more, and are again: a\.vmdl_c\.$/);
  assert.match(installedText({ ...r, put_back: ["a", "b", "c", "d", "e"] }, ""), /again: a, b, c and 2 more\.$/);
  assert.match(installedText({ ...r, late: "C:/x.bak2, C:/x.bak3" }, "pak05_dir.vpk"), /wrote pak05_dir\.vpk while.*kept as C:\/x\.bak2, C:\/x\.bak3\./);
  assert.match(installedText({ ...r, left: "C:/x.bak2" }, "pak05_dir.vpk"), /could not be deleted.*It is C:\/x\.bak2 now\./);
});

test("a save over changes that were not restored offers to keep both first", () => {
  const q = saveOverQuestion({ at: AT, has_saved: true, base: true, newer: false });
  assert.deepEqual([q.choices[0].id, q.choices[0].primary], ["keep", true]);
  assert.match(q.text, /has them in it already/);
  assert.doesNotMatch(saveOverQuestion().text, /has them in it already/);
});

test("a save that was set aside is told by its size and time", () => {
  assert.match(asideLine({ name: "a", at: AT, edits: 1 }), /^1 change, saved 22 December 2026.*14:05$/);
  assert.match(asideLine({ name: "a", at: AT, edits: 3 }), /^3 changes,/);
  assert.match(asideLine({ name: "a", at: AT }), /can't be read/);
});

test("packs kept for saved changes say how many, how much, and what deleting them costs", () => {
  const s = { packs: 4, bytes: 5 * 1024 * 1024 };
  assert.equal(forSavesLine(s), "4 older packs of yours, 5.0 MB, kept only for changes you saved.");
  assert.match(forSavesLine({ ...s, packs: 1 }), /^1 older pack of yours, /);
  const q = freeQuestion(s);
  assert.match(q.text, /frees 5\.0 MB.*saved changes stay.*Undo and Revert can't go back/);
  assert.equal(q.choices.find((c) => c.primary).id, "cancel");
  assert.equal(freedText({ deleted: ["a", "b"], left: ["c (in use)"] }), "Deleted a, b. Could not delete c (in use).");
  assert.equal(freedText({ deleted: [] }), "Nothing was deleted.");
});

test("home counts what the bar counts", () => {
  const state = { edits: 3, counts: { ...none, vfx_edits: 3 } };
  assert.deepEqual(editsCard(true, state), { edits: 3, title: "3 edits", text: "3 effects" });
  assert.equal(editsCard(true, { edits: 0 }).text, "Nothing changed yet.");
  // Before the answer is there it says so, not "0 edits".
  assert.equal(editsCard(true, null).title, "Counting…");
  assert.equal(editsCard(false, state).text, "Open a mod to see your edits.");
  const failed = editsCard(true, null, "no answer");
  assert.deepEqual([failed.title, failed.text], ["Not counted", "Your changes could not be counted: no answer"]);
});
