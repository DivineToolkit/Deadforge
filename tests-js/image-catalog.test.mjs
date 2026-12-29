import test from "node:test";
import assert from "node:assert/strict";
import { fileStemFor, heroPicture, modelHero, pictureName, sameNames, storeGroup, storeLabel } from "../src/lib/imageCatalog.ts";

test("hero model detection works without a portrait", () => {
  const known = new Set(["nurse", "hornet", "dynamo", "warden"]);
  const resolve = (name) => known.has(name) ? name : undefined;
  for (const [path, hero] of [
    ["heroes_wip/nurse/nurse", "nurse"],
    ["heroes_staging/hornet_v3/hornet", "hornet"],
    ["heroes_staging/prof_dynamo/prof_dynamo", "dynamo"],
    ["heroes/warden/extra/prop", "warden"],
    ["architecture/arch_nursery/nurse", undefined],
    ["heroes/_prefabs/camera", undefined],
  ]) assert.equal(modelHero("models/" + path + ".vmdl_c", resolve), hero);
});

test("store backgrounds, tabs and tooltips stay separate for bulk edits", () => {
  for (const [file, group, label] of [
    ["catalog_shop_bg_spirit", "Backgrounds", "Spirit"],
    ["catalog_shop_tab_icon_weapon", "Tabs", "Icon weapon"],
    ["catalog_tooltip_bg_modifies_vitality", "Tooltips", "Modifies vitality"],
    ["cards/card_backer_weapon_t3", "Cards", "Weapon tier 3"],
    ["filters/icon_late_game", "Filters", "Icon late game"],
  ]) {
    const path = "panorama/images/shop/catalog/" + file + "_psd.vtex_c";
    assert.equal(storeGroup(path), group);
    assert.equal(storeLabel(path), label);
  }
  assert.notEqual(storeLabel("shop/card_backer_png.vtex_c"), storeLabel("shop/card_backer_psd.vtex_c"));
});

test("only pictures that share a name say their format", () => {
  const name = (p) => {
    const m = /\/([a-z]+)_(sm|card)_/.exec(p);
    return m && { of: m[1] + m[2], label: m[2] === "sm" ? "Small" : "Card" };
  };
  const [png, psd, card] = ["h/astro_sm_png.vtex_c", "h/astro_sm_psd.vtex_c", "h/astro_card_psd.vtex_c"];
  assert.deepEqual([...sameNames([png, card, psd, "h/other_psd.vtex_c", "h/bull_sm_psd.vtex_c"], name)], [[png, "Small (PNG)"], [psd, "Small (PSD)"]]);
});

test("a hero's picture goes by the hero and what it shows", () => {
  const at = (f) => `panorama/images/heroes/${f}.vtex_c`;
  const names = (raw) => ({ bull: "Abrams" })[raw] ?? raw;
  const name = (p) => pictureName(p, names, () => "other");
  assert.equal(name(at("bull_card_psd")), "Abrams card");
  assert.equal(name(at("bull_card_gloat_psd")), "Abrams card, gloating");
  assert.equal(name(at("bull_sm_psd_19f8ca40")), "Abrams small portrait");
  assert.equal(name(at("bull_sm_gray_psd")), "Abrams small portrait, gray");
  assert.equal(name("panorama/images/hud/x_psd.vtex_c"), "other");
  assert.equal(heroPicture(at("roster_psd")), null);
  assert.equal(fileStemFor("Abrams card, gloating"), "abrams_card_gloating");
});

test("no two pictures of one name and format are called alike", () => {
  const name = () => ({ of: "bull_sm", label: "Small" });
  const got = sameNames(["h/bull_sm_psd_19f8ca40.vtex_c", "h/bull_sm_psd.vtex_c"], name);
  assert.deepEqual([got.get("h/bull_sm_psd.vtex_c"), got.get("h/bull_sm_psd_19f8ca40.vtex_c")], ["Small (PSD)", "Small (PSD) 2"]);
});
