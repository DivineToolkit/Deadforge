import test from "node:test";
import assert from "node:assert/strict";
import { modelHero, sameNames, storeGroup, storeLabel } from "../src/lib/imageCatalog.ts";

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
