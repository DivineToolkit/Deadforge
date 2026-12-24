import { Color, CustomBlending, Mesh, MeshBasicMaterial, MeshStandardMaterial, OneFactor, SrcAlphaFactor, SRGBColorSpace, Texture, Vector3, ZeroFactor } from "three";
import type { GLTF } from "three/examples/jsm/loaders/GLTFLoader.js";

type SourceMaterial = {
  ints?: Record<string, number>;
  floats?: Record<string, number>;
  vectors?: Record<string, number[]>;
  textures?: Record<string, number>;
  additive?: boolean;
  gain?: number;
};

const slots = ["g_tNprOutlineMask", "g_tTintMaskRimLightMask", "g_tNprTransmissiveColor"] as const;
type Maps = Partial<Record<typeof slots[number], Texture>>;

// What a glTF material has no place for, whatever the shader switch says.
function complete(mat: MeshStandardMaterial | MeshBasicMaterial, { additive, gain }: SourceMaterial) {
  if (gain != null) mat.color.multiplyScalar(gain);
  if (!additive) return;
  // The page behind the canvas stays as it is: only the light goes on top.
  Object.assign(mat, {
    blending: CustomBlending, blendSrc: SrcAlphaFactor, blendDst: OneFactor,
    blendSrcAlpha: ZeroFactor, blendDstAlpha: OneFactor, transparent: true, depthWrite: false,
  });
}

// The game's glow takes a tint towards the edges. Exact where the glow's mask is 0 or 1.
function fresnel(mat: MeshStandardMaterial, params: SourceMaterial) {
  const tint = params.vectors?.g_vSelfIllumFresnelMaskTint1;
  if (!tint || !mat.emissiveMap) return;
  const [lo, hi] = params.vectors?.g_vSelfIllumFresnelMaskRange1 ?? [0, 1];
  return {
    uniforms: {
      dfGlowTint: { value: new Color(tint[0], tint[1], tint[2]) },
      dfGlowCurve: { value: new Vector3(params.floats?.g_flSelfIllumFresnelMaskExponent1 ?? 5, lo, 1 / (hi - lo || 1e-6)) },
    },
    head: "uniform vec3 dfGlowTint, dfGlowCurve;\n",
    body: `
      float dfFront = pow(max(dot(normal, normalize(vViewPosition)), 1e-6), dfGlowCurve.x);
      vec3 dfTurn = mix(dfGlowTint, vec3(1.0), clamp((dfFront - dfGlowCurve.y) * dfGlowCurve.z, 0.0, 1.0));
      dfTurn = mix(vec3(1.0), dfTurn, texture2D(emissiveMap, vEmissiveMapUv).a);
      diffuseColor.rgb *= dfTurn;
      totalEmissiveRadiance *= dfTurn;
    `,
  };
}

// Opacity by the angle between the surface and the camera's direction: a power below 0 thins out what faces it.
function thin(params: SourceMaterial) {
  const power = params.floats?.g_flAlphaAnglePower1;
  if (!power) return;
  return {
    uniforms: { dfThin: { value: new Vector3(power < 0 ? -1 : 1, power < 0 ? 1 : 0, Math.abs(power)) } },
    head: "uniform vec3 dfThin;\n",
    body: `
      diffuseColor.a *= pow(max(dfThin.x * abs(normal.z) + dfThin.y, 0.001), dfThin.z);
      #ifdef USE_ALPHATEST
        if (diffuseColor.a < alphaTest) discard;
      #endif
    `,
  };
}

// What the game does by the angle of view, on any material.
function turn(mat: MeshStandardMaterial, params: SourceMaterial) {
  const parts = [fresnel(mat, params), thin(params)].filter(p => !!p);
  if (!parts.length) return;
  const { onBeforeCompile, customProgramCacheKey } = mat;
  const key = customProgramCacheKey.call(mat);
  mat.customProgramCacheKey = () => key + "|" + parts.map(p => p.head).join("");
  mat.onBeforeCompile = (shader, renderer) => {
    onBeforeCompile.call(mat, shader, renderer);
    Object.assign(shader.uniforms, ...parts.map(p => p.uniforms));
    shader.fragmentShader = parts.map(p => p.head).join("") + shader.fragmentShader.replace(
      "#include <emissivemap_fragment>", "#include <emissivemap_fragment>\n" + parts.map(p => p.body).join(""));
  };
}

