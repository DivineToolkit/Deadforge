import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { codeOf, codesFor, labelOf, wordsWithHero } from "../src/lib/heroCode.ts";
import { folderHero, heroRank, modelTitle, tellApart } from "../src/lib/modelHeroes.ts";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8").replaceAll("\r\n", "\n");
const OLD = JSON.parse(read("../src/lib/oldHeroes.json"));
const game = { atlas: "Abrams", astro: "Holliday", orion: "Grey Talon", ghost: "Lady Geist", viscous: "Viscous", haze: "Haze", werewolf: "Silver", krill: "Mo & Krill" };
const names = { game, shown: { ...game, atlas: "Bob the Second", haze: "Abrams" } };

test("a renamed hero is found by the game's names and shown by the mod's", () => {
  const code = (x) => codeOf(x, names.game, OLD);
  for (const x of ["abrams", "Abrams_v2", "bull", "atlas"]) assert.equal(code(x), "atlas", x);
  // The name of another now, but not of its files.
  assert.equal(code("haze"), "haze");
  assert.equal(code("bob_the_second"), "bob_the_second");
  const of = (x) => codeOf(x, names.game, OLD);
  assert.deepEqual(folderHero("abrams", names, of), { key: "atlas", name: "Bob the Second" });
  assert.equal(heroRank("models/heroes_staging/abrams/abrams.vmdl_c", names, of), 0);
});

test("a label has the hero's name now and what the file calls it", () => {
  const plain = { game, shown: game };
  const said = (x, n = plain) => labelOf(x, n, OLD);
  for (const [x, label] of [
    ["abrams", "Abrams (atlas)"], ["holliday", "Holliday (astro)"], ["astro", "Holliday (astro)"], ["haze", "Haze"], ["mo_krill", "Mo & Krill (krill)"],
    ["Viscous_v1", "Viscous (Viscous_v1)"], ["archer", "Grey Talon (archer)"], ["geist", "Lady Geist (geist)"],
    ["haze_wip", "Haze (haze_wip)"], ["werewolf_transform", "Silver (werewolf_transform)"],
    ["gen_man", "gen_man"], ["npc_trooper_boss", "Trooper boss"], ["(none)", "No hero"], [null, "–"], ["_", "_"],
  ]) assert.equal(said(x), label);
  assert.deepEqual([said("abrams", names), said("atlas", names)], ["Bob the Second (abrams)", "Bob the Second (atlas)"]);
});

// The names as the pages hold them, with a made-up backend.
const hooks = registerHooks({
  resolve: (name, context, next) => (name.startsWith(".") && existsSync(new URL(`${name}.ts`, context.parentURL)) ? next(`${name}.ts`, context) : next(name, context)),
  load: (url, context, next) => (url.endsWith(".json") ? { format: "module", source: `export default ${readFileSync(new URL(url), "utf8")}`, shortCircuit: true } : next(url, context)),
});
let asked = [];
globalThis.window = Object.assign(new EventTarget(), {
  HTMLIFrameElement: class {},
  __TAURI_INTERNALS__: { invoke: (name) => new Promise((ok) => name === "hero_names" && asked.push({ ok })) },
});
const on = { addEventListener() {}, removeEventListener() {} };
globalThis.document = { ...on, nodeType: 9, activeElement: null, body: null };
globalThis.localStorage = { getItem: () => null, setItem() {} };
globalThis.IS_REACT_ACT_ENVIRONMENT = true;
const React = (await import("react")).default;
const { createRoot } = (await import("react-dom/client")).default;
const { useHeroNames } = await import("../src/lib/heroes.ts");
const { notifyEdits, notifyMod } = await import("../src/lib/edits.ts");
hooks.deregister();

