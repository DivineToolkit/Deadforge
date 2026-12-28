import { test } from "node:test";
import assert from "node:assert/strict";
import { byGame, overTime, setting, slotName, switchedOff, valueName } from "../src/viewer/features.ts";

const says = (feature, look, shader = "pbr.vfx") => setting(shader, feature, look).text;
const RAW = /[Ff]_[A-Z]|g_[a-z]|unsettled|texcoord/;

test("the viewer says which settings of a material it does not show", () => {
  assert.match(says("F_DISABLE_Z_PREPASS"), /Not shown here/);
  for (const f of ["F_SECONDARY_UV", "F_DETAIL", "F_ADVANCED_TRANSLUCENCY"]) {
    assert.match(says(f, { slots: ["g_tDetail"] }), /Shown here\.$/);
    assert.match(says(f, {}, "generic.vfx"), /Not shown here/);
  }
  assert.match(says("F_DO_NOT_CAST_SHADOWS"), /nothing casts a shadow/);
  for (const f of ["F_SELF_ILLUM", "F_USE_NPR_LIGHTING", "F_GLASS"]) assert.match(says(f), /Shown here\.$/);
  assert.match(says("F_GLASS"), /^Glass: What is behind it/);
  assert.match(says("F_GLASS", { on: ["F_USE_NPR_LIGHTING"] }), /plain light/);
  assert.match(says("F_LAYER_COUNT", {}, "environment_blend.vfx"), /first layer only/);
  assert.match(says("F_TRANSLUCENT", {}, "zipline.vfx"), /only roughly/);
});

test("no sentence holds a name of the game's files", () => {
  const lines = [
    ...["F_SOLID_COLOR_OUTLINE", "F_USE_STATUS_EFFECTS_PROXY", "F_NO_SPECULAR_AT_FULL_ROUGHNESS", "F_SPECULAR", "F_SOMETHING_NEW"].map((f) => setting("pbr.vfx", f, { on: ["F_USE_NPR_LIGHTING"] })),
    switchedOff("F_SELF_ILLUM", "the shader does not allow it with F_UNLIT"),
    ...byGame({ g_vTranslucentTexcoordOffset0_1: ["$OFFSETX"], g_vUnheardOfThing1: ["$X"] }), ...overTime({ g_flSelfIllumScale1: true }),
  ];
  for (const { text, raw } of lines) {
    assert.doesNotMatch(text, RAW);
    assert.doesNotMatch(text, /\$|olour/);
    assert.match(raw, /^[Fg]_/);
  }
});

test("what is only seen with the switch says so", () => {
  assert.match(says("F_USE_NPR_LIGHTING", { lit: false }), /Switch on “Deadlock shader”/);
  assert.match(says("F_TRANSLUCENT", { lit: false }), /Shown here\.$/);
});

test("details without a texture are said to show nothing", () => {
  assert.match(says("F_DETAIL", { slots: ["g_tColor"] }), /names no detail texture/);
});

test("the values that only the running game sets are named", () => {
  assert.deepEqual(byGame({ g_vTranslucentTexcoordOffset0_1: ["$OFFSETX", "$OFFSETY"] }), [{
    text: "Opacity texture position: the game changes this during a match. Here you see the value saved in the material.",
    raw: "g_vTranslucentTexcoordOffset0_1 $OFFSETX $OFFSETY",
  }]);
  assert.deepEqual(byGame(undefined), []);
  assert.deepEqual(overTime({ g_vSelfIllumTint1: false, g_flSelfIllumScale1: true }).map((l) => l.text), [
    "Glow color: this changes over time in the game. Here you see the value saved in the material.",
    "Glow strength: this changes over time in the game. Here you see its average.",
  ]);
});

test("details and opacity are said to be half followed where the game places them", () => {
  const with_ = (f, ...names) => says(f, { slots: ["g_tDetail"], values: Object.fromEntries(names.map((n) => [n, ["$X"]])) });
  assert.match(with_("F_DETAIL", "g_flDetailTexCoordRotation1", "g_vColorTint1"), /here it stays as saved/);
  assert.match(with_("F_ADVANCED_TRANSLUCENCY", "g_vTranslucentTexcoordOffset0_1"), /here it stays as saved/);
  assert.match(with_("F_DETAIL", "g_vColorTint1"), /Shown here/);
  assert.match(with_("F_ADVANCED_TRANSLUCENCY", "g_flDetailBlendFactor1"), /Shown here/);
});

test("the color of an outline is said to be unsure only where there is one", () => {
  const with_ = (...on) => says("F_SOLID_COLOR_OUTLINE", { on: ["F_SOLID_COLOR_OUTLINE", ...on] });
  const npr = "F_USE_NPR_LIGHTING";
  assert.match(with_(npr), /may differ a little from the game/);
  assert.match(with_(), /has no outline/);
  for (const f of ["F_DISABLE_NPR_OUTLINE", "F_TRANSLUCENT", "F_UNLIT", "F_CLOAK", "F_GLASS"]) assert.match(with_(npr, f), /has no outline/, f);
});

test("a name the game's shader does not know is said to do nothing", () => {
  for (const [shader, f] of [["pbr.vfx", "F_FRESNEL_GLOW"], ["PBR.vfx", "F_SPECULAR"], ["pbr.vfx", "F_CLEAR_COAT"], ["projected_decals.vfx", "F_COLOR_MAP"]]) {
    assert.match(says(f, {}, shader), /this does nothing/);
  }
  // Of other shaders it is not known.
  assert.match(says("F_SPECULAR", {}, "hero.vfx"), /does not know this setting/);
});

test("a setting the game ignores says why", () => {
  assert.equal(switchedOff("F_SELF_ILLUM", "the shader does not allow it with F_UNLIT").text, "Glow: switched on, but the game ignores it: it does not work together with “No lighting”.");
  assert.equal(switchedOff("F_ADDITIVE_BLEND", "the shader allows it only with F_TRANSLUCENT").text, "Adds light: switched on, but the game ignores it: it works only together with “See-through”.");
});

test("textures and values have plain names", () => {
  assert.deepEqual(["g_tNormalRoughness", "g_tColor2", "g_tPortalCubeTexture"].map(slotName), ["Bumps and roughness", "Color, layer 2", "Portal cube texture"]);
  assert.deepEqual(["g_flAlphaTestReference1", "g_vDetailTexCoordOffset1", "g_tColor"].map(valueName), ["Where holes are cut", "Detail texture position", "Texture “Color”"]);
});
