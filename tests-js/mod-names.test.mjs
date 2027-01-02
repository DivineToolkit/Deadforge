import assert from "node:assert/strict";
import test from "node:test";
import { ago, clashText, cutText, guessName, isNamed, kindsOf, kindText, nameOfFile, namesApart, stem } from "../src/lib/modNames.ts";

const NAMES = { game: { haze: "Haze", ghost: "Lady Geist", inferno: "Infernus" }, shown: { haze: "Haze", ghost: "Lady Geist", inferno: "Infernus" } };
const looks = (heroes, kinds, clashes = []) => ({ id: "pak05_dir.vpk", heroes, kinds, files: 1, clashes, cut: false, gone: [] });

test("a mod gets a readable name from the file it came in", () => {
  assert.equal(nameOfFile("haze_red-skin_v2_dir.vpk"), "Haze red-skin v2");
  assert.equal(nameOfFile("Clean HUD.zip"), "Clean HUD");
  assert.equal(nameOfFile("pak01_dir.vpk"), null, "a number is no name");
  assert.equal(stem("_disabled/pak05_dir.vpk"), "pak05");
});

test("only a mod whose file is cut off says so", () => {
  assert.match(cutText({ ...looks([], {}), cut: true }), /Download it again/);
  assert.equal(cutText({ ...looks([], {}), cut: false }), null);
  assert.equal(cutText(undefined), null);
  assert.match(cutText({ ...looks([], {}), gone: ["pak05_001.vpk"] }), /one of them is missing or damaged: pak05_001\.vpk\. What is in it/);
});

test("a mod that nobody named is called after what is in it", () => {
  assert.equal(guessName("pak05_dir.vpk", looks(["haze"], { vmdl_c: 1, vtex_c: 8 }), NAMES), "Haze model");
  assert.equal(guessName("pak05_dir.vpk", looks(["haze", "ghost"], { vsnd_c: 8 }), NAMES), "Haze and Lady Geist sounds");
  assert.equal(guessName("pak05_dir.vpk", looks(["haze", "ghost", "inferno"], { vtex_c: 8 }), NAMES), "Haze and 2 more pictures");
  assert.equal(guessName("_disabled/pak05_dir.vpk", looks([], { vtex_c: 8 }), NAMES), "Picture mod pak05", "no hero in it");
  assert.equal(guessName("pak05_dir.vpk", undefined, NAMES), "Mod pak05");
  // The name the app gave itself, also after the mod moved to another number.
  assert.ok(!isNamed("pak07_dir.vpk", { title: "Mod pak05" }) && !isNamed("pak07_dir.vpk", { title: " " }) && isNamed("pak07_dir.vpk", { title: "Hat" }));
});

test("the id Deadlock Mod Manager puts before a file is no name", () => {
  const file = "local-125406cc-3d41-41a9-9c17-57b69331769f_pak05_dir.vpk";
  assert.equal(stem(file), "pak05");
  assert.equal(stem("C:\\mods\\" + file), "pak05");
  assert.equal(nameOfFile(file), null);
  assert.equal(guessName(file, looks(["haze"], { vmdl_c: 1 }), NAMES), "Haze model");
  assert.ok(!isNamed(file, { title: "Mod local-125406cc-3d41-41a9-9c17-57b69331769f_pak05" }), "given by an older version");
  // A file that came with a name keeps it, whatever is in it.
  assert.equal(guessName("red_haze_dir.vpk", looks(["haze"], { vmdl_c: 1 }), NAMES), "Red haze");
});

test("two mods that would read the same get their number, and the game's stand-in names none", () => {
  const ids = ["pak05_dir.vpk", "_disabled/pak07_dir.vpk", "pak09_dir.vpk"];
  const name = (id) => (id === "pak09_dir.vpk" ? "Hat" : "Haze model");
  assert.deepEqual([...namesApart(ids, name).values()], ["Haze model (pak05)", "Haze model (pak07)", "Hat"]);
  const names = { game: { ...NAMES.game, genericperson: "Test Hero" }, shown: { ...NAMES.shown, genericperson: "Test Hero" } };
  assert.equal(guessName("pak05_dir.vpk", looks(["haze", "genericperson"], { vmdl_c: 1 }), names), "Haze model");
});

test("its files are counted by kind, and clashes are said with the other mod's name", () => {
  assert.deepEqual(kindsOf(looks([], { vtex_c: 40, png: 1, vmdl_c: 1, vcss_c: 2 })).map(kindText), ["41 textures", "1 model", "2 interface files"]);
  assert.equal(clashText(looks([], {}), (x) => x), null);
  assert.equal(clashText(looks([], {}, [{ id: "a", files: 4 }, { id: "b", files: 1 }]), (x) => x.toUpperCase()), "4 of its files are in A too, but different, and 1 of its files is in B too, but different. The game uses only one of them.");
});

test("times are said as people say them", () => {
  assert.deepEqual([0, 5, 70, 60 * 30, 60 * 24 * 9].map((m) => ago(1e12 - m * 60000, 1e12)), ["just now", "5 min ago", "1 h ago", "yesterday", "9 days ago"]);
});
