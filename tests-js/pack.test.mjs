import test from "node:test";
import assert from "node:assert/strict";
import { backupChoices, editList, editTotal, packChoice, packLine } from "../src/lib/pack.ts";

const none = { voice_edits: 0, vfx_edits: 0, tex_edits: 0, anim_edits: 0, clip_edits: 0, camera_edits: 0, model_edits: 0, phys_edits: 0 };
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

test("the first backup of a pak is offered first, as the original", () => {
  const kept = (...names) => names.map((name) => ({ name, bytes: 3 }));
  const backups = { "pak05_dir.vpk": kept("pak05_dir.vpk.bak", "pak05_dir.vpk.bak2"), "pak07_dir.vpk": kept("pak07_dir.vpk.bak") };
  assert.deepEqual(
    backupChoices({ backups }).map((b) => [b.pak, b.name, b.original]),
    [
      ["pak05_dir.vpk", "pak05_dir.vpk.bak", true],
      ["pak05_dir.vpk", "pak05_dir.vpk.bak2", false],
      ["pak07_dir.vpk", "pak07_dir.vpk.bak", true],
    ],
  );
  assert.deepEqual(backupChoices({}), []);
});
