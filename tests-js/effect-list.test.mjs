import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { abilityLabels, effectFiles, effectFolder, effectName, filterEffects, folderParts, isTest, joinNamed, realHeroes, shownFolder, visibleRows, withoutTests } from "../src/effects/list.ts";
import { onlyStarts } from "../src/effects/tree.ts";

const list = {
  mod_files: ["particles/abilities/astro/astro_glow.vpcf_c"],
  changed: [],
  game_files: ["particles/abilities/astro/astro_marksman_projectile_impact_flash.vpcf_c", "particles/abilities/disarm_projectile_impact_flash.vpcf_c", "particles/ui/click.vpcf_c"],
};
const files = effectFiles(list, (folder) => (folder.includes("astro") ? "Holliday" : undefined));
const names = (f) => f.map((x) => effectName(x.path));

test("a search finds every word in any order, in the path or the hero's name", () => {
  assert.deepEqual(names(filterEffects(files, "flash astro")), ["astro marksman projectile impact flash"]);
  assert.deepEqual(names(filterEffects(files, "HOLLIDAY")), ["astro glow", "astro marksman projectile impact flash"]);
  assert.deepEqual(names(filterEffects(files, "particles\\ui")), ["click"]);
  assert.equal(filterEffects(files, "abilities/disarm_projectile_impact_flash.vpcf").length, 1, "a name pasted from a file");
  assert.equal(filterEffects(files, "nothing here").length, 0);
  assert.equal(filterEffects(files, "  "), files, "no search, no work");
});

test("the list narrows to a hero, an ability, a kind and what plays", () => {
  const [glow, flash, disarm, click] = files.map((f) => f.path);
  const about = (classes, plays) => ({ classes, plays, parents: [] });
  const known = new Map([[glow, about(["C_OP_RenderSprites"], "fully")], [flash, about(["C_OP_RenderRopes", "C_OP_PositionLock"], "partly")], [disarm, about([], "nothing")]]);
  const of = (search, narrow) => filterEffects(files, search, false, narrow, known).map((f) => f.path);
  assert.deepEqual(of("", { hero: "Holliday" }), [glow, flash]);
  assert.deepEqual(of("", { hero: "Holliday", kind: "ropes" }), [flash]);
  assert.deepEqual(of("", { paths: new Set([disarm]) }), [disarm]);
  assert.deepEqual(of("", { plays: "fully" }), [glow]);
  assert.deepEqual(of("C_OP_PositionLock astro", {}), [flash]);
  assert.deepEqual(filterEffects(files, "C_OP_PositionLock").length, 0, "the index is not read yet");
  assert.deepEqual(effectFiles(list, undefined, (p) => (p === click ? "Haze" : undefined)).map((f) => f.hero), [undefined, undefined, undefined, "Haze"]);
});

test("the developers' tries are left out unless an ability or the mod has them", () => {
  const paths = ["materials/dev/steam_test.vpcf_c", "models/heroes_wip/mcginnis/smoke.vpcf_c", "particles/abilities/a_debuff_test.vpcf_c", "particles/dev/ring.vpcf_c", "particles/ui/click.vpcf_c"];
  const all = effectFiles({ mod_files: ["particles/dev/mine.vpcf_c"], changed: [], game_files: paths });
  assert.deepEqual(names(withoutTests(all, new Set([paths[2]]))), ["mine", "a debuff test", "click", "smoke"]);
  assert.deepEqual(["latest", "contest_a", "devil", "hero_test", "x_debug_2"].map(isTest), [false, false, false, true, true]);
  assert.deepEqual(realHeroes({ astro: "Holliday", test: "Test Hero", genericperson: "Generic Person", targetdummy: "TargetDummy" }), { astro: "Holliday" });
});

test("items of one name are one", () => {
  const item = (code, name, ...effects) => ({ code, name, heroes: [], effects });
  const all = joinNamed([item("grit", "Grit", "a"), item("x", null, "c"), item("upgrade_grit", "Grit", "a", "b"), item("y", null)]);
  assert.deepEqual(all.map((a) => [a.code, a.effects]), [["grit", ["a", "b"]], ["x", ["c"]], ["y", []]]);
});

