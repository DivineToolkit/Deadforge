import { test } from "node:test";
import assert from "node:assert/strict";
import { BackSide, BoxGeometry, Color, CustomBlending, CustomToneMapping, DirectionalLight, Mesh, MeshBasicMaterial, MeshPhysicalMaterial, MeshStandardMaterial, NotEqualStencilFunc, OneFactor, PerspectiveCamera, Scene, ShaderChunk, ShaderLib, SrcColorFactor, SRGBColorSpace, Texture, ZeroFactor } from "three";
import { characterShader } from "../src/components/characterShader.ts";
import { cover, cuts, depth, DEPTH_LAYER, gameLight, GLASS_LAYER, LIGHT, screen } from "../src/components/gameLight.ts";

function fixture(getDependency, ints = { F_USE_NPR_LIGHTING: 1 }, vectors = {}, more = {}, own = {}, Kind = MeshStandardMaterial) {
  const mat = new Kind({ map: new Texture(), ...own });
  mat.userData.source2 = { ints, vectors, ...more, textures: { g_tNprOutlineMask: 0, g_tTintMaskRimLightMask: 1, g_tNprTransmissiveColor: 2 } };
  const scene = new Scene();
  scene.add(new Mesh(undefined, [mat, mat]), new Mesh(undefined, mat));
  const parser = { json: { textures: [{}, {}, {}, {}, {}] }, getDependency };
  let draws = 0;
  const effect = characterShader({ scene, parser }, () => draws++);
  return { mat, effect, scene, draws: () => draws };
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
  await effect.set(false);
  assert.equal(mat.onBeforeCompile, onBeforeCompile);
  assert.equal(mat.customProgramCacheKey, customProgramCacheKey);
  await effect.set(true);
  assert.equal(calls, 3);
  effect.dispose();
  assert.equal(disposals, 1);
});

test("a fully rough material that says so has no shine", async () => {
  const shine = async ints => (await compiled({ F_USE_NPR_LIGHTING: 1, ...ints }, {}, {})).shader.fragmentShader.replace(/\s+/g, " ");
  const matte = await shine({ F_NO_SPECULAR_AT_FULL_ROUGHNESS: 1 });
  // As the game: none at 1, all of it from 254 / 255 down.
  assert.ok(matte.includes("* material.diffuseColor; reflectedLight.directSpecular *= dfShine; reflectedLight.indirectSpecular *= dfShine;"));
  assert.ok(matte.includes("float dfShine = clamp(255.0 - 255.0 * roughnessFactor, 0.0, 1.0); material.diffuseColor = diffuseColor.rgb * (1.0 - metalnessFactor * dfShine);"));
  assert.ok(!(await shine({})).includes("dfShine"));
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
  assert.equal((await compiled({ F_DISABLE_NPR_OUTLINE: 1 })).touched, false);
});

const inks = scene => scene.children.flatMap(o => o.children).map(o => o.material).flat();

async function outlined(ints, vectors, own, mask = null) {
  const { mat, effect, scene } = fixture(async (_, index) => (index ? null : mask), { F_USE_NPR_LIGHTING: 1, ...ints }, vectors, {}, own);
  await effect.set(true);
  const [ink] = inks(scene);
  const shader = ink && { ...ShaderLib.standard, uniforms: {} };
  ink?.onBeforeCompile(shader);
  return { mat, effect, scene, ink, shader };
}

test("an outline is a second model around the first, gone with the shader", async () => {
  const { effect, scene, ink, mat } = await outlined();
  assert.equal(ink.side, BackSide);
  assert.equal(inks(scene).length, 3);
  assert.equal(scene.children[0].children[0].geometry, scene.children[0].geometry);
  // A picture put in place of the first shows in the outline too.
  mat.map = new Texture();
  ink.onBeforeRender();
  assert.equal(ink.map, mat.map);
  await effect.set(false);
  assert.equal(inks(scene).length, 0);
});

test("no outline without character lighting, for what is see-through, or when the material says so", async () => {
  assert.equal((await outlined({ F_USE_NPR_LIGHTING: 0 })).ink, undefined);
  assert.equal((await outlined({ F_DISABLE_NPR_OUTLINE: 1 })).ink, undefined);
  assert.equal((await outlined({}, {}, { transparent: true })).ink, undefined);
});

