import test from "node:test";
import assert from "node:assert/strict";
import { graphLabel, screenOf } from "../src/lib/animNames.ts";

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
