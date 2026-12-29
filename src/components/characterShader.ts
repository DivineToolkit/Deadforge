import { BackSide, Color, CustomBlending, DoubleSide, Material, Matrix3, Mesh, MeshBasicMaterial, MeshStandardMaterial, NoColorSpace, NotEqualStencilFunc, OneFactor, OneMinusSrcAlphaFactor, ReplaceStencilOp, ShaderChunk, SkinnedMesh, SrcColorFactor, SRGBColorSpace, Texture, Vector3, Vector4, ZeroFactor } from "three";
import type { MeshPhysicalMaterial } from "three";
import type { GLTF } from "three/examples/jsm/loaders/GLTFLoader.js";
import { changes, moves, place, valueAt, type Code, type Flow } from "./materialMotion.ts";
import { around, cover, cuts, depth, DEPTH_LAYER, GLASS_LAYER, screen } from "./gameLight.ts";

type Glow = {
  /** The texture of its mask, and of the colour without the glow when the shown one has it mixed in. */
  mask: number;
  color?: number;
  flow?: Flow;
  tint: [number, number, number];
  /** How much of it takes the colour under it. */
  albedo: number;
  scale: Code;
  fresnel?: { tint: [number, number, number]; range: [number, number]; power: number };
};

type Detail = {
  map: number;
  /** The texture whose red says how much of it shows, lying as the colour does. */
  mask?: number;
  /** 0 adds to the colour, 1 to the glow's, 2 darkens and brightens. */
  mode: number;
  much: Code;
  /** Linear. */
  tint: [number, number, number];
  flow?: Flow;
};

/** The colour's alpha and a second texture, each lying in its own way. */
type Veil = {
  map?: number;
  /** 0 multiplies, 1 adds, 2 takes away. */
  mode: number;
  first?: Flow;
  second?: Flow;
};

type SourceMaterial = {
  ints?: Record<string, number>;
  vectors?: Record<string, number[]>;
  textures?: Record<string, number>;
  additive?: boolean;
  /** Seen through, and yet it hides what is drawn after it. */
  hides?: boolean;
  /** Only its nearest surface is seen. */
  "depth first"?: boolean;
  gain?: number;
  /** What the colour has above 1, which its own picture leaves out. */
  over?: { map: number; scale: number };
  glow?: Glow;
  detail?: Detail;
  veil?: Veil;
  /** The colour texture's, and that of the normals and the roughness. */
  flow?: { color?: Flow; normal?: Flow };
  /** The power of the angle of view that thins it out. */
  thin?: Code;
  opacity?: Code;
  cutoff?: Code;
  /** The uses that lie by the model's second set of coordinates. */
  second?: string[];
};

// Three hands on the second set only where one of its own textures lies by it.
const UV1 = "#if !defined(USE_UV1) && !defined(DF_UV1)\n#define DF_UV1\nattribute vec2 uv1;\n#endif\n";
const uvOf = ({ second }: SourceMaterial, use: string) => second?.includes(use) ? { head: UV1, uv: "uv1" } : { head: "", uv: "uv" };

const slots = ["g_tNprOutlineMask", "g_tTintMaskRimLightMask", "g_tNprTransmissiveColor", "g_tGlass"] as const;
const COLORS: (keyof Maps)[] = ["color", "over", "detail"], NUMBERS: (keyof Maps)[] = ["mask", "detailMask", "veil"];
type Maps = Partial<Record<typeof slots[number] | "mask" | "color" | "over" | "detail" | "detailMask" | "veil", Texture>>;

ShaderChunk.tonemapping_fragment = `#ifdef DF_ADDS
  gl_FragColor.rgb *= gl_FragColor.a;
#endif
${ShaderChunk.tonemapping_fragment}`;

// What a glTF material has no place for, whatever the shader switch says.
function complete(mat: Shaded, params: SourceMaterial) {
  const { additive, gain, hides } = params;
  // The game draws both sides at once, in the order of the file.
  if (hides) Object.assign(mat, { depthWrite: true, forceSinglePass: true });
  if (gain != null) mat.color.multiplyScalar(gain);
  if (isGlass(mat)) clear(mat, params);
  if (!additive) return;
  // The page behind the canvas stays as it is: only the light goes on top, thinned out before the curve and not after.
  Object.assign(mat, {
    defines: { ...mat.defines, DF_ADDS: "" },
    blending: CustomBlending, blendSrc: OneFactor, blendDst: OneFactor,
    blendSrcAlpha: ZeroFactor, blendDstAlpha: OneFactor, transparent: true, depthWrite: !!hides,
  });
}

type Shaded = MeshStandardMaterial | MeshBasicMaterial;
const isGlass = (mat: Material) => !!(mat as MeshPhysicalMaterial).transmission;
type Part = { uniforms: Record<string, { value: unknown }>; vertex?: [string, string]; head: string; color?: string; body: string; tick?(time: number): void };

// The words of the two kinds of material: an unlit one has no normal of its own.
const facing = (mat: Shaded) =>
  mat instanceof MeshStandardMaterial ? { normal: "normal", view: "normalize(vViewPosition)" } : { normal: "dfNormal", view: "normalize(dfView)" };