test("the names of one mod are gone when another is opened", async () => {
  const act = (f) => React.act(async () => void (await f()));
  let now;
  const Page = () => ((now = useHeroNames()), null);
  const root = createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });
  await act(() => root.render(React.createElement(Page)));
  assert.equal(asked.length, 1);
  await act(() => asked[0].ok(names));
  assert.equal(now.shown.atlas, "Bob the Second");
  // An answer about the mod before that comes last is not taken.
  await act(() => notifyEdits());
  await act(() => notifyMod());
  assert.equal(asked.length, 3);
  await act(() => asked[2].ok({ game, shown: game }));
  await act(() => asked[1].ok(names));
  assert.equal(now.shown.atlas, "Abrams");
  await act(() => root.unmount());
  assert.match(read("../src/App.tsx"), /onChanged=\{\(o\) => \{\s*notifyMod\(\);/);
});

test("a portrait is asked for by the name the game has for it", async () => {
  const { portraitPath } = await import("../src/lib/heroes.ts");
  const at = (name) => `panorama/images/heroes/${name}.vtex_c`;
  assert.deepEqual(["frog", "hornet", "atlas", "haze"].map(portraitPath), ["frog_mm_psd", "hornet_sm_png", "bull_sm_psd", "haze_sm_psd"].map(at));
  // No page builds the name for itself.
  const src = new URL("../src/", import.meta.url);
  for (const f of ["components/HeroFace.tsx", "pages/Extractor.tsx"]) assert.doesNotMatch(readFileSync(new URL(f, src), "utf8"), /_sm_psd\.vtex_c/);
});

test("a model is called by its hero first, and by its file where it is of none", () => {
  const plain = { game, shown: game };
  const of = (x) => codeOf(x, game, OLD);
  for (const [path, title] of [
    ["models/heroes_staging/ghost/ghost.vmdl_c", "Lady Geist"],
    ["models/heroes_staging/ghost/geist_staff_long.vmdl_c", "Lady Geist: staff long"],
    ["models/heroes_staging/archer/archer_mortar_model.vmdl_c", "Grey Talon: mortar model"],
    ["models/heroes_staging/ghost/hat.vmdl_c", "Lady Geist: hat"],
    ["models/heroes_staging/haze/haze_v2.vmdl_c", "Haze: v2"],
    ["models/heroes_staging/thirdperson_poses.vmdl_c", "thirdperson_poses"],
    ["models/props/crate.vmdl_c", "crate"],
  ]) assert.equal(modelTitle(path, plain, of), title);
  const two = ["models/a/haze/haze.vmdl_c", "models/a/haze/haze_wip.vmdl_c"];
  assert.deepEqual([...tellApart(two, () => "Haze").values()], ["Haze · a/haze/haze", "Haze · a/haze/haze_wip"], "in one folder their files tell them apart");
});

test("a file's words have the hero's name in place of the code", () => {
  const plain = { game: { ...game, genericperson: "Test Hero" }, shown: { ...game, genericperson: "Test Hero" } };
  const said = (x, only) => wordsWithHero(x, plain, OLD, only);
  assert.equal(said("Ally astro bounce pad"), "Ally Holliday bounce pad");
  assert.equal(said("Mo krill dig"), "Mo & Krill dig");
  assert.equal(said("generic ping"), "generic ping", "anybody");
  assert.equal(said("hazel"), "hazel", "only whole words");
  assert.equal(said("ghost fire", "haze"), "ghost fire", "a common word, when another hero is meant");
  assert.equal(said("ghost fire", "ghost"), "Lady Geist fire");
});

test("a search by the name that is shown finds what the files call the hero", () => {
  const old = { bull: "atlas", spectre: "ghost", geist: "ghost", generic: "genericperson" };
  const names = { game: { atlas: "Abrams", astro: "Holliday", haze: "Haze", ghost: "Lady Geist" }, shown: { atlas: "Abrams", astro: "Doc", haze: "Haze", ghost: "Lady Geist" } };
  assert.deepEqual(codesFor("Abr", names, old), ["atlas", "bull"]);
  assert.deepEqual(codesFor("doc", names, old), ["astro", "holliday"], "a hero the mod renamed");
  assert.deepEqual(codesFor("lady", names, old), ["ghost", "spectre", "geist"]);
  assert.deepEqual(codesFor("haze", names, old), [], "the files say so too");
  assert.deepEqual(codesFor("ping", names, old), []);
});
