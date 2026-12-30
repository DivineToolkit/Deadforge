import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { heroQuery } from "../src/lib/heroSearch.ts";

const shown = { atlas: "Abrams", ghost: "Lady Geist", archer: "Grey Talon", haze: "Haze", krill: "Mo & Krill" };
const names = { game: shown, shown };

test("a search that names a hero as the game shows them also looks for the code name", () => {
  const said = {
    "vo/abrams": "vo/atlas",
    "Abrams vsnd_c": "atlas vsnd_c",
    "lady geist": "ghost",
    "vo/lady geist": "vo/ghost",
    "lady geist vsnd": "ghost vsnd",
    "vo/grey_talon/": "vo/archer/",
    "mo & krill": "krill",
  };
  for (const [typed, also] of Object.entries(said)) assert.equal(heroQuery(typed, names), also, typed);
});

test("a renamed hero is found by the game's name, the mod's and the code", () => {
  const renamed = { game: shown, shown: { ...shown, atlas: "Big Abe" } };
  for (const typed of ["vo/abrams", "vo/big abe", "vo/Big_Abe"]) assert.equal(heroQuery(typed, renamed), "vo/atlas", typed);
  assert.equal(heroQuery("vo/atlas", renamed), "vo/atlas");
});

test("a code, a longer token and a text that names no hero stay as typed", () => {
  for (const typed of ["atlas", "atlas_v2", "haze_v2", "Haze", "abrams_v2", "abrams.vsnd", "myabrams", ".vpcf_c", "vo/nobody", ""]) assert.equal(heroQuery(typed, names), typed);
  assert.equal(heroQuery("abrams", { game: {}, shown: {} }), "abrams");
});

test("a count is put only on the mod it was counted on", () => {
  const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
  assert.match(app, /o && o\.path === path && o\.files !== files/);
});