// A second texture over the colour. The glow takes the colour without it, and is what the second way adds to.
function details(mat: Shaded, params: SourceMaterial, detail: Detail, { detail: map, detailMask: mask }: Maps): Part {
  const { head, uv } = uvOf(params, "detail");
  const at = { value: new Matrix3() };
  const much = { value: 0 };
  const own = mask && !mat.map ? "varying vec2 dfPlainUv;\n" : "";
  const by = mask ? ` * texture2D(dfDetailMask, ${own ? "dfPlainUv" : "vMapUv"}).r` : "";
  return {
    uniforms: { dfDetailAt: at, dfDetailMuch: much, dfDetail: { value: map }, dfDetailMask: { value: mask }, dfDetailTint: { value: new Vector3(...detail.tint) } },
    vertex: [`${head}${own}uniform mat3 dfDetailAt;\nvarying vec2 dfDetailUv;\n`, `dfDetailUv = (dfDetailAt * vec3(${uv}, 1.0)).xy;${own && "\ndfPlainUv = uv;"}`],
    head: `
      ${own}varying vec2 dfDetailUv;
      uniform sampler2D dfDetail, dfDetailMask;
      uniform vec3 dfDetailTint;
      uniform float dfDetailMuch;
    `,
    body: `
      vec3 dfPlain = diffuseColor.rgb, dfHot = vec3(0.0);
      vec3 dfFine = texture2D(dfDetail, dfDetailUv).rgb * dfDetailTint;
      float dfFineBy = dfDetailMuch${by};
      ${["diffuseColor.rgb += dfFine * dfFineBy;", "dfHot = dfFine * dfFineBy;", "diffuseColor.rgb *= 1.0 + dfFineBy * (2.0 * dfFine - 1.0);"][detail.mode] ?? ""}
    `,
    tick(time) {
      place(detail.flow ?? {}, time, at.value);
      much.value = valueAt(detail.much, time);
    },
  };
}

// The game's glow: its own tint over the colour, by a mask that may scroll, and a tint towards the edges.
function glows(mat: Shaded, params: SourceMaterial, glow: Glow, mask: Texture, detailed = false): Part {
  const { head, uv } = uvOf(params, "glow");
  const at = { value: new Matrix3() };
  const scale = { value: 0 };
  const { normal, view } = facing(mat);
  const turn = glow.fresnel;
  const [lo, hi] = turn?.range ?? [0, 1];
  return {
    uniforms: {
      dfGlowAt: at, dfGlowScale: scale, dfGlowMask: { value: mask },
      dfGlowTint: { value: new Vector3(...glow.tint) }, dfGlowShare: { value: glow.albedo },
      ...(turn && { dfTurnTint: { value: new Vector3(...turn.tint) }, dfTurnCurve: { value: new Vector3(turn.power, lo, 1 / (hi - lo || 1e-6)) } }),
    },
    vertex: [head + "uniform mat3 dfGlowAt;\nvarying vec2 dfGlowUv;\n", `dfGlowUv = (dfGlowAt * vec3(${uv}, 1.0)).xy;`],
    head: `
      varying vec2 dfGlowUv;
      uniform sampler2D dfGlowMask;
      uniform vec3 dfGlowTint${turn ? ", dfTurnTint, dfTurnCurve" : ""};
      uniform float dfGlowScale, dfGlowShare;
    `,
    body: `
      float dfMask = texture2D(dfGlowMask, dfGlowUv).r;
      vec3 dfHeat = dfGlowTint * mix(vec3(1.0), ${detailed ? "dfPlain" : "diffuseColor.rgb"}, dfGlowShare)${detailed ? " + dfHot" : ""};
      ${turn ? `
      float dfFront = pow(max(dot(${normal}, ${view}), 1e-6), dfTurnCurve.x);
      vec3 dfTurn = mix(dfTurnTint, vec3(1.0), clamp((dfFront - dfTurnCurve.y) * dfTurnCurve.z, 0.0, 1.0));
      dfHeat *= dfTurn;
      diffuseColor.rgb *= mix(vec3(1.0), dfTurn, dfMask);` : ""}
      diffuseColor.rgb = mix(diffuseColor.rgb, dfHeat, min(dfGlowScale, 1.0) * dfMask);
      ${mat instanceof MeshStandardMaterial ? "totalEmissiveRadiance = diffuseColor.rgb * dfGlowScale * dfMask;" : ""}
    `,
    tick(time) {
      place(glow.flow ?? {}, time, at.value);
      scale.value = valueAt(glow.scale, time);
    },
  };
}

// A picture stops at 1, the game's colours do not.
const exceeds = (over: Texture, scale: number): Part => ({
  uniforms: { dfOver: { value: over }, dfOverScale: { value: scale } },
  head: "uniform sampler2D dfOver;\nuniform float dfOverScale;\n",
  color: "diffuseColor.rgb += diffuse * texture2D(dfOver, vMapUv).rgb * dfOverScale;",
  body: "",
});

// The colour's alpha lies and scrolls apart from the colour, and mixes with a second texture.
function veils(mat: Shaded, params: SourceMaterial, veil: Veil, second?: Texture): Part {
  const [one, two] = [uvOf(params, "opacity"), uvOf(params, "veil")];
  const at = { value: new Matrix3() }, at2 = { value: new Matrix3() };
  const a = mat.map ? "texture2D(map, dfAlphaUv).a" : "1.0";
  const b = "texture2D(dfVeil, dfVeilUv).r";
  const both = [`${a} * ${b}`, `clamp(${a} + ${b}, 0.0, 1.0)`, `clamp(${a} - ${b}, 0.0, 1.0)`][veil.mode] ?? a;
  return {
    uniforms: { dfAlphaAt: at, dfVeilAt: at2, dfVeil: { value: second } },
    vertex: [
      (one.head || two.head) + "uniform mat3 dfAlphaAt, dfVeilAt;\nvarying vec2 dfAlphaUv, dfVeilUv;\n",
      `dfAlphaUv = (dfAlphaAt * vec3(${one.uv}, 1.0)).xy;\ndfVeilUv = (dfVeilAt * vec3(${two.uv}, 1.0)).xy;`,
    ],
    head: "varying vec2 dfAlphaUv, dfVeilUv;\nuniform sampler2D dfVeil;\n",
    color: `diffuseColor.a = opacity * (${second ? both : a});`,
    body: "",
    tick(time) {
      place(veil.first ?? {}, time, at.value);
      place(veil.second ?? {}, time, at2.value);
    },
  };
}

// Opacity by the angle between the surface and the camera's direction: a power below 0 thins out what faces it.
function thins(mat: Shaded, power: Code): Part {
  const curve = { value: new Vector3() };
  return {
    uniforms: { dfThin: curve },
    head: "uniform vec3 dfThin;\n",
    body: `
      diffuseColor.a *= pow(max(dfThin.x * abs(${facing(mat).normal}.z) + dfThin.y, 0.001), dfThin.z);
      #ifdef USE_ALPHATEST
        if (diffuseColor.a < alphaTest) discard;
      #endif
    `,
    tick(time) {
      const p = valueAt(power, time);
      curve.value.set(p < 0 ? -1 : 1, p < 0 ? 1 : 0, Math.abs(p));
    },
  };
}

