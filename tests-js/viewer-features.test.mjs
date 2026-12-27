import { test } from "node:test";
import assert from "node:assert/strict";
import { byGame, notFollowed, overTime } from "../src/viewer/features.ts";

test("the viewer says which features of a material it does not follow", () => {
  assert.match(notFollowed("pbr.vfx", "F_DISABLE_Z_PREPASS", []), /^not followed here/);
  for (const f of ["F_SECONDARY_UV", "F_DETAIL", "F_ADVANCED_TRANSLUCENCY"]) {
    assert.equal(notFollowed("pbr.vfx", f, [], ["g_tDetail"]), undefined);
    assert.match(notFollowed("generic.vfx", f, []), /^not followed here/);
  }
  assert.match(notFollowed("pbr.vfx", "F_DO_NOT_CAST_SHADOWS", []), /no shadows/);
  assert.match(notFollowed("environment_blend.vfx", "F_UV_OVERLAY", []), /^not followed here/);
  for (const f of ["F_SELF_ILLUM", "F_USE_NPR_LIGHTING", "F_GLASS"]) assert.equal(notFollowed("pbr.vfx", f, []), undefined);
});

test("details without a texture are said to show nothing", () => {
  assert.match(notFollowed("pbr.vfx", "F_DETAIL", [], ["g_tColor"]), /names no texture of details/);
});

test("the values that only the running game sets are named", () => {
  assert.deepEqual(byGame({ g_vTranslucentTexcoordOffset0_1: ["$OFFSETX", "$OFFSETY"] }),
    ["g_vTranslucentTexcoordOffset0_1: set by the running game ($OFFSETX, $OFFSETY), here the stored value counts"]);
  assert.deepEqual(byGame(undefined), []);
  assert.deepEqual(overTime({ g_vSelfIllumTint1: false, g_flSelfIllumScale1: true }), [
    "g_vSelfIllumTint1: changes over time in the game, here the stored value counts",
    "g_flSelfIllumScale1: changes over time in the game, here its average counts",
  ]);
});

test("details and opacity are said to be half followed where the game places them", () => {
  const says = (f, ...names) => notFollowed("pbr.vfx", f, [], ["g_tDetail"], Object.fromEntries(names.map(n => [n, ["$X"]])));
  assert.match(says("F_DETAIL", "g_flDetailTexCoordRotation1", "g_vColorTint1"), /^not all followed here: the running game sets g_flDetailTexCoordRotation1, here/);
  assert.match(says("F_ADVANCED_TRANSLUCENCY", "g_vTranslucentTexcoordOffset0_1"), /g_vTranslucentTexcoordOffset0_1/);
  assert.equal(says("F_DETAIL", "g_vColorTint1"), undefined);
  assert.equal(says("F_ADVANCED_TRANSLUCENCY", "g_flDetailBlendFactor1"), undefined);
});

test("a solid outline is said to be unsettled only where there is one", () => {
  const says = (...on) => notFollowed("pbr.vfx", "F_SOLID_COLOR_OUTLINE", ["F_SOLID_COLOR_OUTLINE", ...on]);
  const npr = "F_USE_NPR_LIGHTING";
  assert.match(says(npr), /^its outline darkens .* unsettled until seen in the game$/);
  assert.equal(says(), "it has no outline");
  for (const f of ["F_DISABLE_NPR_OUTLINE", "F_TRANSLUCENT", "F_UNLIT", "F_CLOAK", "F_GLASS"]) assert.equal(says(npr, f), "it has no outline", f);
});

test("a name the game's shader does not know is not called missing", () => {
  const nothing = "does nothing, the game's shader does not know it";
  assert.equal(notFollowed("pbr.vfx", "F_FRESNEL_GLOW", []), nothing);
  assert.equal(notFollowed("PBR.vfx", "F_SPECULAR", []), nothing);
  assert.equal(notFollowed("projected_decals.vfx", "F_COLOR_MAP", []), nothing);
  // Of other shaders it is not known.
  assert.equal(notFollowed("hero.vfx", "F_SPECULAR", []), undefined);
});
