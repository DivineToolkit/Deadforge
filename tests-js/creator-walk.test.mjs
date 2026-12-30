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

test("the neck button reads as an action, and what it does is said above the list", () => {
  assert.deepEqual([softenLabel(46.4), softenLabel(null)], ["Soften neck (46°)", "Soften neck"]);
  assert.match(SOFTEN_HELP, /in your mod at once/);
  const page = source("pages/Animations.tsx");
  assert.ok(page.indexOf("{SOFTEN_HELP}</p>") > 0 && page.indexOf("{SOFTEN_HELP}</p>") < page.indexOf('className="anim-clips"'));
});

test("no long wait is a bare word or dots", () => {
  for (const file of ["App.tsx", "pages/Animations.tsx", "pages/HeroSelect.tsx", "pages/Images.tsx", "pages/Voicelines.tsx", "components/EffectPreview.tsx", "components/EffectTile.tsx"]) {
    assert.doesNotMatch(source(file), />\s*(Loading|Reading)…\s*<|"(Loading|Reading)…"/, file);
  }
  assert.match(source("pages/HeroSelect.tsx"), /Reading the fonts on this computer/);
});

test("the library's head wraps and the extractor's buttons stand above the picture", () => {
  assert.match(source("themes.css"), /\.lib-head \{ display: flex; flex-wrap: wrap;/);
  const page = source("pages/Extractor.tsx");
  assert.ok(page.indexOf('className="ex2-actions"') < page.indexOf("<ModelPreview"));
  assert.match(source("styles.css"), /\.ex2-focus \.mp \{ height: 200px/);
});

test("a long path in a message of the voice panel wraps instead of scrolling it", () => {
  assert.match(source("styles.css"), /\.vo-right p, \.details p \{ overflow-wrap: anywhere; \}/);
});