// Unlit materials hand on neither a normal nor the way to the camera.
const FACE = {
  vertex: "varying vec3 dfFace, dfView;\n",
  vertexBody: `#include <project_vertex>
    #if defined(USE_ENVMAP) || defined(USE_SKINNING)
      dfFace = transformedNormal;
    #else
      dfFace = normalMatrix * normal;
    #endif
    dfView = -mvPosition.xyz;`,
  head: "varying vec3 dfFace, dfView;\n",
  body: `
    vec3 dfNormal = normalize(dfFace);
    #ifdef DOUBLE_SIDED
      dfNormal *= gl_FrontFacing ? 1.0 : -1.0;
    #endif
  `,
};

// What the game does on any material, lit like a character or not.
function join(mat: Shaded, parts: Part[]) {
  if (!parts.length) return;
  const basic = !(mat instanceof MeshStandardMaterial);
  const { onBeforeCompile, customProgramCacheKey } = mat;
  const key = customProgramCacheKey.call(mat);
  const all = (pick: (p: Part) => string | undefined) => parts.map(p => pick(p) ?? "").join("\n");
  const own = all(p => p.vertex?.join("\n"));
  const head = (basic ? FACE.head : "") + all(p => p.head);
  const body = (basic ? FACE.body : "") + all(p => p.body);
  const color = all(p => p.color);
  mat.customProgramCacheKey = () => key + "|" + own + head + color + body;
  mat.onBeforeCompile = (shader, renderer) => {
    onBeforeCompile.call(mat, shader, renderer);
    Object.assign(shader.uniforms, ...parts.map(p => p.uniforms));
    let vertex = shader.vertexShader.replace("#include <uv_vertex>", "#include <uv_vertex>\n" + all(p => p.vertex?.[1]));
    if (basic) vertex = FACE.vertex + vertex.replace("#include <project_vertex>", FACE.vertexBody);
    shader.vertexShader = all(p => p.vertex?.[0]) + vertex;
    const after = basic ? "#include <specularmap_fragment>" : "#include <emissivemap_fragment>";
    shader.fragmentShader = head + shader.fragmentShader.replace(after, after + "\n" + body)
      .replace("#include <map_fragment>", "#include <map_fragment>\n" + color);
  };
}

// The numbers the game sets for every character.
const WRAP = 0.8, SHARPNESS = 0.9, PLAIN = 0.25, TOWARDS_CAMERA = 0.35;
const TARGETS = { up: 1, side: 0.5, down: 0.1 };
const RIM = { strength: 2, falloff: 0.7, wrap: 0.7, up: 0.2, step: 0.5, gap: 2.5, range: 0.5 };
/** The game's exposure is not known here: this makes its light as bright as in play. */
const AMBIENT = 1.1;
const num = (n: number) => n.toFixed(6);

// Light falls on a character in two tones with a short step between them.
const TONES = `
  vec3 dfLit = vec3(0.0);
  float dfStep(float x) {
    float y = ${num(0.5)} * pow(2.0 * min(x, 1.0 - x), ${num(1 / (1 - SHARPNESS))});
    return x > 0.5 ? 1.0 - y : y;
  }
  void dfDirect(const in IncidentLight light, const in vec3 position, const in vec3 face, const in vec3 view, const in vec3 coat, const in PhysicalMaterial material, inout ReflectedLight reflected) {
    vec3 before = reflected.directDiffuse;
    RE_Direct_Physical(light, position, face, view, coat, material, reflected);
    float straight = clamp(dot(face, light.direction), 0.0, 1.0);
    float tone = dfStep(clamp(2.0 * (straight + ${num(WRAP - 1)}) + 0.5, 0.0, 1.0));
    vec3 got = light.color * RECIPROCAL_PI * mix(${num(1 / (2 * WRAP))} * tone, straight, ${num(PLAIN)});
    dfLit += got;
    reflected.directDiffuse = before + got * material.diffuseColor;
  }
  // The light all around, by what faces the main one: its brightness is set, only its hue is the place's own.
  vec3 dfAround(vec3 face, vec3 hue, float open, vec3 through) {
    #if NUM_DIR_LIGHTS > 0
      vec3 main = normalize(mix(directionalLights[0].direction, vec3(0.0, 0.0, 1.0), ${num(TOWARDS_CAMERA)}));
    #else
      vec3 main = vec3(0.0, 0.0, 1.0);
    #endif
    float x = clamp((dot(main, face) + 1.0) * open - 0.5, 0.0, 1.0);
    float up = dfStep(x) - 0.5;
    float side = 1.0 - abs(up);
    float level = (${num(TARGETS.side)} * side * side + (up > 0.0 ? ${num(TARGETS.up)} : ${num(TARGETS.down)}) * up * up) / (side * side + up * up);
    hue /= max(dot(hue, vec3(0.2125, 0.7154, 0.0721)), 1e-6);
    return ${num(AMBIENT)} * hue * (level + through * ${num(TARGETS.up)} * (0.5 - 0.5 * up));
  }
`;

// After three's own shares of light: the shine stays, the rest is the game's.
const lights = (matte: boolean, through: string) => `
  float dfOpen = 1.0;
  #ifdef USE_AOMAP
    dfOpen = texture2D(aoMap, vAoMapUv).r;
  #endif
  vec3 dfAll = dfAround(normal, irradiance + iblIrradiance, dfOpen, ${through});
  vec3 dfDim = ((2.0404 * dfBase - 0.3324) * dfOpen - (4.7951 * dfBase - 0.6417)) * dfOpen + (2.7552 * dfBase + 0.6903);
  reflectedLight.indirectDiffuse = dfAll * mix(vec3(1.0), dfDim * dfOpen, ${num(PLAIN)}) * material.diffuseColor;
  ${matte ? "reflectedLight.directSpecular *= dfShine;\n  reflectedLight.indirectSpecular *= dfShine;" : ""}
  // What the place reflects is as bright as the light around the character, whatever the place is.
  vec3 dfBlurred = iblIrradiance * RECIPROCAL_PI;
  #if defined(USE_ENVMAP) && defined(ENVMAP_TYPE_CUBE_UV)
    if (dfPlaced != 0.0) dfBlurred = textureCubeUV(dfPlace, inverseTransformDirection(normal, viewMatrix), 1.0).rgb * envMapIntensity;
  #endif
  reflectedLight.indirectSpecular *= dfAll / max(dot(dfBlurred, vec3(0.2125, 0.7154, 0.0721)), 1e-4);
`;