test("an outline is as thick as in the game: 0.1 or the material's own, by its mask", async () => {
  const thick = async (...a) => (await outlined(...a)).shader.uniforms.dfThick.value;
  assert.equal(await thick({}, {}, {}, new Texture()), 0.1);
  assert.equal(await thick({}, { TextureNprOutlineMask1: [0.5] }), 0.05);
  assert.equal(await thick({}, { g_flOverrideNprOutlineThickness1: [0.3] }, {}, new Texture()), 0.3);
  assert.match((await outlined({}, {}, {}, new Texture())).shader.vertexShader, /dfThick \* texture2D\(dfMask, uv\)\.r/);
});

test("an outline is a quarter of the material's colour and the game's ink", async () => {
  const { shader, scene } = await outlined();
  assert.ok(scene.children.every(o => o.children[0].renderOrder === 0));
  assert.deepEqual(shader.uniforms.dfInk.value, new Color().setRGB(10 / 255, 1 / 255, 1 / 255, SRGBColorSpace));
  assert.match(shader.fragmentShader, /mix\(diffuseColor\.rgb, dfInk, 191\.0 \/ 255\.0\)/);
});

test("a solid outline multiplies the picture by its tint, once and after all that is opaque", async () => {
  const vectors = { g_vSolidOutlineTint1: [0.5, 0.25, 1], g_fSolidOutlineVertexColorTint1: [0.75] };
  const { ink, scene, mat } = await outlined({ F_SOLID_COLOR_OUTLINE: 1 }, vectors, {}, new Texture());
  const shader = { ...ShaderLib.basic, uniforms: {} };
  ink.onBeforeCompile(shader);
  assert.deepEqual(shader.uniforms.dfTint.value, new Color().setRGB(0.5, 0.25, 1, SRGBColorSpace));
  assert.deepEqual([shader.uniforms.dfPaint.value, shader.uniforms.dfThick.value], [0.75, 0.1]);
  assert.match(shader.fragmentShader, /gl_FragColor = vec4\(mix\(vec3\(1\.0\), dfShade\.rgb, dfShade\.a\), 1\.0\)/);
  // The painted colour thins the line out as well.
  assert.match(shader.fragmentShader, /vec4 dfShade = vec4\(dfTint, texture2D\(dfMask, dfUv\)\.r\);\s+dfShade \*= mix\(vec4\(1\.0\), dfPainted, dfPaint\);/);
  assert.match(shader.vertexShader, /attribute vec4 color_1;[^]*dfPainted = color_1;/);
  const plain = { ...ShaderLib.basic, uniforms: {} };
  (await outlined({ F_SOLID_COLOR_OUTLINE: 1 })).ink.onBeforeCompile(plain);
  assert.doesNotMatch(plain.vertexShader + plain.fragmentShader, /dfPainted|color_1/);
  assert.match(shader.vertexShader, /normalize\(dfWay\) \* dfThick \* texture2D\(dfMask, dfUv\)\.r/);
  assert.deepEqual([ink.side, ink.transparent, ink.depthWrite, ink.toneMapped], [BackSide, false, false, false]);
  assert.deepEqual([ink.blending, ink.blendSrc, ink.blendDst], [CustomBlending, ZeroFactor, SrcColorFactor]);
  assert.deepEqual([ink.stencilWrite, ink.stencilFunc, ink.stencilRef], [true, NotEqualStencilFunc, 16]);
  assert.ok(scene.children.every(o => o.children[0].renderOrder === 1));
  mat.alphaTest = 0.25;
  ink.onBeforeRender();
  assert.equal(ink.alphaTest, 0.25);
});

test("what the game can cloak has no outline", async () => {
  assert.equal((await outlined({ F_CLOAK: 1 })).ink, undefined);
});

