import { test } from "node:test";
import assert from "node:assert/strict";
import { Color, CustomBlending, Mesh, MeshBasicMaterial, MeshStandardMaterial, OneFactor, Scene, ShaderLib, SRGBColorSpace, Texture } from "three";
import { characterShader } from "../src/components/characterShader.ts";

function fixture(getDependency, ints = { F_USE_NPR_LIGHTING: 1 }, vectors = {}, more = {}, own = {}, Kind = MeshStandardMaterial) {
  const mat = new Kind({ map: new Texture(), ...own });
  mat.userData.source2 = { ints, vectors, ...more, textures: { g_tNprOutlineMask: 0, g_tTintMaskRimLightMask: 1, g_tNprTransmissiveColor: 2 } };
  const scene = new Scene();
  scene.add(new Mesh(undefined, [mat, mat]), new Mesh(undefined, mat));
  const parser = { json: { textures: [{}, {}, {}, {}, {}] }, getDependency };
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
  assert.match(shader.fragmentShader, /texture2D\(dfRimMap, vMapUv\).g/);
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

async function compiled(ints, vectors, more, own, Kind = MeshStandardMaterial) {
  const { mat, effect } = fixture(async (_, index) => (index > 2 ? new Texture() : null), ints, vectors, more, own, Kind);
  const original = mat.onBeforeCompile;
  await effect.set(true);
  const shader = { ...(Kind === MeshBasicMaterial ? ShaderLib.basic : ShaderLib.standard), uniforms: {} };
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

const glow = { mask: 3, tint: [1, 0.5, 0], albedo: 0.25, scale: 2 };

test("a glow is mixed on the page, with or without character lighting", async () => {
  const fresnel = { tint: [0, 0.5, 1], range: [0.25, 0.75], power: 2 };
  for (const ints of [{}, { F_USE_NPR_LIGHTING: 1 }]) {
    const { shader, mat, effect } = await compiled(ints, {}, { glow: { ...glow, fresnel } });
    const value = name => shader.uniforms[name].value;
    assert.deepEqual([value("dfGlowTint").toArray(), value("dfGlowShare"), value("dfGlowScale")], [[1, 0.5, 0], 0.25, 2]);
    assert.deepEqual([value("dfTurnTint").toArray(), value("dfTurnCurve").toArray()], [[0, 0.5, 1], [2, 0.25, 2]]);
    assert.ok(value("dfGlowMask").isTexture);
    const at = text => shader.fragmentShader.indexOf(text);
    assert.ok(at("#include <emissivemap_fragment>") < at("totalEmissiveRadiance = diffuseColor.rgb"));
    // The character lighting starts from the mixed colour.
    if (ints.F_USE_NPR_LIGHTING) assert.ok(at("mix(diffuseColor.rgb, dfHeat") < at("vec3 dfBase"));
    const key = mat.customProgramCacheKey();
    await effect.set(false);
    assert.notEqual(mat.customProgramCacheKey(), key);
  }
});

test("colours above 1 come before the painted vertices", async () => {
  const { shader } = await compiled({}, {}, { over: { map: 3, scale: 2 } });
  assert.deepEqual([shader.uniforms.dfOverScale.value, shader.uniforms.dfOver.value.colorSpace], [2, SRGBColorSpace]);
  // The colour's own factor counts for both parts.
  assert.ok(shader.fragmentShader.includes("diffuseColor.rgb += diffuse * texture2D(dfOver, vMapUv).rgb * dfOverScale;"));
  const at = text => shader.fragmentShader.indexOf(text);
  assert.ok(at("#include <map_fragment>") < at("texture2D(dfOver, vMapUv)") && at("texture2D(dfOver, vMapUv)") < at("#include <color_fragment>"));
});

test("a scrolling glow asks for frames only while it is shown", async () => {
  const { shader, effect } = await compiled({}, {}, { glow: { ...glow, flow: { speed: [0.5, 0] }, scale: ["time", 3, "*"] } });
  assert.equal(effect.tick(1.5), true);
  assert.equal(shader.uniforms.dfGlowAt.value.elements[6], 0.75);
  assert.equal(shader.uniforms.dfGlowScale.value, 4.5);
  await effect.set(false);
  assert.equal(effect.tick(2), false);
  const still = await compiled({}, {}, { glow });
  assert.equal(still.effect.tick(1), false);
});

test("textures move on copies, and the shown colour comes back", async () => {
  const [map, normalMap, rough] = [new Texture(), new Texture(), new Texture()];
  const flow = { color: { speed: [0.25, 0] }, normal: { shift: [0, 0.5] } };
  const { mat, effect } = await compiled({}, {}, { flow, glow: { ...glow, color: 4 } }, { map, normalMap, roughnessMap: rough, metalnessMap: rough });
  effect.tick(1);
  const at = tex => [tex.matrix.elements[6], tex.matrix.elements[7]];
  assert.deepEqual([at(mat.map), at(mat.metalnessMap), at(mat.normalMap), at(mat.roughnessMap)], [[0.25, 0], [0.25, 0], [0, 0.5], [0, 0.5]]);
  assert.equal(mat.map.colorSpace, SRGBColorSpace);
  const freed = [];
  for (const slot of ["map", "metalnessMap", "normalMap", "roughnessMap"]) mat[slot].addEventListener("dispose", () => freed.push(slot));
  for (const tex of [map, normalMap, rough]) tex.addEventListener("dispose", () => assert.fail("freed the model's own texture"));
  await effect.set(false);
  assert.deepEqual(freed.sort(), ["map", "metalnessMap", "normalMap", "roughnessMap"]);
  assert.ok(mat.map === map && mat.normalMap === normalMap && mat.roughnessMap === rough && mat.metalnessMap === rough);
});

test("opacity follows the angle of view, with or without character lighting", async () => {
  for (const [power, want] of [[-2, [-1, 1, 2]], [0.5, [1, 0, 0.5]]]) {
    for (const ints of [{}, { F_USE_NPR_LIGHTING: 1 }]) {
      const { shader } = await compiled(ints, {}, { thin: power });
      assert.deepEqual(shader.uniforms.dfThin.value.toArray(), want);
      assert.match(shader.fragmentShader, /diffuseColor\.a \*= pow\(max\(dfThin\.x \* abs\(normal\.z\) \+ dfThin\.y, 0\.001\), dfThin\.z\)/);
    }
  }
});

test("opacity and cut-off follow the material's formulas and come back", async () => {
  const { mat, effect } = await compiled({}, {}, { opacity: ["time", 0.5, "*"], cutoff: ["time", 0, "*"] }, { opacity: 0.8, alphaTest: 0.3 });
  effect.tick(1);
  assert.equal(mat.opacity, 0.5);
  // Never quite 0, which would change the program.
  assert.equal(mat.alphaTest, 1e-4);
  await effect.set(false);
  assert.deepEqual([mat.opacity, mat.alphaTest], [0.8, 0.3]);
});

test("an unlit material gets the angle of view and mixes its glow without adding light", async () => {
  const { shader } = await compiled({ F_USE_NPR_LIGHTING: 1 }, {}, { thin: -1, glow }, {}, MeshBasicMaterial);
  assert.match(shader.vertexShader, /dfFace = transformedNormal/);
  assert.match(shader.fragmentShader, /abs\(dfNormal\.z\)/);
  assert.match(shader.fragmentShader, /mix\(diffuseColor\.rgb, dfHeat/);
  assert.doesNotMatch(shader.fragmentShader, /totalEmissiveRadiance|dfBase/);
});

test("an additive material adds its light whatever the switch says", () => {
  for (const Kind of [MeshStandardMaterial, MeshBasicMaterial]) {
    const { mat } = fixture(async () => null, {}, {}, { additive: true, gain: 3 }, { color: new Color(0.5, 0.5, 0.5) }, Kind);
    assert.deepEqual([mat.blending, mat.blendDst, mat.blendDstAlpha, mat.depthWrite, mat.transparent], [CustomBlending, OneFactor, OneFactor, false, true]);
    assert.equal(mat.color.r, 1.5);
  }
});