// Shiny surfaces show the place itself; the light all around stays the studio's.
const MIRROR = `
  #if defined(USE_ENVMAP) && defined(ENVMAP_TYPE_CUBE_UV)
    uniform sampler2D dfPlace;
    uniform float dfPlaced;
    vec3 dfRadiance(const in vec3 view, const in vec3 face, const in float roughness) {
      if (dfPlaced == 0.0) return getIBLRadiance(view, face, roughness);
      vec3 way = normalize(mix(reflect(-view, face), face, roughness * roughness));
      return textureCubeUV(dfPlace, inverseTransformDirection(way, viewMatrix), roughness).rgb * envMapIntensity;
    }
    #define getIBLRadiance dfRadiance
  #endif
`;

const tone = (fragment: string) => fragment.replace("#include <envmap_physical_pars_fragment>", `#include <envmap_physical_pars_fragment>\n${MIRROR}`).replace("#include <lights_physical_pars_fragment>",
  `#include <lights_physical_pars_fragment>\n${TONES}\n#undef RE_Direct\n#define RE_Direct dfDirect\n`);

// Keep the glTF material's normal maps, skinning, alpha test, AO, metallic response
// and emission. The packed tint/rim map stores the rim mask in green.
function shade(mat: MeshStandardMaterial, params: SourceMaterial, maps: Maps) {
  const vectors = params.vectors ?? {};
  // The game keeps a flag as 1 or leaves it out.
  const matte = !!params.ints?.F_NO_SPECULAR_AT_FULL_ROUGHNESS;
  const rim = vectors.TextureRimLightMask1?.[0] ?? 1;
  const rimMap = maps.g_tTintMaskRimLightMask;
  const throughMap = maps.g_tNprTransmissiveColor;
  const glass = isGlass(mat);
  const glassMap = maps.g_tGlass;
  const reflects = vectors.g_flGlassReflectance1?.[0] ?? 0.04;
  mat.customProgramCacheKey = () => 'deadlock-v6-' + [rimMap, throughMap, matte, glass, glassMap].map(v => Number(!!v)).join("");
  mat.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, depth, cover, screen, around, {
      dfRim: { value: rim }, dfRimMap: { value: rimMap }, dfThroughMap: { value: throughMap }, dfGlassMap: { value: glassMap }, dfReflects: { value: reflects },
      dfSeen: { value: new Vector4(...(vectors["seen through"] ?? [0, 0, 0, 0])) },
    });
    // How long a unit of the game is here.
    shader.vertexShader = 'varying vec2 dfUv;\nvarying float dfUnit;\n' + shader.vertexShader.replace(
      '#include <uv_vertex>', '#include <uv_vertex>\n dfUv = uv;').replace('#include <project_vertex>', `
        #include <project_vertex>
        #ifdef USE_SKINNING
          dfUnit = length((modelViewMatrix * skinMatrix * vec4(1.0, 0.0, 0.0, 0.0)).xyz);
        #else
          dfUnit = length(modelViewMatrix[0].xyz);
        #endif
      `);
    shader.fragmentShader = `
      varying vec2 dfUv;
      varying float dfUnit;
      uniform float dfRim, dfReflects;
      uniform sampler2D dfRimMap, dfThroughMap, dfGlassMap;
      uniform highp sampler2D dfDepth, dfCover;
      uniform mat4 dfLens;
      uniform vec4 dfSeen;
      uniform vec2 dfScreen;
    ` + tone(shader.fragmentShader).replace('#include <lights_physical_fragment>', `
      vec3 dfBase = diffuseColor.rgb;
      #include <lights_physical_fragment>
      ${glass ? "material.specularColor = mix(vec3(dfReflects), dfBase, metalnessFactor);" : ""}
      ${matte ? `
      // What is fully rough has no shine at all, and its metal takes light as cloth does: the game's step from 254 to 255.
      float dfShine = clamp(255.0 - 255.0 * roughnessFactor, 0.0, 1.0);
      material.diffuseColor = diffuseColor.rgb * (1.0 - metalnessFactor * dfShine);` : ""}
    `).replace('#include <aomap_fragment>', `
      #include <aomap_fragment>
      ${lights(matte, throughMap ? "sRGBTransferEOTF(texture2D(dfThroughMap, dfUv)).rgb" : "vec3(0.0)")}
      // The rim takes the light's colour, not the surface's: only what faces up, and only where a step outwards leaves the figure.
      float dfTowards = dot(normal, normalize(vViewPosition));
      vec3 dfUp = viewMatrix[1].xyz;
      if (dot(normal, dfUp) > ${num(RIM.up)} && dfTowards < ${num(RIM.wrap)}) {
        vec4 dfOut = dfLens * vec4(normalize(normal + dfUp) * ${num(RIM.step)} * dfUnit - vViewPosition, 1.0);
        float dfFar = dfLens[3][2] / (texture2D(dfDepth, dfOut.xy / dfOut.w * 0.5 + 0.5).r * 2.0 - 1.0 + dfLens[2][2]);
        float dfEdge = smoothstep(${num(RIM.gap)}, ${num(RIM.gap + RIM.range)}, (dfFar - vViewPosition.z) / dfUnit);
        float dfMask = ${rimMap ? `texture2D(dfRimMap, ${mat.map ? "vMapUv" : "dfUv"}).g` : "dfRim"};
        reflectedLight.directSpecular += (dfAll + dfLit) * dfEdge * dfMask * dfOpen * ${num(RIM.strength)}
          * pow((${num(RIM.wrap)} - dfTowards) / ${num((1 + RIM.wrap) ** 2)}, ${num(RIM.falloff)});
      }
    `);
    if (glass) shader.fragmentShader = shader.fragmentShader.replace('#include <transmission_fragment>', GLASS(!!glassMap));
  };
}

