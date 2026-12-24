import test from "node:test";
import assert from "node:assert/strict";
import { clipFolder, graphGroups, graphLabel, homeFolder, screenOf } from "../src/lib/animNames.ts";

test("graphs are named in plain words", () => {
  for (const [name, label] of [
    ["hero_ui", "Menus & hero select"],
    ["hero_aim (wip)", "Aiming (unfinished version)"],
    ["hero_aim (out_of_combat)", "Aiming (out of combat)"],
    ["hero_aim (ooc)", "Aiming (out of combat)"],
    ["hero_aim (wip_out_of_combat)", "Aiming (unfinished version, out of combat)"],
    ["hero_jump_inair (invis)", "hero jump inair (while invisible)"],
    ["hero_aim (wip_hideout)", "Aiming (unfinished version, in the hideout)"],
    ["hero_aim (big_gun)", "Aiming (big gun)"],
  ]) assert.equal(graphLabel(name), label);
  assert.equal(screenOf("Hero_UI/Hero_Select/ui_hero_select"), "Hero Select");
});

test("a hero's graphs stand under plain headings", () => {
  const g = (name, roles, helper = false) => ({ name, roles, helper });
  const groups = graphGroups([
    g("knockdown_x", ["Knockdown"]), g("hero_jump_inair", ["InAir"]), g("upperbodyreplace", ["InAir", "Slide", "Turns"]), g("hero_jump_inair (invis)", ["InAir"]),
    g("abilityset", ["HasPath", "Slide", "Idle"]), g("hero_reload_default", ["Reload"]), g("reload_override", ["Reload"]), g("abilitymask", ["AbilityMask"]),
    g("hero_ui", ["Menu"]), g("something_new", ["Swim"]), g("hero_ui (bird_02)", [], true),
  ]);
  assert.deepEqual(groups.map((x) => [x.title, ...x.list.map((r) => r.label)]), [
    ["Menus", "Menus & hero select"],
    ["Standing", "Standing, walking & running, sliding"],
    ["Moving", "Jumping & in the air", "Jumping & in the air (while invisible)", "Upper body during moves"],
    ["Abilities & items", "Abilities"],
    ["Fighting", "Reloading: hero reload default", "Reloading: reload override"],
    ["Getting hit", "Knocked down"],
    ["Other", "something new"],
    ["Helpers", "Menus & hero select (bird 02)"],
  ]);
  assert.deepEqual(graphGroups([]), []);
});

test("clips kept in another character's folder are told apart from the hero's own", () => {
  const at = (hero, folder, n) => ({ clip: `models/heroes_staging/${hero}/${folder}/${n}.vnmclip` });
  const clips = [at("gen_man", "clips", "a"), at("kelvin_v2", "clip", "b"), at("kelvin_v2", "maya/clips", "c"), at("viscous", "clips", "d"), at("kelvin_v2", "clip", "e")];
  assert.equal(homeFolder(clips), "kelvin_v2");
  assert.deepEqual(clips.map((c) => clipFolder(c.clip)), ["gen_man", "kelvin_v2", "kelvin_v2", "viscous", "kelvin_v2"]);
  assert.equal(homeFolder([]), "");
});