test("a file that draws nothing opens with what it starts", () => {
  const node = (draws, children = [], more = {}) => ({ path: "a", found: true, disabled: false, end_cap: false, draws, children, ...more });
  const kid = node(["C_OP_RenderSprites"]);
  assert.deepEqual([[], ["C_OP_RenderSound"], ["C_OP_RenderRopes"]].map((d) => onlyStarts(node(d, [kid]))), [true, true, false]);
  assert.deepEqual([onlyStarts(node([])), onlyStarts(node([], [node([], [], { disabled: true })]))], [false, false]);
});

test("the mod's own effects come first and can be shown alone", () => {
  assert.deepEqual([files[0].mod, files[1].mod], [true, false]);
  assert.deepEqual(names(filterEffects(files, "", true)), ["astro glow"]);
  assert.equal(filterEffects(files, "disarm", true).length, 0);
  const changed = effectFiles({ ...list, changed: [list.game_files[1]] });
  assert.deepEqual([names(changed), names(filterEffects(changed, "", true))], [names(files), ["astro glow", "disarm projectile impact flash"]], "a changed file keeps its place");
});

test("a file is shown by its name and folder", () => {
  assert.equal(effectFolder(files[0].path), "abilities/astro");
  assert.equal(effectFolder("particles/a.vpcf_c"), "particles");
  assert.deepEqual([shownFolder(files[0].path), shownFolder("particles/deadforge/mod_93/a.vpcf_c")], ["abilities/astro", "made for your mod"]);
});

test("a folder that does not fit keeps its last name", () => {
  const of = (folder) => folderParts(`particles/${folder}/a.vpcf_c`);
  assert.deepEqual(of("abilities/abrams"), ["abilities", "/abrams"]);
  assert.deepEqual(of("npc/neutrals/neutral_laser"), ["npc/neutrals", "/neutral_laser"]);
  assert.deepEqual([of("npc"), folderParts("particles/a.vpcf_c"), of("deadforge/mod_93")], [["", "npc"], ["", "particles"], ["", "made for your mod"]]);
  const css = readFileSync(new URL("../src/effects/effects.css", import.meta.url), "utf8");
  assert.match(css, /\.efx-folder \{ flex: 1; min-width: 0; display: flex; \}/);
  assert.match(css, /\.efx-folder > span:last-child \{ flex: none; max-width: 100%; direction: rtl; \}/, "the first part gives way, then the start of the last");
});

test("only the rows on screen are drawn", () => {
  const rows = visibleRows(18079, 42, 420000, 600);
  assert.ok(rows.from <= 10000 && rows.to >= 10015 && rows.to - rows.from < 40, JSON.stringify(rows));
  assert.deepEqual(visibleRows(3, 42, 0, 600), { from: 0, to: 3 });
  // The search got shorter while the list was scrolled down.
  assert.deepEqual(visibleRows(3, 42, 420000, 600), { from: 3, to: 3 });
});

test("items go by the name players know, those without one apart", () => {
  const all = [
    { code: "upgrade_zed", name: "Tesla Bullets" },
    { code: "upgrade_a_b", name: null },
    { code: "upgrade_silencer", name: "Silencer" },
    { code: "upgrade_proc_silence", name: "Silencer" },
    { code: "ability_x", name: "Beam" },
  ];
  const { named, unnamed } = abilityLabels(all);
  assert.deepEqual(named.map((n) => n[1]), ["Beam", "Silencer · proc silence", "Silencer · silencer", "Tesla Bullets"]);
  assert.deepEqual([named[0][0], unnamed], ["ability_x", [["upgrade_a_b", "A b"]]]);
  const weapons = (...of) => abilityLabels(of.map((x) => ({ code: `citadel_weapon_${x}_set` }))).unnamed.map((n) => n[1]);
  assert.deepEqual([weapons("bull"), weapons("bull", "tengu")], [["Weapon"], ["Weapon bull set", "Weapon tengu set"]]);
  assert.deepEqual(["particles/a/fire_ring_bad.vpcf_c", "particles/a/bad_fire_ring.vpcf_c"].map(effectName), ["fire_ring_bad", "bad fire ring"], "no verdict on the effect");
  // Two that would read the same keep the whole of it.
  assert.deepEqual(abilityLabels([{ code: "citadel_ability_sprint" }, { code: "ability_a" }, { code: "upgrade_a" }]).unnamed.map((n) => n[1]), ["Ability a", "Sprint", "Upgrade a"]);
});