// Glass takes no light of its own: it shows the picture behind it, bent and blurred, through its colour, deeper towards its
// edges. A back wall is in that picture already: in play two walls tint twice. Only what glass covers counts, and where
// nothing is behind there is only light, as in an empty room.
const GLASS = (map: boolean, lit = true) => `
  #ifdef USE_TRANSMISSION
    material.transmissionAlpha = 1.0;
    float dfNear = clamp(dot(normal, normalize(vViewPosition)), 0.0, 1.0);
    float dfWide = mix(dfSeen.y, dfSeen.z, roughnessFactor);
    vec2 dfGrain = fract(52.9829189 * fract(vec2(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)), dot(gl_FragCoord.yx, vec2(0.06711056, 0.00583715)))));
    vec2 dfAt = gl_FragCoord.xy / dfScreen + (projectionMatrix * vec4(normal, 0.0)).xy * dfSeen.x * (1.4 - dfNear)
      + dfWide * dfSeen.w * (2.0 * dfGrain - 1.0);
    vec2 dfSpot = clamp(dfAt, 0.0, 1.0);
    float dfOn = float(texture2D(dfCover, dfSpot).r < 1.0), dfHits = dfOn;
    vec4 dfSum = dfOn * textureLod(transmissionSamplerMap, dfSpot, 0.0);
    // Clear glass would take the same place nine times.
    if (dfWide > 0.0) {
    ${[[-0.0876, 0.9703], [0.4802, 0.5651], [0.1851, 0.158], [-0.2616, -0.0617], [-0.5477, -0.6603], [-0.5325, 0.0711], [-0.0751, -0.8954], [0.6384, -0.4054]]
      .map(([x, y]) => `dfSpot = clamp(dfAt + dfWide * vec2(${num(x)}, ${num(-y)}), 0.0, 1.0);
    dfOn = float(texture2D(dfCover, dfSpot).r < 1.0);
    dfSum += dfOn * textureLod(transmissionSamplerMap, dfSpot, 0.0);
    dfHits += dfOn;`).join("\n    ")}
    }
    dfSum = dfHits > 0.0 ? dfSum / dfHits : textureLod(transmissionSamplerMap, gl_FragCoord.xy / dfScreen, 0.0);
    // What is empty is half white here.
    float dfEmpty = 2.0 * (1.0 - dfSum.a);
    vec3 dfBehind = dfSum.rgb - 0.5 * dfEmpty${lit ? " + dfEmpty * dfAll" : ""};
    vec3 dfThrough = (1.0 - metalnessFactor) * min(pow(max(dfBase, vec3(0.01)), vec3(1.0 / max(dfNear, 0.01))), vec3(1.0));
    float dfGlass = ${map ? "texture2D(dfGlassMap, dfUv).r" : "1.0"};
    totalDiffuse = mix(totalDiffuse, dfBehind * dfThrough, dfGlass);
    ${lit ? "" : `float dfOpenTo = dfEmpty * dfGlass * dot(dfThrough, vec3(1.0 / 3.0));
    #ifdef FLIP_SIDED
      // A back wall goes into the picture that the front shows, where what is empty is half white.
      totalDiffuse += 0.5 * dfOpenTo;
      dfOpenTo *= 0.5;
    #endif
    material.transmissionAlpha = 1.0 - dfOpenTo;`}
  #endif
`;

// Glass that is not lit as a character is, or not yet: where nothing is behind, the page shows through.
function clear(mat: Shaded, { vectors = {} }: SourceMaterial, map?: Texture) {
  mat.customProgramCacheKey = () => "deadlock-glass-" + Number(!!map);
  mat.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, cover, screen, {
      dfGlassMap: { value: map }, dfReflects: { value: vectors.g_flGlassReflectance1?.[0] ?? 0.04 },
      dfSeen: { value: new Vector4(...(vectors["seen through"] ?? [0, 0, 0, 0])) },
    });
    shader.vertexShader = "varying vec2 dfUv;\n" + shader.vertexShader.replace("#include <uv_vertex>", "#include <uv_vertex>\n dfUv = uv;");
    shader.fragmentShader = `
      varying vec2 dfUv;
      uniform float dfReflects;
      uniform sampler2D dfGlassMap;
      uniform highp sampler2D dfCover;
      uniform vec4 dfSeen;
      uniform vec2 dfScreen;
    ` + shader.fragmentShader.replace("#include <lights_physical_fragment>", `
      vec3 dfBase = diffuseColor.rgb;
      #include <lights_physical_fragment>
      material.specularColor = mix(vec3(dfReflects), dfBase, metalnessFactor);
    `).replace("#include <transmission_fragment>", GLASS(!!map, false));
  };
}

const outlined = (mat: Shaded, { ints, vectors }: SourceMaterial) =>
  !!ints?.F_USE_NPR_LIGHTING && !ints.F_DISABLE_NPR_OUTLINE && !ints.F_CLOAK && !mat.transparent && !isGlass(mat) && thickness(vectors) > 0;
const thickness = (vectors: SourceMaterial["vectors"]) => vectors?.g_flOverrideNprOutlineThickness1?.[0] ?? 0.1;

// What the game sets for every outline but a solid one.
const INK = new Color().setRGB(10 / 255, 1 / 255, 1 / 255, SRGBColorSpace);

