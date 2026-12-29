import test from "node:test";
import assert from "node:assert/strict";
import { bothSearches, heroQuery } from "../src/lib/heroSearch.ts";

const shown = { atlas: "Abrams", ghost: "Lady Geist", archer: "Grey Talon" };
const names = { game: shown, shown };

test("a search that names a hero as the game shows them also looks for the code name", () => {
  const asked = ["vo/abrams", "Abrams vsnd_c", "vo/abrams_select", "lady geist", ".vpcf_c", "vo/atlas", "vo/nobody"];
  assert.deepEqual(asked.map((q) => heroQuery(q, names)), ["vo/atlas", "atlas vsnd_c", "vo/atlas_select", "ghost", ".vpcf_c", "vo/atlas", "vo/nobody"]);
});

test("the two searches are told as one, with no file twice", () => {
  const found = (...paths) => ({ total_files: 9, matches: paths.length, exts: { txt: paths.length }, rows: paths.map((path) => ({ path, ext: "txt" })) });
  const got = bothSearches(found("abrams.txt", "atlas/abrams.txt"), found("atlas/abrams.txt", "atlas.txt"));
  assert.deepEqual(got, found("abrams.txt", "atlas/abrams.txt", "atlas.txt"));
});
