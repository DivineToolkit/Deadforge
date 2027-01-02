import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { folderHero, heroRank } from "../src/lib/modelHeroes.ts";
import { SOFTEN_HELP, softenLabel } from "../src/lib/animNames.ts";

const source = (path) => readFileSync(new URL(`../src/${path}`, import.meta.url), "utf8").replaceAll("\r\n", "\n");
const game = { orion: "Grey Talon", atlas: "Abrams" };
const names = { game, shown: game };
const codeOf = (x) => ({ archer: "orion", bull: "atlas" })[x.replace(/_v\d+$/, "")] ?? x.replace(/_v\d+$/, "");

test("a hero's folders go by one name", () => {
  for (const folder of ["archer", "archer_v2"]) assert.deepEqual(folderHero(folder, names, codeOf), { key: "orion", name: "Grey Talon" });
  assert.deepEqual(folderHero("atlas_detective", names, codeOf), { key: "atlas_detective", name: "Atlas detective" });
});

test("heroes come before their other files, and those before props", () => {
  const at = (p) => heroRank(`models/${p}.vmdl_c`, names, codeOf);
  assert.deepEqual([at("heroes_staging/archer/archer"), at("heroes_staging/archer/archer_arrow"), at("props/butterfly"), at("heroes_wip/butcher/butcher")], [0, 1, 2, 2]);
  assert.match(source("pages/Physics.tsx"), /\(listed \?\? \[\]\)\s*\.map/);
});

test("the neck button reads as an action, and says what it does", () => {
  assert.deepEqual([softenLabel(46.4), softenLabel(null)], ["Soften neck (46°)", "Soften neck"]);
  assert.match(SOFTEN_HELP, /in your mod at once/);
  const page = source("pages/Animations.tsx");
  assert.match(page, /title=\{SOFTEN_HELP\} onClick=\{\(\) => void soften\(c, true\)\}/);
});

test("no long wait is a bare word or dots", () => {
  for (const file of ["App.tsx", "pages/Animations.tsx", "pages/HeroSelect.tsx", "pages/Images.tsx", "pages/Voicelines.tsx", "components/EffectPreview.tsx", "components/EffectTile.tsx"]) {
    assert.doesNotMatch(source(file), />\s*(Loading|Reading)…\s*<|"(Loading|Reading)…"/, file);
  }
  assert.match(source("pages/HeroSelect.tsx"), /Reading the fonts on this computer/);
});

test("a long path in a message of the voice panel wraps instead of scrolling it", () => {
  assert.match(source("pages/voicelines.css"), /\.vl-note \{[^}]*overflow-wrap: anywhere;/);
  assert.match(source("pages/browser.css"), /\.fb-note \{[^}]*overflow-wrap: anywhere; \}/);
});