// The game's outline: the model once more, blown up along its normals by a mask, of which only the inside is seen.
function outline(mat: Shaded, params: SourceMaterial, { g_tNprOutlineMask: mask, mask: lit, veil: second }: Maps) {
  const { ints, vectors, glow, veil } = params;
  const { head, uv } = uvOf(params, "outline");
  const matte = !!ints?.F_NO_SPECULAR_AT_FULL_ROUGHNESS;
  const ink = new MeshStandardMaterial({
    side: BackSide, roughness: 1, map: mat.map, color: mat.color, alphaTest: mat.alphaTest, vertexColors: mat.vertexColors,
    ...(mat instanceof MeshStandardMaterial && { aoMap: mat.aoMap, emissive: mat.emissive, emissiveMap: mat.emissiveMap, emissiveIntensity: mat.emissiveIntensity }),
  });
  const share = vectors?.g_flSelfIllumAlbedoFactor1?.[0] ?? 1;
  ink.customProgramCacheKey = () => "deadlock-ink-v3-" + uv + [mask, matte].map(v => Number(!!v)).join("");
  ink.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, {
      dfInk: { value: INK }, dfMask: { value: mask }, dfShare: { value: share },
      dfThick: { value: thickness(vectors) * (mask ? 1 : vectors?.TextureNprOutlineMask1?.[0] ?? 0.85) },
    });
    shader.vertexShader = head + "uniform float dfThick;\nuniform sampler2D dfMask;\n" + shader.vertexShader
      .replace("#include <project_vertex>", `
        transformed += normalize(objectNormal) * dfThick${mask ? ` * texture2D(dfMask, ${uv}).r` : ""};
        #include <project_vertex>`);
    // Light falls on it as on what faces the camera, and it glows as what it goes round, in its own colour.
    shader.fragmentShader = "uniform vec3 dfInk;\nuniform float dfShare;\n" + tone(shader.fragmentShader)
      .replace("#include <color_fragment>", "#include <color_fragment>\n diffuseColor.rgb = mix(diffuseColor.rgb, dfInk, 191.0 / 255.0);")
      .replace("#include <normal_fragment_maps>", "#include <normal_fragment_maps>\n normal = vec3(0.0, 0.0, 1.0);")
      .replace("#include <emissivemap_fragment>", "#include <emissivemap_fragment>\n totalEmissiveRadiance *= mix(1.0, 64.0 / 255.0, dfShare);")
      .replace("#include <lights_physical_fragment>", "vec3 dfBase = diffuseColor.rgb;\n#include <lights_physical_fragment>\n const float dfShine = 0.0;")
      .replace("#include <aomap_fragment>", "#include <aomap_fragment>\n" + lights(matte, "vec3(0.0)"));
  };
  const parts = [...(veil ? [veils(ink, params, veil, second)] : []), ...(glow && lit ? [glows(ink, params, glow, lit)] : [])];
  join(ink, parts);
  // A picture put in its place, a cut that moves and the wires are shared.
  ink.onBeforeRender = () => { ink.map = mat.map; ink.alphaTest = mat.alphaTest; ink.wireframe = mat.wireframe; };
  return { ink, tick: (time: number) => parts.forEach(p => p.tick?.(time)) };
}

// A solid outline darkens the picture by its tint, each point once. Unsettled until seen in the game.
function solidOutline(mat: Shaded, params: SourceMaterial, { g_tNprOutlineMask: mask, veil: second }: Maps) {
  const { vectors, veil } = params;
  const { head: more, uv } = uvOf(params, "outline");
  const [r, g, b] = vectors?.g_vSolidOutlineTint1 ?? [0.1, 0.1, 0.1];
  const flat = vectors?.TextureNprOutlineMask1?.[0] ?? 0.85;
  const paint = vectors?.g_fSolidOutlineVertexColorTint1?.[0] ?? 0;
  const ink = new MeshBasicMaterial({
    side: BackSide, map: mat.map, alphaTest: mat.alphaTest, vertexColors: mat.vertexColors, toneMapped: false, depthWrite: false,
    // Where nothing is drawn the page behind the canvas darkens, by the tint's brightness.
    blending: CustomBlending, blendSrc: ZeroFactor, blendDst: SrcColorFactor, blendSrcAlpha: OneFactor, blendDstAlpha: OneMinusSrcAlphaFactor,
    stencilWrite: true, stencilRef: 16, stencilFuncMask: 16, stencilWriteMask: 16, stencilFunc: NotEqualStencilFunc, stencilZPass: ReplaceStencilOp,
  });
  ink.userData.solid = true;
  ink.customProgramCacheKey = () => "deadlock-solid-v3-" + uv + [mask, paint].map(v => Number(!!v)).join("");
  ink.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, {
      dfTint: { value: new Color().setRGB(r, g, b, SRGBColorSpace) }, dfPaint: { value: paint },
      dfMask: { value: mask }, dfFlat: { value: flat }, dfThick: { value: thickness(vectors) },
    });
    const masked = mask ? "texture2D(dfMask, dfUv).r" : "dfFlat";
    const head = "uniform sampler2D dfMask;\nuniform float dfFlat;\nvarying vec2 dfUv;\n" + (paint ? "varying vec4 dfPainted;\n" : "");
    shader.vertexShader = more + head + (paint ? "attribute vec4 color_1;\n" : "") + "uniform float dfThick;\n" + shader.vertexShader.replace("#include <project_vertex>", `
      dfUv = ${uv};
      ${paint ? "dfPainted = color_1;" : ""}
      #ifdef USE_SKINNING
        vec3 dfWay = objectNormal;
      #else
        vec3 dfWay = normal;
      #endif
      transformed += normalize(dfWay) * dfThick * ${masked};
      #include <project_vertex>`);
    shader.fragmentShader = head + "uniform vec3 dfTint;\nuniform float dfPaint;\n" + shader.fragmentShader
      .replace("#include <opaque_fragment>", `
        vec4 dfShade = vec4(dfTint, ${masked});
        ${paint ? "dfShade *= mix(vec4(1.0), dfPainted, dfPaint);" : ""}
        gl_FragColor = vec4(mix(vec3(1.0), dfShade.rgb, dfShade.a), 1.0);`)
      .replace("#include <colorspace_fragment>", "#include <colorspace_fragment>\n gl_FragColor.a = 1.0 - dot(gl_FragColor.rgb, vec3(0.2125, 0.7154, 0.0721));");
  };
  ink.onBeforeRender = () => { ink.map = mat.map; ink.alphaTest = mat.alphaTest; ink.wireframe = mat.wireframe; };
  const parts = veil ? [veils(ink, params, veil, second)] : [];
  join(ink, parts);
  return { ink, tick: (time: number) => parts.forEach(p => p.tick?.(time)) };
}

