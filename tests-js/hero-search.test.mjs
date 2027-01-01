import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { heroTexts } from "../src/lib/heroSearch.ts";

const shown = { atlas: "Abrams", ghost: "Lady Geist", archer: "Grey Talon", haze: "Haze", krill: "Mo & Krill" };
const names = { game: shown, shown };
const renamed = { game: shown, shown: { ...shown, atlas: "Big Abe" } };

test("a search that names a hero as the game shows them also looks for how files spell them", () => {
  const said = {
    "vo/abrams": ["vo/atlas"],
    "Abrams vsnd_c": ["atlas vsnd_c"],
    "lady geist": ["ghost", "lady_geist", "ladygeist"],
    "vo/lady geist": ["vo/ghost", "vo/lady_geist", "vo/ladygeist"],
    "lady geist vsnd": ["ghost vsnd", "lady_geist vsnd", "ladygeist vsnd"],
    "vo/grey_talon/": ["vo/archer/", "vo/greytalon/"],
  };
  for (const [typed, also] of Object.entries(said)) assert.deepEqual(heroTexts(typed, names), also, typed);
});

test("a renamed hero's new name finds all that the game's name and the code find", () => {
  const paths = ["models/heroes_wip/abrams/abrams.vmdl_c", "models/heroes_wip/abrams/book.vtex_c", "sounds/vo/atlas/a.vsnd_c", "models/atlas/atlas_model.vmdl_c", "models/big_abe/hat.vmdl_c", "models/haze/haze.vmdl_c"];
  // As the backend finds them: a file that holds every word of one of the texts.
  const found = (query) => {
    const texts = [query, ...heroTexts(query, renamed)].map((t) => t.toLowerCase().split(/\s+/));
    return paths.filter((p) => texts.some((words) => words.every((w) => p.includes(w))));
  };
  assert.deepEqual(found("big abe"), paths.slice(0, 5));
  assert.deepEqual(found("abrams"), paths.slice(0, 5));
  for (const rest of [(n) => `${n} model`, (n) => `heroes_wip/${n}`]) {
    const [now, before] = [found(rest("big abe")), found(rest("abrams"))];
    assert.deepEqual(now, before);
    assert.ok(now.length, rest("big abe"));
  }
});

test("a code, a longer token and a text that names no hero are searched as typed alone", () => {
  for (const typed of ["atlas", "atlas_v2", "haze_v2", "Haze", "abrams_v2", "abrams.vsnd", "myabrams", ".vpcf_c", "vo/nobody", ""]) assert.deepEqual(heroTexts(typed, names), [], typed);
  assert.deepEqual(heroTexts("abrams", { game: {}, shown: {} }), []);
});

test("a mod's blank name for a hero adds no text that every file holds", () => {
  for (const blank of [" ", "_"]) assert.deepEqual(heroTexts("abrams", { game: shown, shown: { ...shown, atlas: blank } }), ["atlas"], blank);
});

test("a count is put only on the mod it was counted on", () => {
  const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
  assert.match(app, /o && o\.path === path && o\.files !== files/);
});
