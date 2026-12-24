import { test } from "node:test";
import assert from "node:assert/strict";
import { Color, CustomBlending, Mesh, MeshBasicMaterial, MeshStandardMaterial, OneFactor, Scene, ShaderLib, SRGBColorSpace, Texture } from "three";
import { characterShader } from "../src/components/characterShader.ts";

function fixture(getDependency, ints = { F_USE_NPR_LIGHTING: 1 }, vectors = {}, floats = {}, own = {}, more = {}, Kind = MeshStandardMaterial) {
  const mat = new Kind({ map: new Texture(), ...own });
  mat.userData.source2 = { ints, vectors, floats, ...more, textures: { g_tNprOutlineMask: 0, g_tTintMaskRimLightMask: 1, g_tNprTransmissiveColor: 2 } };
  const scene = new Scene();
  scene.add(new Mesh(undefined, [mat, mat]), new Mesh(undefined, mat));
  const parser = { json: { textures: [{}, {}, {}] }, getDependency };
  let draws = 0;
  const effect = characterShader({ scene, parser }, () => draws++);
  return { mat, effect, draws: () => draws };
}

test("shared material loads once, tolerates missing maps and restores its hooks", async () => {
  const mask = new Texture();
  let calls = 0, disposals = 0;
  mask.addEventListener("dispose", () => disposals++);
  const { mat, effect } = fixture(async (_, index) => {
    calls++;
    if (index === 2) throw Error("missing");
    return index ? mat.map : mask;
  });
  mat.map.addEventListener("dispose", () => assert.fail("disposed a standard map"));
  const { onBeforeCompile, customProgramCacheKey } = mat;
  assert.equal(calls, 0);
  await effect.set(true);
  const shader = { ...ShaderLib.standard, uniforms: {} };
  mat.onBeforeCompile(shader);
  assert.match(shader.fragmentShader, /texture2D\(dfRimMap, dfUv\).g/);
  assert.doesNotMatch(shader.fragmentShader, /texture2D\(dfShadowMap/);
  assert.equal(shader.uniforms.dfInkMap.value, mask);
  await effect.set(false);
  assert.equal(mat.onBeforeCompile, onBeforeCompile);
  assert.equal(mat.customProgramCacheKey, customProgramCacheKey);
  await effect.set(true);
  assert.equal(calls, 3);
  effect.dispose();
  assert.equal(disposals, 1);
});

test("disabling while masks load leaves the original material intact", async () => {
  const { mat, effect } = fixture(async () => null);
  const original = mat.onBeforeCompile;
  await Promise.all([effect.set(true), effect.set(false)]);
  assert.equal(mat.onBeforeCompile, original);
  effect.dispose();
});

test("model replacement releases late masks without redrawing the old model", async () => {
  const tex = new Texture();
  let released = 0;
  tex.addEventListener("dispose", () => released++);
  const { effect, draws } = fixture(async () => tex);
  const loading = effect.set(true);
  effect.dispose();
  await loading;
  assert.equal(released, 1);
  assert.equal(draws(), 0);
});

async function compiled(ints, vectors, floats, own) {
  const { mat, effect } = fixture(async () => null, ints, vectors, floats, own);
  const original = mat.onBeforeCompile;
  await effect.set(true);
  const shader = { ...ShaderLib.standard, uniforms: {} };
  mat.onBeforeCompile(shader);
  return { touched: mat.onBeforeCompile !== original, shader, mat, effect };
}

test("a material without character lighting is left as it is", async () => {
  assert.equal((await compiled({})).touched, false);
  assert.equal((await compiled({ F_SOLID_COLOR_OUTLINE: 1 })).touched, false);
});

test("an outline is off when the material says so", async () => {
  const { shader } = await compiled({ F_USE_NPR_LIGHTING: 1, F_DISABLE_NPR_OUTLINE: 1 }, { TextureNprOutlineMask1: [0.9] });
  assert.equal(shader.uniforms.dfOutline.value, 0);
  assert.equal(shader.uniforms.dfInkMap.value, false);
});

test("only a solid outline takes the material's tint, read as sRGB", async () => {
  const tint = { g_vSolidOutlineTint1: [0.5, 0.25, 1] };
  const solid = await compiled({ F_USE_NPR_LIGHTING: 1, F_SOLID_COLOR_OUTLINE: 1 }, tint);
  assert.deepEqual(solid.shader.uniforms.dfTint.value, new Color().setRGB(0.5, 0.25, 1, SRGBColorSpace));
  assert.match(solid.shader.fragmentShader, /mix\(outgoingLight, dfTint, dfEdge\)/);
  const own = await compiled({ F_USE_NPR_LIGHTING: 1 }, tint);
  assert.doesNotMatch(own.shader.fragmentShader, /dfTint, dfEdge/);
  assert.match(own.shader.fragmentShader, /mix\(diffuseColor\.rgb, vec3\(0\.012, 0\.012, 0\.039\), 0\.75 \* dfEdge\)/);
  const off = await compiled({ F_USE_NPR_LIGHTING: 1, F_SOLID_COLOR_OUTLINE: 0 }, tint);
  assert.equal(off.shader.fragmentShader, own.shader.fragmentShader);
  const unset = await compiled({ F_USE_NPR_LIGHTING: 1, F_SOLID_COLOR_OUTLINE: 1 });
  assert.equal(unset.shader.uniforms.dfTint.value.r, new Color().setRGB(0.1, 0.1, 0.1, SRGBColorSpace).r);
});

test("a glow takes its tint towards the edges, with or without character lighting", async () => {
  const vectors = { g_vSelfIllumFresnelMaskTint1: [0, 0.5, 1], g_vSelfIllumFresnelMaskRange1: [0.25, 0.75] };
  for (const ints of [{}, { F_USE_NPR_LIGHTING: 1 }]) {
    const { shader, mat, effect } = await compiled(ints, vectors, { g_flSelfIllumFresnelMaskExponent1: 2 }, { emissiveMap: new Texture() });
    assert.deepEqual(shader.uniforms.dfGlowTint.value.toArray(), [0, 0.5, 1]);
    assert.deepEqual(shader.uniforms.dfGlowCurve.value.toArray(), [2, 0.25, 2]);
    const at = text => shader.fragmentShader.indexOf(text);
    assert.ok(at("#include <emissivemap_fragment>") < at("totalEmissiveRadiance *= dfTurn"));
    // The character lighting starts from the turned colour.
    if (ints.F_USE_NPR_LIGHTING) assert.ok(at("diffuseColor.rgb *= dfTurn") < at("vec3 dfBase"));
    const key = mat.customProgramCacheKey();
    await effect.set(false);
    assert.notEqual(mat.customProgramCacheKey(), key);
  }
  assert.equal((await compiled({}, vectors)).touched, false);
});

test("opacity follows the angle of view, with or without character lighting", async () => {
  for (const [power, want] of [[-2, [-1, 1, 2]], [0.5, [1, 0, 0.5]]]) {
    for (const ints of [{}, { F_USE_NPR_LIGHTING: 1 }]) {
      const { shader } = await compiled(ints, {}, { g_flAlphaAnglePower1: power });
      assert.deepEqual(shader.uniforms.dfThin.value.toArray(), want);
      assert.match(shader.fragmentShader, /diffuseColor\.a \*= pow\(max\(dfThin\.x \* abs\(normal\.z\) \+ dfThin\.y, 0\.001\), dfThin\.z\)/);
    }
  }
  assert.equal((await compiled({}, {}, { g_flAlphaAnglePower1: 0 })).touched, false);
});

test("an additive material adds its light whatever the switch says", () => {
  for (const Kind of [MeshStandardMaterial, MeshBasicMaterial]) {
    const { mat } = fixture(async () => null, {}, {}, {}, { color: new Color(0.5, 0.5, 0.5) }, { additive: true, gain: 3 }, Kind);
    assert.deepEqual([mat.blending, mat.blendDst, mat.blendDstAlpha, mat.depthWrite, mat.transparent], [CustomBlending, OneFactor, OneFactor, false, true]);
    assert.equal(mat.color.r, 1.5);
  }
});