// What the measuring picture takes in place of a material whose opacity is more than the colour's alpha.
function cutOut(mat: Shaded, params: SourceMaterial, { veil: second }: Maps) {
  const { map, alphaTest, vertexColors } = mat;
  const own = { map, alphaTest, vertexColors, side: DoubleSide, colorWrite: false };
  // The angle of view counts the bumps.
  const cut = params.thin && mat instanceof MeshStandardMaterial
    ? new MeshStandardMaterial({ ...own, normalMap: mat.normalMap, normalScale: mat.normalScale })
    : new MeshBasicMaterial(own);
  const parts = [...(params.veil ? [veils(cut, params, params.veil, second)] : []), ...(params.thin ? [thins(cut, params.thin)] : [])];
  join(cut, parts);
  return { cut, tick: (time: number) => parts.forEach(p => p.tick?.(time)) };
}

const all = (mesh: Mesh, is: (m: Shaded) => boolean) => (Array.isArray(mesh.material) ? mesh.material : [mesh.material]).every(m => is(m as Shaded));

function shell(mesh: Mesh, inks: Map<Shaded, Material>) {
  const none = () => { const m = new Material(); m.visible = false; return m; };
  const of = (m: Material) => inks.get(m as Shaded) ?? none();
  const out = twin(mesh, Array.isArray(mesh.material) ? mesh.material.map(of) : of(mesh.material));
  // Solid outlines come after all that is opaque.
  out.renderOrder = Number([out.material].flat().some(m => m.userData.solid));
  return out;
}

// See-through parts keep the order of the file. One that writes its depth first is drawn twice, the first time unseen: with
// its own material, for the same depth to the bit.
function inOrder(meshes: Mesh[]) {
  meshes.filter(m => all(m, x => x.transparent)).forEach((mesh, i) => {
    mesh.renderOrder = i + 1;
    if (!all(mesh, x => !!(x.userData.source2 as SourceMaterial | undefined)?.["depth first"])) return;
    const first = twin(mesh, mesh.material);
    first.renderOrder = i + 0.5;
    let writes = true;
    first.onBeforeRender = (_, _scene, _camera, _geometry, mat) => {
      writes = mat.depthWrite;
      Object.assign(mat, { colorWrite: false, depthWrite: true });
    };
    first.onAfterRender = (_, _scene, _camera, _geometry, mat) => { Object.assign(mat, { colorWrite: true, depthWrite: writes }); };
  });
}

function twin(mesh: Mesh, mats: Mesh["material"]) {
  const out = mesh instanceof SkinnedMesh ? new SkinnedMesh(mesh.geometry, mats) : new Mesh(mesh.geometry, mats);
  if (out instanceof SkinnedMesh) {
    out.bind((mesh as SkinnedMesh).skeleton, (mesh as SkinnedMesh).bindMatrix);
    out.bindMode = (mesh as SkinnedMesh).bindMode;
  }
  out.morphTargetInfluences = mesh.morphTargetInfluences;
  out.frustumCulled = false;
  out.raycast = () => {};
  mesh.add(out);
  return out;
}

// The textures of a material that lie or scroll in their own way.
const FLOWS = [["map", "color"], ["metalnessMap", "color"], ["normalMap", "normal"], ["roughnessMap", "normal"]] as const;

type Entry = { params: SourceMaterial; maps: Maps; restore(): void; tick(time: number): void };

function enter(mat: Shaded, { params, maps }: Entry) {
  const { onBeforeCompile, customProgramCacheKey, opacity, alphaTest } = mat;
  const own = mat as MeshStandardMaterial;
  const before = FLOWS.map(([slot]) => own[slot]);
  const placed: { flow: Flow; tex: Texture }[] = [];
  if (maps.color && own.map) own.map = maps.color;
  for (const [slot, kind] of FLOWS) {
    const flow = params.flow?.[kind];
    if (!flow || !own[slot]) continue;
    // A copy shares the picture, not where it lies.
    const tex = own[slot]!.clone();
    tex.matrixAutoUpdate = false;
    own[slot] = tex;
    placed.push({ flow, tex });
  }
  if (params.ints?.F_USE_NPR_LIGHTING && mat instanceof MeshStandardMaterial) shade(mat, params, maps);
  else if (isGlass(mat)) clear(mat, params, maps.g_tGlass);
  const parts: Part[] = [];
  if (params.veil) parts.push(veils(mat, params, params.veil, maps.veil));
  if (params.over && maps.over && mat.map) parts.push(exceeds(maps.over, params.over.scale));
  const detailed = !!(params.detail && maps.detail);
  if (detailed) parts.push(details(mat, params, params.detail!, maps));
  if (params.glow && maps.mask) parts.push(glows(mat, params, params.glow, maps.mask, detailed));
  if (params.thin) parts.push(thins(mat, params.thin));
  join(mat, parts);
  const measured = alphaTest > 0 && (params.veil || params.thin) ? cutOut(mat, params, maps) : undefined;
  if (measured) cuts.set(mat, measured.cut);
  return {
    tick(time: number) {
      measured?.tick(time);
      for (const { flow, tex } of placed) place(flow, time, tex.matrix);
      for (const p of parts) p.tick?.(time);
      if (params.opacity) mat.opacity = valueAt(params.opacity, time);
      // At 0 the material would need another program.
      if (params.cutoff) mat.alphaTest = Math.max(valueAt(params.cutoff, time), 1e-4);
    },
    restore() {
      cuts.delete(mat);
      measured?.cut.dispose();
      FLOWS.forEach(([slot], i) => { if (slot in mat) own[slot] = before[i]; });
      placed.forEach(({ tex }) => tex.dispose());
      Object.assign(mat, { onBeforeCompile, customProgramCacheKey, opacity, alphaTest });
    },
  };
}

