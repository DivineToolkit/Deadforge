import { test } from "node:test";
import assert from "node:assert/strict";
import { notFollowed } from "../src/viewer/features.ts";

test("the viewer says which features of a material it does not follow", () => {
  assert.match(notFollowed("pbr.vfx", "F_DISABLE_Z_PREPASS"), /^not followed here/);
  assert.match(notFollowed("pbr.vfx", "F_DO_NOT_CAST_SHADOWS"), /no shadows/);
  assert.match(notFollowed("environment_blend.vfx", "F_UV_OVERLAY"), /^not followed here/);
  for (const f of ["F_SELF_ILLUM", "F_USE_NPR_LIGHTING", "F_GLASS"]) assert.equal(notFollowed("pbr.vfx", f), undefined);
});

test("a solid outline is drawn, and said to be unsettled", () => {
  assert.match(notFollowed("pbr.vfx", "F_SOLID_COLOR_OUTLINE"), /^its outline darkens .* unsettled until seen in the game$/);
});

test("a name the game's shader does not know is not called missing", () => {
  const nothing = "does nothing, the game's shader does not know it";
  assert.equal(notFollowed("pbr.vfx", "F_FRESNEL_GLOW"), nothing);
  assert.equal(notFollowed("PBR.vfx", "F_SPECULAR"), nothing);
  assert.equal(notFollowed("projected_decals.vfx", "F_COLOR_MAP"), nothing);
  // Of other shaders it is not known.
  assert.equal(notFollowed("hero.vfx", "F_SPECULAR"), undefined);
});
