import test from "node:test";
import assert from "node:assert/strict";
import { abilityLabels, effectFiles, effectFolder, effectName, filterEffects, visibleRows } from "../src/effects/list.ts";

const list = {
  mod_files: ["particles/abilities/astro/astro_glow.vpcf_c"],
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

test("the mod's own effects come first and can be shown alone", () => {
  assert.deepEqual([files[0].mod, files[1].mod], [true, false]);
  assert.deepEqual(names(filterEffects(files, "", true)), ["astro glow"]);
  assert.equal(filterEffects(files, "disarm", true).length, 0);
});

test("a file is shown by its name and folder", () => {
  assert.equal(effectFolder(files[0].path), "abilities/astro");
  assert.equal(effectFolder("particles/a.vpcf_c"), "particles");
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
  assert.deepEqual(named.map((n) => n[1]), ["Beam", "Silencer · upgrade proc silence", "Silencer · upgrade silencer", "Tesla Bullets"]);
  assert.deepEqual([named[0][0], unnamed], ["ability_x", [["upgrade_a_b", "upgrade a b"]]]);
});
