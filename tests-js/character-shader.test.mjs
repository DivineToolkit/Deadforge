import { test } from "node:test";
import assert from "node:assert/strict";
import { Mesh, MeshStandardMaterial, Scene, ShaderLib, Texture } from "three";
import { characterShader } from "../src/components/characterShader.ts";

function fixture(getDependency) {
  const mat = new MeshStandardMaterial({ map: new Texture() });
  mat.userData.source2 = { textures: { g_tNprOutlineMask: 0, g_tTintMaskRimLightMask: 1, g_tNprTransmissiveColor: 2 } };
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