const lively = (p: SourceMaterial) =>
  moves(p.flow?.color) || moves(p.flow?.normal) || moves(p.glow?.flow) || moves(p.detail?.flow) || moves(p.veil?.first) || moves(p.veil?.second)
  || [p.detail?.much, p.glow?.scale, p.thin, p.opacity, p.cutoff].some(changes);

// A controller belongs to one parsed scene. Resolve non-PBR maps only on demand.
// Reuse materials so toggling never replaces skeleton bindings or restarts playback.
export function characterShader(gltf: GLTF, invalidate: () => void) {
  const materials = new Map<Shaded, Entry>();
  const standard = new Set<Texture>();
  const extra = new Set<Texture>();
  const seen = new Set<Shaded>();
  const meshes: Mesh[] = [];
  let shells: Mesh[] = [];
  let inks = new Map<Shaded, Material>();
  let glowing: ((time: number) => void)[] = [];
  gltf.scene.traverse(obj => {
    if (!(obj instanceof Mesh)) return;
    meshes.push(obj);
    for (const mat of Array.isArray(obj.material) ? obj.material : [obj.material]) {
      if (!(mat instanceof MeshStandardMaterial || mat instanceof MeshBasicMaterial) || seen.has(mat)) continue;
      seen.add(mat);
      const params: SourceMaterial = mat.userData.source2 ?? {};
      complete(mat, params);
      for (const value of Object.values(mat)) if (value instanceof Texture) standard.add(value);
      if (!(params.ints?.F_USE_NPR_LIGHTING || isGlass(mat) || params.over || params.glow || params.detail || params.veil || params.flow || params.thin || params.opacity || params.cutoff || params.second)) continue;
      materials.set(mat, { params, maps: {}, restore() {}, tick() {} });
    }
  });
  inOrder(meshes);
  const moving = [...materials.values()].some(m => lively(m.params));
  let active = false;
  let shown = false;
  let disposed = false;
  let clock = 0;
  let ready: Promise<void> | undefined;
  let masked: Promise<void> | undefined;
  function draw() {
    for (const [mat, { params, maps }] of materials) if (outlined(mat, params)) {
      const { ink, tick } = params.ints?.F_SOLID_COLOR_OUTLINE ? solidOutline(mat, params, maps) : outline(mat, params, maps);
      tick(clock);
      glowing.push(tick);
      inks.set(mat, ink);
    }
    meshes.forEach(m => { if (all(m, x => materials.has(x) && !x.transparent)) m.layers.enable(DEPTH_LAYER); });
    meshes.forEach(m => { if ([m.material].flat().some(isGlass)) m.layers.enable(GLASS_LAYER); });
    shells = meshes.filter(m => !all(m, x => !inks.has(x))).map(m => shell(m, inks));
  }
  function wipe() {
    meshes.forEach(m => { m.layers.disable(DEPTH_LAYER); m.layers.disable(GLASS_LAYER); });
    shells.forEach(s => s.removeFromParent());
    inks.forEach(m => m.dispose());
    shells = [];
    inks = new Map();
    glowing = [];
  }
  // One texture may serve as a colour and as numbers: each use reads its own copy.
  function as(tex: Texture, colorSpace: Texture["colorSpace"]) {
    if (tex.colorSpace === colorSpace) return tex;
    const copy = tex.clone();
    copy.colorSpace = colorSpace;
    extra.add(copy);
    return copy;
  }
  // What is glass and what is not holds without the switch too.
  const masking = () => [...materials].filter(([mat, { params }]) => isGlass(mat) && params.textures?.g_tGlass != null);
  async function masks(named: [Shaded, Entry][]) {
    await load(named.map(([, entry]) => entry), ["g_tGlass"]);
    if (disposed) return;
    for (const [mat, { params, maps }] of named) if (maps.g_tGlass) {
      clear(mat, params, maps.g_tGlass);
      mat.needsUpdate = true;
    }
    invalidate();
  }
  async function load(entries: Iterable<Entry>, only?: (keyof Maps)[]) {
    const pending = new Map<number, Array<{ maps: Maps; slot: keyof Maps }>>();
    for (const { params, maps } of entries) {
      const want: [keyof Maps, number | undefined][] = slots.map(slot => [slot, params.textures?.[slot]]);
      want.push(["mask", params.glow?.mask], ["color", params.glow?.color], ["over", params.over?.map],
        ["detail", params.detail?.map], ["detailMask", params.detail?.mask], ["veil", params.veil?.map]);
      for (const [slot, index] of want) {
        if (index == null || (only && !only.includes(slot)) || !gltf.parser.json.textures?.[index]) continue;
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
      for (const { maps, slot } of targets) maps[slot] = COLORS.includes(slot) ? as(tex, SRGBColorSpace) : NUMBERS.includes(slot) ? as(tex, NoColorSpace) : tex;
    }));
  }
  return {
    async set(on: boolean) {
      if (disposed) return;
      const same = active === on;
      active = on;
      // First, for these stay when the switch goes off again.
      const named = masking();
      if (named.length) await (masked ??= masks(named));
      if (same) return;
      if (on) await (ready ??= load(materials.values()));
      if (disposed || on !== active || shown === on) return;
      shown = on;
      for (const [mat, entry] of materials) {
        if (on) {
          Object.assign(entry, enter(mat, entry));
          entry.tick(clock);
        } else entry.restore();
        mat.needsUpdate = true;
      }
      if (on) draw(); else wipe();
      invalidate();
    },
    /** Set everything that moves to a moment, in seconds; true when it goes on moving. */
    tick(time: number) {
      clock = time;
      if (!shown || !moving) return false;
      materials.forEach(entry => entry.tick(time));
      glowing.forEach(tick => tick(time));
      return true;
    },
    dispose() {
      disposed = true;
      if (shown) materials.forEach(entry => entry.restore());
      wipe();
      extra.forEach(tex => tex.dispose());
      materials.clear();
    },
  };
}