// Keep the glTF material's normal maps, skinning, alpha test, AO, metallic response
// and emission. The packed tint/rim map stores the rim mask in green.
function shade(mat: MeshStandardMaterial, params: SourceMaterial, maps: Maps) {
  const vectors = params.vectors ?? {};
  // The game keeps a flag as 1 or leaves it out.
  const solid = !!params.ints?.F_SOLID_COLOR_OUTLINE;
  const [r, g, b] = vectors.g_vSolidOutlineTint1 ?? [0.1, 0.1, 0.1];
  const outline = params.ints?.F_DISABLE_NPR_OUTLINE ? 0 : vectors.TextureNprOutlineMask1?.[0] ?? 0.85;
  const rim = vectors.TextureRimLightMask1?.[0] ?? 0.15;
  const inkMap = outline > 0 && maps.g_tNprOutlineMask;
  const rimMap = maps.g_tTintMaskRimLightMask;
  const shadowMap = maps.g_tNprTransmissiveColor;
  mat.customProgramCacheKey = () => 'deadlock-v2-' + [solid, outline > 0, inkMap, rimMap, shadowMap].map(v => Number(!!v)).join("");
  mat.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, {
      dfTint: { value: new Color().setRGB(r, g, b, SRGBColorSpace) },
      dfOutline: { value: outline }, dfRim: { value: rim },
      dfInkMap: { value: inkMap }, dfRimMap: { value: rimMap }, dfShadowMap: { value: shadowMap },
    });
    shader.vertexShader = 'varying vec2 dfUv;\n' + shader.vertexShader.replace(
      '#include <uv_vertex>', '#include <uv_vertex>\n dfUv = uv;');
    shader.fragmentShader = `
      varying vec2 dfUv;
      uniform vec3 dfTint;
      uniform float dfOutline, dfRim;
      uniform sampler2D dfInkMap, dfRimMap, dfShadowMap;
    ` + shader.fragmentShader.replace('#include <lights_physical_fragment>', `
      float dfFacing = 1.0 - abs(dot(normal, normalize(vViewPosition)));
      float dfInk = ${inkMap ? "texture2D(dfInkMap, dfUv).r" : "dfOutline"};
      float dfEdge = clamp((dfFacing - 0.9) * 10.0, 0.0, 1.0) * dfInk;
      float dfLight = ${rimMap ? "texture2D(dfRimMap, dfUv).g" : "dfRim"};
      // Approximate: the renderer sets the ink's colour; this one is fitted to pictures of the game.
      vec3 dfBase = ${solid ? "diffuseColor.rgb" : "mix(diffuseColor.rgb, vec3(0.012, 0.012, 0.039), 0.75 * dfEdge)"};
      vec3 dfPigment = ${shadowMap ? "sRGBTransferEOTF(texture2D(dfShadowMap, dfUv)).rgb" : "vec3(0.32, 0.30, 0.36)"};
      // White diffuse illumination in view space, independent of the surface albedo.
      float dfLux = 0.06;
      #if NUM_DIR_LIGHTS > 0
        for (int j = 0; j < NUM_DIR_LIGHTS; ++j) {
          dfLux += max(0.0, dot(normal, directionalLights[j].direction)) *
            dot(directionalLights[j].color, vec3(0.2126, 0.7152, 0.0722)) * RECIPROCAL_PI;
        }
      #endif
      float dfShade = 0.72 * (1.0 - smoothstep(0.06, 0.38, dfLux));
      diffuseColor.rgb = dfBase * mix(vec3(1.0), dfPigment, dfShade);
      totalEmissiveRadiance += dfBase * dfLight * dfFacing;
      #include <lights_physical_fragment>
    `);
    // A solid outline takes no light.
    if (solid) shader.fragmentShader = shader.fragmentShader.replace('#include <opaque_fragment>', `
      outgoingLight = mix(outgoingLight, dfTint, dfEdge);
      #include <opaque_fragment>
    `);
  };
}

// A controller belongs to one parsed scene. Resolve non-PBR maps only on demand.
// Reuse materials so toggling never replaces skeleton bindings or restarts playback.
export function characterShader(gltf: GLTF, invalidate: () => void) {
  const materials = new Map<MeshStandardMaterial, {
    compile: MeshStandardMaterial["onBeforeCompile"]; key: MeshStandardMaterial["customProgramCacheKey"];
    params: SourceMaterial; maps: Maps;
  }>();
  const standard = new Set<Texture>();
  const extra = new Set<Texture>();
  const seen = new Set<MeshStandardMaterial | MeshBasicMaterial>();
  gltf.scene.traverse(obj => {
    if (!(obj instanceof Mesh)) return;
    for (const mat of Array.isArray(obj.material) ? obj.material : [obj.material]) {
      if (!(mat instanceof MeshStandardMaterial || mat instanceof MeshBasicMaterial) || seen.has(mat)) continue;
      seen.add(mat);
      const params: SourceMaterial = mat.userData.source2 ?? {};
      complete(mat, params);
      if (!(mat instanceof MeshStandardMaterial)) continue;
      for (const value of Object.values(mat)) if (value instanceof Texture) standard.add(value);
      if (!params.ints?.F_USE_NPR_LIGHTING && !fresnel(mat, params) && !thin(params)) continue;
      materials.set(mat, { compile: mat.onBeforeCompile, key: mat.customProgramCacheKey, params, maps: {} });
    }
  });
  let active = false;
  let disposed = false;
  let ready: Promise<void> | undefined;
  async function load() {
    const pending = new Map<number, Array<{ maps: Maps; slot: typeof slots[number] }>>();
    for (const { params, maps } of materials.values()) {
      for (const slot of slots) {
        const index = params.textures?.[slot];
        if (index == null || !gltf.parser.json.textures?.[index]) continue;
        if (!pending.has(index)) pending.set(index, []);
        pending.get(index)!.push({ maps, slot });
      }
    }
    await Promise.all(Array.from(pending, async ([index, targets]) => {
      const tex = await gltf.parser.getDependency("texture", index).catch(() => null);
      if (!tex) return;
      if (!standard.has(tex) && !extra.has(tex)) {
        extra.add(tex);
        if (disposed) tex.dispose();
      }
      if (disposed) return;
      for (const { maps, slot } of targets) maps[slot] = tex;
    }));
  }
  return {
    async set(on: boolean) {
      if (disposed || active === on) return;
      active = on;
      if (on) await (ready ??= load());
      if (disposed || on !== active) return;
      for (const [mat, data] of materials) {
        if (on) {
          if (data.params.ints?.F_USE_NPR_LIGHTING) shade(mat, data.params, data.maps);
          turn(mat, data.params);
        } else {
          mat.onBeforeCompile = data.compile;
          mat.customProgramCacheKey = data.key;
        }
        mat.needsUpdate = true;
      }
      invalidate();
    },
    dispose() {
      disposed = true;
      extra.forEach(tex => tex.dispose());
      materials.clear();
    },
  };
}