test("glass reflects as much as its material says", async () => {
  const of = async vectors => (await compiled({ F_USE_NPR_LIGHTING: 1 }, vectors, {}, { transmission: 0.9 }, MeshPhysicalMaterial)).shader;
  assert.equal((await of({ g_flGlassReflectance1: [0.5] })).uniforms.dfReflects.value, 0.5);
  const plain = await of({});
  assert.equal(plain.uniforms.dfReflects.value, 0.04);
  assert.match(plain.fragmentShader, /material\.specularColor = mix\(vec3\(dfReflects\), dfBase, metalnessFactor\)/);
});

test("glass colours what lies behind it and gets its own way back", async () => {
  const { shader, mat, effect } = await compiled({ F_USE_NPR_LIGHTING: 1 }, {}, {}, { transmission: 0.9 }, MeshPhysicalMaterial);
  assert.doesNotMatch(shader.fragmentShader, /#include <transmission_fragment>/);
  // What is brighter than white lets no more through than white.
  assert.match(shader.fragmentShader, /dfThrough = \(1\.0 - metalnessFactor\) \* min\(pow\(max\(dfBase, vec3\(0\.01\)\), .*\), vec3\(1\.0\)\);/);
  assert.match(shader.fragmentShader, /mix\(totalDiffuse, dfBehind \* dfThrough, dfGlass\)/);
  assert.equal(mat.transmission, 0.9);
  assert.equal(mat.transmission, 0.9);
  await effect.set(false);
  const plain = { ...ShaderLib.standard, uniforms: {} };
  mat.onBeforeCompile(plain);
  assert.match(plain.fragmentShader, /transmissionAlpha = 1\.0 - dfOpenTo/);
  assert.doesNotMatch(shader.fragmentShader, /dfOpenTo/);
});

test("glass that is no character's lets the page through where it is empty", async () => {
  const mask = new Texture();
  const { mat, effect, scene } = fixture(async () => mask, {}, { "seen through": [0, 0.001, 0.001, 0.5] }, {}, { transmission: 0.9 }, MeshPhysicalMaterial);
  mat.userData.source2.textures.g_tGlass = 3;
  const text = () => {
    const shader = { ...ShaderLib.standard, uniforms: {} };
    mat.onBeforeCompile(shader);
    return shader;
  };
  const off = text(), key = mat.customProgramCacheKey();
  assert.match(off.fragmentShader, /transmissionAlpha = 1\.0 - dfOpenTo/);
  assert.doesNotMatch(off.fragmentShader, /#include <transmission_fragment>|dfAll|texture2D\(dfGlassMap/);
  assert.deepEqual(off.uniforms.dfSeen.value.toArray(), [0, 0.001, 0.001, 0.5]);
  await effect.set(true);
  assert.match(text().fragmentShader, /float dfGlass = texture2D\(dfGlassMap, dfUv\)\.r/);
  assert.equal(text().uniforms.dfGlassMap.value, mask);
  assert.notEqual(mat.customProgramCacheKey(), key);
  assert.ok(scene.children.some(o => o.layers.isEnabled(GLASS_LAYER)));
});

test("what is not glass stays solid with the switch off too", async () => {
  for (const ints of [{}, { F_USE_NPR_LIGHTING: 1 }]) {
    const mask = new Texture(), asked = [];
    const { mat, effect, draws } = fixture(async (_, index) => (asked.push(index), mask), ints, {}, {}, { transmission: 0.9 }, MeshPhysicalMaterial);
    mat.userData.source2.textures.g_tGlass = 3;
    const masked = () => {
      const shader = { ...ShaderLib.standard, uniforms: {} };
      mat.onBeforeCompile(shader);
      return /float dfGlass = texture2D\(dfGlassMap/.test(shader.fragmentShader) && shader.uniforms.dfGlassMap.value === mask;
    };
    const { version } = mat;
    // The page draws a small picture as soon as this is done.
    await effect.set(false);
    assert.ok(masked());
    assert.ok(mat.version > version);
    assert.deepEqual([asked, draws()], [[3], 1]);
    await effect.set(true);
    assert.ok(masked());
    await effect.set(false);
    assert.ok(masked());
    let gone = 0;
    mask.addEventListener("dispose", () => gone++);
    effect.dispose();
    assert.equal(gone, 1);
  }
});

test("a mask that comes while the switch changes is kept", async () => {
  const mask = new Texture();
  const { mat, effect } = fixture(async () => mask, {}, {}, {}, { transmission: 0.9 }, MeshPhysicalMaterial);
  mat.userData.source2.textures.g_tGlass = 3;
  await Promise.all([effect.set(true), effect.set(false)]);
  assert.equal(mat.customProgramCacheKey(), "deadlock-glass-1");
  effect.dispose();
});

test("reflections are as bright as the light around a character", async () => {
  const { shader } = await compiled({ F_USE_NPR_LIGHTING: 1 }, {}, {});
  assert.match(shader.fragmentShader, /vec3 dfBlurred = iblIrradiance \* RECIPROCAL_PI;/);
  assert.match(shader.fragmentShader, /indirectSpecular \*= dfAll \/ max\(dot\(dfBlurred, .*\), 1e-4\)/);
});

test("the place around is reflected once it is there", async () => {
  const { shader } = await compiled({ F_USE_NPR_LIGHTING: 1 }, {}, {});
  const at = text => shader.fragmentShader.indexOf(text);
  assert.ok(at("#include <envmap_physical_pars_fragment>") < at("#define getIBLRadiance dfRadiance") && at("#define getIBLRadiance dfRadiance") < at("#include <lights_fragment_maps>"));
  const { scene, picture } = measuring();
  const seen = [];
  picture(() => seen.push(shader.uniforms.dfPlaced.value));
  scene.userData.place = new Texture();
  picture(() => seen.push(shader.uniforms.dfPlaced.value, shader.uniforms.dfPlace.value));
  assert.deepEqual(seen, [0, 1, scene.userData.place]);
});

test("glass bends and blurs as its material says", async () => {
  const seen = async vectors => (await compiled({ F_USE_NPR_LIGHTING: 1 }, vectors, {}, { transmission: 0.9 }, MeshPhysicalMaterial)).shader.uniforms.dfSeen.value.toArray();
  assert.deepEqual(await seen({ "seen through": [0.1, 0.007, 0.01, 0.25] }), [0.1, 0.007, 0.01, 0.25]);
  assert.deepEqual(await seen({}), [0, 0, 0, 0]);
});

test("glass has no outline", async () => {
  const { effect, scene } = fixture(async () => null, { F_USE_NPR_LIGHTING: 1 }, {}, {}, { transmission: 0.9 }, MeshPhysicalMaterial);
  await effect.set(true);
  assert.deepEqual(inks(scene), []);
  effect.dispose();
});

test("glass shows only what glass covers, else the place itself", async () => {
  const { shader } = await compiled({ F_USE_NPR_LIGHTING: 1 }, {}, {}, { transmission: 0.9 }, MeshPhysicalMaterial);
  const text = shader.fragmentShader;
  assert.equal(shader.uniforms.dfCover, cover.dfCover);
  // Nine places that count when covered, and the one that is not bent.
  assert.equal(text.split("texture2D(dfCover, dfSpot).r < 1.0").length, 10);
  assert.equal(text.split("textureLod(transmissionSamplerMap").length, 11);
  assert.match(text, /dfHits > 0\.0 \? dfSum \/ dfHits : textureLod\(transmissionSamplerMap, gl_FragCoord\.xy \/ dfScreen, 0\.0\)/);
  // Two walls tint twice in play.
  assert.doesNotMatch(text, /#ifdef FLIP_SIDED\s[^#]*discard/);
});

test("only shown glass is measured as glass", async () => {
  const layered = async (own, Kind) => {
    const { effect, scene } = fixture(async () => null, { F_USE_NPR_LIGHTING: 1 }, {}, {}, own, Kind);
    const on = () => scene.children.some(o => o.layers.isEnabled(GLASS_LAYER));
    await effect.set(true);
    const shown = on();
    await effect.set(false);
    return [shown, on()];
  };
  assert.deepEqual(await layered({ transmission: 0.9 }, MeshPhysicalMaterial), [true, false]);
  assert.deepEqual(await layered({}), [false, false]);
});

test("a character takes light in two tones and a rim where it ends", async () => {
  const { shader } = await compiled({ F_USE_NPR_LIGHTING: 1 }, { TextureRimLightMask1: [0.5] }, {});
  assert.match(shader.fragmentShader, /#define RE_Direct dfDirect/);
  assert.equal(shader.uniforms.dfRim.value, 0.5);
  assert.equal(shader.uniforms.dfDepth, depth.dfDepth);
  assert.equal(shader.uniforms.dfLens, depth.dfLens);
  // Three has put the binding into skinMatrix by then.
  assert.match(shader.vertexShader, /dfUnit = length\(\(modelViewMatrix \* skinMatrix \*/);
});

test("the rim light and a glow that turns with the view name their own values", async () => {
  const fresnel = { tint: [0, 0.5, 1], range: [0.25, 0.75], power: 2 };
  const { shader } = await compiled({ F_USE_NPR_LIGHTING: 1 }, {}, { glow: { ...glow, fresnel } });
  assert.equal(shader.fragmentShader.match(/float dfFront\b/g).length, 1);
});

test("only a shown character is measured, not what is see-through", async () => {
  const layered = async own => {
    const { effect, scene } = fixture(async () => null, { F_USE_NPR_LIGHTING: 1 }, {}, {}, own);
    const on = () => scene.children.some(o => o.layers.isEnabled(DEPTH_LAYER));
    await effect.set(true);
    const shown = on();
    await effect.set(false);
    return [shown, on()];
  };
  assert.deepEqual(await layered({}), [true, false]);
  assert.deepEqual(await layered({ transparent: true }), [false, false]);
});

test("an outline glows as what it goes round, in its own colour", async () => {
  const { effect, scene } = fixture(async () => new Texture(), { F_USE_NPR_LIGHTING: 1 }, {}, { glow: { mask: 0, tint: [1, 0.5, 0], albedo: 0.25, scale: 2 } });
  await effect.set(true);
  const shader = { ...ShaderLib.standard, uniforms: {} };
  inks(scene)[0].onBeforeCompile(shader);
  assert.equal(shader.uniforms.dfGlowScale.value, 2);
  const at = text => shader.fragmentShader.indexOf(text);
  assert.ok(at("dfInk, 191.0") > 0 && at("dfInk, 191.0") < at("vec3 dfHeat"));
  effect.dispose();
});

test("the page shows light through the game's curve", () => {
  const scene = new Scene().add(new DirectionalLight(0xffffff, 2));
  const renderer = {};
  gameLight(renderer, scene);
  assert.equal(renderer.toneMapping, CustomToneMapping);
  assert.equal(scene.children[0].intensity, 2 * LIGHT);
  assert.match(ShaderChunk.tonemapping_pars_fragment, /toneMappingExposure \* 5\.22209 \* color/);
});

// Stands in for the renderer: `draw` sees what the measuring pass sees.
function measuring(draw = () => {}, size = [8, 4]) {
  const scene = new Scene().add(new DirectionalLight(), new Mesh(new BoxGeometry(), new MeshStandardMaterial()));
  const camera = new PerspectiveCamera();
  const renderer = {
    getDrawingBufferSize: v => v.set(...size), getRenderTarget: () => null, setRenderTarget() {},
    render() {
      scene.onBeforeRender(renderer, scene, camera);
      draw(scene, camera);
      scene.onAfterRender(renderer, scene, camera);
    },
  };
  gameLight(renderer, scene);
  return { scene, camera, mesh: scene.children[1], picture(during = () => {}) {
    scene.onBeforeRender(renderer, scene, camera);
    during();
    scene.onAfterRender(renderer, scene, camera);
  } };
}

test("a scene without a measured character has no depth left over from another", () => {
  const { mesh, picture } = measuring();
  mesh.layers.enable(DEPTH_LAYER);
  picture(() => assert.ok(depth.dfDepth.value.isDepthTexture));
  assert.equal(depth.dfDepth.value, null, "nothing is kept between pictures");
  mesh.layers.disable(DEPTH_LAYER);
  picture(() => assert.equal(depth.dfDepth.value, null));
});

test("where glass is gets measured apart from the figure", () => {
  const used = [];
  const { mesh, picture } = measuring(scene => used.push(scene.children[1].material));
  const [glass, cloth] = [new MeshPhysicalMaterial({ transmission: 0.9 }), new MeshStandardMaterial()];
  const own = mesh.material = [glass, cloth];
  picture(() => assert.equal(cover.dfCover.value, null));
  mesh.layers.enable(DEPTH_LAYER);
  mesh.layers.enable(GLASS_LAYER);
  picture(() => assert.ok(cover.dfCover.value.isDepthTexture && cover.dfCover.value !== depth.dfDepth.value));
  assert.deepEqual(used.map(all => all.map(m => m.visible)), [[true, true], [true, false]]);
  assert.equal(mesh.material, own);
  assert.equal(cover.dfCover.value, null, "nothing is kept between pictures");
});

test("the measuring picture has the lights of the shown one", () => {
  let lit;
  const { mesh, picture } = measuring((scene, camera) => { lit = scene.children.filter(o => o.isLight && o.layers.test(camera.layers)).length; });
  picture();
  assert.equal(lit, undefined, "lights alone are not measured");
  mesh.layers.enable(DEPTH_LAYER);
  picture();
  assert.equal(lit, 1);
});

test("the picture that glass shows stops growing on a large screen", () => {
  const shown = (...size) => {
    const { camera, picture } = measuring(undefined, size);
    picture();
    assert.deepEqual(screen.dfScreen.value.toArray(), size);
    return [camera.viewport.z, camera.viewport.w];
  };
  assert.deepEqual(shown(1400, 1000), [1400, 1000]);
  assert.deepEqual(shown(2800, 2000), [1400, 1000]);
});

test("hair is measured as it is cut out, and gets its own material back", () => {
  let used;
  const { mesh, picture } = measuring(scene => { used = scene.children[1].material; });
  mesh.layers.enable(DEPTH_LAYER);
  const whole = new MeshStandardMaterial({ map: new Texture() });
  const hair = new MeshStandardMaterial({ map: new Texture(), alphaTest: 0.5 });
  const own = mesh.material = [whole, hair];
  picture();
  assert.deepEqual(used.map(m => [m.map, m.alphaTest, m.colorWrite]), [[null, 0, false], [hair.map, 0.5, false]]);
  assert.equal(mesh.material, own);
  const [, cut] = used;
  hair.alphaTest = 0.25;
  picture();
  assert.equal(used[1], cut);
  assert.equal(cut.alphaTest, 0.25);
  let gone = 0;
  cut.addEventListener("dispose", () => gone++);
  hair.dispose();
  assert.equal(gone, 1);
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

test("a glow, an outline and an opacity lie by the second set of coordinates where the material says so", async () => {
  const of = async second => (await compiled({}, {}, { second, glow, veil: { mode: 0 } })).shader;
  const both = await of(["glow", "opacity"]);
  assert.match(both.vertexShader, /#if !defined\(USE_UV1\) && !defined\(DF_UV1\)\n#define DF_UV1\nattribute vec2 uv1;/);
  assert.match(both.vertexShader, /dfGlowUv = \(dfGlowAt \* vec3\(uv1, 1\.0\)\)\.xy;/);
  assert.match(both.vertexShader, /dfAlphaUv = \(dfAlphaAt \* vec3\(uv1, 1\.0\)\)\.xy;\s+dfVeilUv = \(dfVeilAt \* vec3\(uv, 1\.0\)\)\.xy;/);
  assert.match(both.fragmentShader, /#include <map_fragment>\s+diffuseColor\.a = opacity \* \(texture2D\(map, dfAlphaUv\)\.a\);/);
  const none = await of(undefined);
  assert.match(none.vertexShader, /dfGlowUv = \(dfGlowAt \* vec3\(uv, 1\.0\)\)\.xy;/);
  assert.doesNotMatch(none.vertexShader + none.fragmentShader, /attribute vec2 uv1|vec3\(uv1/);
  for (const [ints, base, want] of [[{}, ShaderLib.standard, /texture2D\(dfMask, uv1\)\.r/], [{ F_SOLID_COLOR_OUTLINE: 1 }, ShaderLib.basic, /dfUv = uv1;/]]) {
    const { effect, scene } = fixture(async () => new Texture(), { F_USE_NPR_LIGHTING: 1, ...ints }, {}, { second: ["outline"] });
    await effect.set(true);
    const shader = { ...base, uniforms: {} };
    inks(scene)[0].onBeforeCompile(shader);
    assert.match(shader.vertexShader, want);
    assert.match(shader.vertexShader, /attribute vec2 uv1;/);
    effect.dispose();
  }
});

test("details lie over the colour before the glow, which takes the colour without them", async () => {
  const detail = { map: 3, mask: 4, mode: 0, much: 0.5, tint: [1, 0.5, 0], flow: { speed: [1, 0] } };
  const of = async (more, own, Kind) => (await compiled({}, {}, more, own, Kind)).shader;
  for (const Kind of [MeshStandardMaterial, MeshBasicMaterial]) {
    const ways = [/diffuseColor\.rgb \+= dfFine \* dfFineBy;/, /dfHot = dfFine \* dfFineBy;/, /diffuseColor\.rgb \*= 1\.0 \+ dfFineBy \* \(2\.0 \* dfFine - 1\.0\);/];
    for (const [mode, way] of ways.entries()) {
      const { fragmentShader } = await of({ detail: { ...detail, mode }, glow }, {}, Kind);
      ways.forEach(w => (w === way ? assert.match : assert.doesNotMatch)(fragmentShader, w));
      assert.match(fragmentShader, /dfPlain = diffuseColor\.rgb[^]*mix\(vec3\(1\.0\), dfPlain, dfGlowShare\) \+ dfHot/);
      assert.match(fragmentShader, /texture2D\(dfDetailMask, vMapUv\)\.r/);
    }
  }
  assert.match((await of({ detail }, { map: null })).vertexShader, /dfPlainUv = uv;/);
  assert.match((await of({ detail, second: ["detail"] })).vertexShader, /dfDetailUv = \(dfDetailAt \* vec3\(uv1, 1\.0\)\)\.xy;/);
  // Without its texture nothing is laid on.
  assert.doesNotMatch((await of({ detail: { ...detail, map: 0 }, glow })).fragmentShader, /dfFine|dfPlain|dfHot/);
  const { effect, shader } = await compiled({}, {}, { detail });
  assert.equal(effect.tick(0.25), true);
  assert.equal(shader.uniforms.dfDetailAt.value.elements[6], 0.25);
  assert.equal(shader.uniforms.dfDetailMuch.value, 0.5);
});

test("two textures of opacity scroll apart from the colour and mix as the material says", async () => {
  const of = async (veil, own) => (await compiled({}, {}, { veil }, { transparent: true, ...own })).shader.fragmentShader;
  const [a, b] = ["texture2D\\(map, dfAlphaUv\\)\\.a", "texture2D\\(dfVeil, dfVeilUv\\)\\.r"];
  assert.match(await of({ map: 3, mode: 0 }), new RegExp(`diffuseColor\\.a = opacity \\* \\(${a} \\* ${b}\\);`));
  assert.match(await of({ map: 3, mode: 1 }), new RegExp(`clamp\\(${a} \\+ ${b}, 0\\.0, 1\\.0\\)`));
  assert.match(await of({ map: 3, mode: 2 }), new RegExp(`clamp\\(${a} - ${b}, 0\\.0, 1\\.0\\)`));
  assert.match(await of({ map: 3, mode: 0 }, { map: null }), /opacity \* \(1\.0 \* texture2D\(dfVeil/);
  const { effect, shader } = await compiled({}, {}, { veil: { map: 3, mode: 0, first: { speed: [0, 0.5] } } });
  assert.equal(effect.tick(0.5), true);
  assert.equal(shader.uniforms.dfAlphaAt.value.elements[7], 0.25);
  assert.equal(shader.uniforms.dfVeilAt.value.elements[7], 0);
});

test("an outline is cut out by the same two textures", async () => {
  for (const [ints, base] of [[{}, ShaderLib.standard], [{ F_SOLID_COLOR_OUTLINE: 1 }, ShaderLib.basic]]) {
    const { effect, scene } = fixture(async () => new Texture(), { F_USE_NPR_LIGHTING: 1, ...ints }, {}, { veil: { map: 3, mode: 0, first: { speed: [0, 0.5] } } }, { alphaTest: 0.5 });
    await effect.set(true);
    const shader = { ...base, uniforms: {} };
    inks(scene)[0].onBeforeCompile(shader);
    assert.match(shader.fragmentShader, /texture2D\(dfVeil, dfVeilUv\)\.r/);
    effect.tick(0.5);
    assert.equal(shader.uniforms.dfAlphaAt.value.elements[7], 0.25);
    effect.dispose();
  }
});

test("what is cut out by more than the colour's alpha is measured by the same", async () => {
  const veil = { map: 3, mode: 0, first: { speed: [0, 0.5] } };
  const { mat, effect } = await compiled({ F_USE_NPR_LIGHTING: 1 }, {}, { veil, thin: 2 }, { alphaTest: 0.5, normalMap: new Texture() });
  const cut = cuts.get(mat);
  const shader = { ...ShaderLib.standard, uniforms: {} };
  cut.onBeforeCompile(shader);
  assert.deepEqual([cut.colorWrite, cut.normalMap], [false, mat.normalMap]);
  assert.match(shader.fragmentShader, /texture2D\(dfVeil, dfVeilUv\)\.r[^]*if \(diffuseColor\.a < alphaTest\) discard;/);
  effect.tick(0.5);
  assert.deepEqual([shader.uniforms.dfAlphaAt.value.elements[7], shader.uniforms.dfThin.value.z], [0.25, 2]);
  let gone = 0;
  cut.addEventListener("dispose", () => gone++);
  await effect.set(false);
  assert.deepEqual([cuts.has(mat), gone], [false, 1]);
  // The colour's alpha alone needs none of its own, and neither does what is not cut out.
  for (const [more, own] of [[{ over: { map: 3, scale: 1 } }, { alphaTest: 0.5 }], [{ veil }, {}]]) assert.equal(cuts.has((await compiled({}, {}, more, own)).mat), false);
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
    // Thinned out before the curve.
    assert.ok("DF_ADDS" in mat.defines && mat.blendSrc === OneFactor);
    assert.match(ShaderChunk.tonemapping_fragment, /^#ifdef DF_ADDS\n  gl_FragColor.rgb \*= gl_FragColor.a;/);
    assert.deepEqual([mat.blending, mat.blendDst, mat.blendDstAlpha, mat.depthWrite, mat.transparent], [CustomBlending, OneFactor, OneFactor, false, true]);
    assert.equal(mat.color.r, 1.5);
  }
});

test("what is seen through writes depth when its material hides, whatever the switch says", () => {
  const writes = (more, transparent = true) => fixture(async () => null, {}, {}, more, { transparent, depthWrite: !transparent }).mat.depthWrite;
  assert.deepEqual([{ hides: true }, { hides: true, additive: true }, {}, { additive: true }].map(m => writes(m)), [true, true, false, false]);
  assert.equal(writes({}, false), true);
});

test("what writes its depth first is drawn unseen just before, with its own material", () => {
  const { scene, mat } = fixture(async () => null, {}, {}, { hides: true, "depth first": true }, { transparent: true, depthWrite: false });
  const orders = scene.children.map(m => [m.renderOrder, m.children.map(c => c.renderOrder)]);
  assert.deepEqual(orders, [[1, [0.5]], [2, [1.5]]]);
  const first = scene.children[1].children[0];
  assert.equal(first.material, mat);
  first.onBeforeRender(null, null, null, null, mat);
  assert.deepEqual([mat.colorWrite, mat.depthWrite], [false, true]);
  first.onAfterRender(null, null, null, null, mat);
  assert.deepEqual([mat.colorWrite, mat.depthWrite], [true, true]);
  assert.ok(fixture(async () => null, {}, {}, { hides: true }, { transparent: true }).scene.children.every(m => !m.children.length));
});
