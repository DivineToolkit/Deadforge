import { BackSide, Color, CustomBlending, DoubleSide, Material, Matrix3, Mesh, MeshBasicMaterial, MeshStandardMaterial, NoColorSpace, OneFactor, ShaderChunk, SkinnedMesh, SRGBColorSpace, Texture, Vector3, ZeroFactor } from "three";
import type { MeshPhysicalMaterial } from "three";
import type { GLTF } from "three/examples/jsm/loaders/GLTFLoader.js";
import { changes, moves, place, valueAt, type Code, type Flow } from "./materialMotion.ts";
import { LIGHT } from "./gameLight.ts";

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

type SourceMaterial = {
  ints?: Record<string, number>;
  vectors?: Record<string, number[]>;
  textures?: Record<string, number>;
  additive?: boolean;
  gain?: number;
  /** What the colour has above 1, which its own picture leaves out. */
  over?: { map: number; scale: number };
  glow?: Glow;
  /** The colour texture's, and that of the normals and the roughness. */
  flow?: { color?: Flow; normal?: Flow };
  /** The power of the angle of view that thins it out. */
  thin?: Code;
  opacity?: Code;
  cutoff?: Code;
};

const slots = ["g_tNprOutlineMask", "g_tTintMaskRimLightMask", "g_tNprTransmissiveColor", "g_tGlass"] as const;
type Maps = Partial<Record<typeof slots[number] | "mask" | "color" | "over", Texture>>;

ShaderChunk.tonemapping_fragment = `#ifdef DF_ADDS
  gl_FragColor.rgb *= gl_FragColor.a;
#endif
${ShaderChunk.tonemapping_fragment}`;

// What a glTF material has no place for, whatever the shader switch says.
function complete(mat: Shaded, { additive, gain }: SourceMaterial) {
  if (gain != null) mat.color.multiplyScalar(gain);
  if (!additive) return;
  // The page behind the canvas stays as it is: only the light goes on top, thinned out before the curve and not after.
  Object.assign(mat, {
    defines: { ...mat.defines, DF_ADDS: "" },
    blending: CustomBlending, blendSrc: OneFactor, blendDst: OneFactor,
    blendSrcAlpha: ZeroFactor, blendDstAlpha: OneFactor, transparent: true, depthWrite: false,
  });
}

type Shaded = MeshStandardMaterial | MeshBasicMaterial;
type Part = { uniforms: Record<string, { value: unknown }>; vertex?: [string, string]; head: string; color?: string; body: string; tick?(time: number): void };

// The words of the two kinds of material: an unlit one has no normal of its own.
const facing = (mat: Shaded) =>
  mat instanceof MeshStandardMaterial ? { normal: "normal", view: "normalize(vViewPosition)" } : { normal: "dfNormal", view: "normalize(dfView)" };

// The game's glow: its own tint over the colour, by a mask that may scroll, and a tint towards the edges.
function glows(mat: Shaded, glow: Glow, mask: Texture): Part {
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
    vertex: ["uniform mat3 dfGlowAt;\nvarying vec2 dfGlowUv;\n", "dfGlowUv = (dfGlowAt * vec3(uv, 1.0)).xy;"],
    head: `
      varying vec2 dfGlowUv;
      uniform sampler2D dfGlowMask;
      uniform vec3 dfGlowTint${turn ? ", dfTurnTint, dfTurnCurve" : ""};
      uniform float dfGlowScale, dfGlowShare;
    `,
    body: `
      float dfMask = texture2D(dfGlowMask, dfGlowUv).r;
      vec3 dfHeat = dfGlowTint * mix(vec3(1.0), diffuseColor.rgb, dfGlowShare);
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
  const head = (basic ? FACE.head : "") + all(p => p.head);
  const body = (basic ? FACE.body : "") + all(p => p.body);
  const color = all(p => p.color);
  mat.customProgramCacheKey = () => key + "|" + head + color + body;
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

// Keep the glTF material's normal maps, skinning, alpha test, AO, metallic response
// and emission. The packed tint/rim map stores the rim mask in green.
function shade(mat: MeshStandardMaterial, params: SourceMaterial, maps: Maps) {
  const vectors = params.vectors ?? {};
  // The game keeps a flag as 1 or leaves it out.
  const matte = !!params.ints?.F_NO_SPECULAR_AT_FULL_ROUGHNESS;
  const rim = vectors.TextureRimLightMask1?.[0] ?? 0.15;
  const rimMap = maps.g_tTintMaskRimLightMask;
  const shadowMap = maps.g_tNprTransmissiveColor;
  const glass = !!(mat as MeshPhysicalMaterial).transmission;
  const glassMap = maps.g_tGlass;
  // Seen through its back wall and its front one, when both are drawn.
  const walls = mat.side === DoubleSide ? 2 : 1;
  mat.customProgramCacheKey = () => 'deadlock-v2-' + [rimMap, shadowMap, matte, glass, glassMap, walls > 1].map(v => Number(!!v)).join("");
  mat.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, {
      dfRim: { value: rim }, dfRimMap: { value: rimMap }, dfShadowMap: { value: shadowMap }, dfGlassMap: { value: glassMap },
    });
    shader.vertexShader = 'varying vec2 dfUv;\n' + shader.vertexShader.replace(
      '#include <uv_vertex>', '#include <uv_vertex>\n dfUv = uv;');
    shader.fragmentShader = `
      varying vec2 dfUv;
      uniform float dfRim;
      uniform sampler2D dfRimMap, dfShadowMap, dfGlassMap;
    ` + shader.fragmentShader.replace('#include <lights_physical_fragment>', `
      float dfFacing = 1.0 - abs(dot(normal, normalize(vViewPosition)));
      float dfLight = ${rimMap ? `texture2D(dfRimMap, ${mat.map ? "vMapUv" : "dfUv"}).g` : "dfRim"};
      vec3 dfBase = diffuseColor.rgb;
      vec3 dfPigment = ${shadowMap ? "sRGBTransferEOTF(texture2D(dfShadowMap, dfUv)).rgb" : "vec3(0.32, 0.30, 0.36)"};
      // White diffuse illumination in view space, independent of the surface albedo.
      float dfLux = ${0.06 * LIGHT};
      #if NUM_DIR_LIGHTS > 0
        for (int j = 0; j < NUM_DIR_LIGHTS; ++j) {
          dfLux += max(0.0, dot(normal, directionalLights[j].direction)) *
            dot(directionalLights[j].color, vec3(0.2126, 0.7152, 0.0722)) * RECIPROCAL_PI;
        }
      #endif
      float dfShade = 0.72 * (1.0 - smoothstep(0.06, 0.38, dfLux / ${LIGHT}));
      diffuseColor.rgb = dfBase * mix(vec3(1.0), dfPigment, dfShade);
      totalEmissiveRadiance += ${LIGHT} * dfBase * dfLight * dfFacing;
      #include <lights_physical_fragment>
    `);
    // What is fully rough has no shine at all, and its metal takes light as cloth does: the game's step from 254 to 255.
    if (matte) shader.fragmentShader = shader.fragmentShader.replace('#include <lights_physical_fragment>', `
      #include <lights_physical_fragment>
      float dfShine = clamp(255.0 - 255.0 * roughnessFactor, 0.0, 1.0);
      material.diffuseColor = diffuseColor.rgb * (1.0 - metalnessFactor * dfShine);
    `).replace('#include <lights_fragment_end>', `
      #include <lights_fragment_end>
      reflectedLight.directSpecular *= dfShine;
      reflectedLight.indirectSpecular *= dfShine;
    `);
    // Glass takes no light of its own: it colours what lies behind, deeper towards its edges. Here that is the light around.
    if (glass) shader.fragmentShader = shader.fragmentShader.replace('#include <opaque_fragment>', `
      float dfGlass = ${glassMap ? "texture2D(dfGlassMap, dfUv).r" : "1.0"};
      vec3 dfBehind = vec3(0.0);
      #ifdef ENVMAP_TYPE_CUBE_UV
        dfBehind = textureCubeUV(envMap, envMapRotation * inverseTransformDirection(-normalize(vViewPosition), viewMatrix), 0.5).rgb * envMapIntensity;
      #endif
      outgoingLight += dfGlass * (dfBehind * (1.0 - metalnessFactor) * pow(max(dfBase, vec3(0.01)), vec3(${walls}.0 / max(1.0 - dfFacing, 0.01))) - totalDiffuse);
      #include <opaque_fragment>
    `);
  };
}

const outlined = (mat: Shaded, { ints, vectors }: SourceMaterial) =>
  !!ints?.F_USE_NPR_LIGHTING && !ints.F_DISABLE_NPR_OUTLINE && !mat.transparent && thickness(vectors) > 0;
const thickness = (vectors: SourceMaterial["vectors"]) => vectors?.g_flOverrideNprOutlineThickness1?.[0] ?? 0.1;

// The colour, its share and the thickness are what the game sets for every outline. A material's tint for a solid one is
// not drawn in play.
const INK = new Color().setRGB(10 / 255, 1 / 255, 1 / 255, SRGBColorSpace);

// The game's outline: the model once more, blown up along its normals by a mask, of which only the inside is seen.
function outline(mat: Shaded, { ints, vectors }: SourceMaterial, { g_tNprOutlineMask: mask }: Maps) {
  const matte = !!ints?.F_NO_SPECULAR_AT_FULL_ROUGHNESS;
  const ink = new MeshStandardMaterial({ side: BackSide, roughness: 1, map: mat.map, color: mat.color, alphaTest: mat.alphaTest, vertexColors: mat.vertexColors });
  ink.customProgramCacheKey = () => "deadlock-ink-" + [mask, matte].map(v => Number(!!v)).join("");
  ink.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, {
      dfInk: { value: INK }, dfMask: { value: mask },
      dfThick: { value: thickness(vectors) * (mask ? 1 : vectors?.TextureNprOutlineMask1?.[0] ?? 0.85) },
    });
    // The light falls on it as on what it goes round.
    shader.vertexShader = "uniform float dfThick;\nuniform sampler2D dfMask;\n" + shader.vertexShader
      .replace("#include <defaultnormal_vertex>", "#include <defaultnormal_vertex>\n transformedNormal = -transformedNormal;")
      .replace("#include <project_vertex>", `
        transformed += normalize(objectNormal) * dfThick${mask ? " * texture2D(dfMask, uv).r" : ""};
        #include <project_vertex>`);
    shader.fragmentShader = "uniform vec3 dfInk;\n" + shader.fragmentShader.replace("#include <color_fragment>",
      "#include <color_fragment>\n diffuseColor.rgb = mix(diffuseColor.rgb, dfInk, 191.0 / 255.0);");
    if (matte) shader.fragmentShader = shader.fragmentShader.replace("#include <lights_fragment_end>",
      "#include <lights_fragment_end>\n reflectedLight.directSpecular = reflectedLight.indirectSpecular = vec3(0.0);");
  };
  // A picture put in its place, a cut that moves and the wires are shared.
  ink.onBeforeRender = () => { ink.map = mat.map; ink.alphaTest = mat.alphaTest; ink.wireframe = mat.wireframe; };
  return ink;
}

function shell(mesh: Mesh, inks: Map<Shaded, Material>) {
  const none = () => { const m = new Material(); m.visible = false; return m; };
  const of = (m: Material) => inks.get(m as Shaded) ?? none();
  const mats = Array.isArray(mesh.material) ? mesh.material.map(of) : of(mesh.material);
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
  const through = (mat as MeshPhysicalMaterial).transmission;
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
  if (params.ints?.F_USE_NPR_LIGHTING && mat instanceof MeshStandardMaterial) {
    shade(mat, params, maps);
    if (through) (mat as MeshPhysicalMaterial).transmission = 0;
  }
  const parts: Part[] = [];
  if (params.over && maps.over && mat.map) parts.push(exceeds(maps.over, params.over.scale));
  if (params.glow && maps.mask) parts.push(glows(mat, params.glow, maps.mask));
  if (params.thin) parts.push(thins(mat, params.thin));
  join(mat, parts);
  return {
    tick(time: number) {
      for (const { flow, tex } of placed) place(flow, time, tex.matrix);
      for (const p of parts) p.tick?.(time);
      if (params.opacity) mat.opacity = valueAt(params.opacity, time);
      // At 0 the material would need another program.
      if (params.cutoff) mat.alphaTest = Math.max(valueAt(params.cutoff, time), 1e-4);
    },
    restore() {
      FLOWS.forEach(([slot], i) => { if (slot in mat) own[slot] = before[i]; });
      placed.forEach(({ tex }) => tex.dispose());
      Object.assign(mat, { onBeforeCompile, customProgramCacheKey, opacity, alphaTest }, through && { transmission: through });
    },
  };
}

const lively = (p: SourceMaterial) =>
  moves(p.flow?.color) || moves(p.flow?.normal) || moves(p.glow?.flow) || [p.glow?.scale, p.thin, p.opacity, p.cutoff].some(changes);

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
  gltf.scene.traverse(obj => {
    if (!(obj instanceof Mesh)) return;
    meshes.push(obj);
    for (const mat of Array.isArray(obj.material) ? obj.material : [obj.material]) {
      if (!(mat instanceof MeshStandardMaterial || mat instanceof MeshBasicMaterial) || seen.has(mat)) continue;
      seen.add(mat);
      const params: SourceMaterial = mat.userData.source2 ?? {};
      complete(mat, params);
      for (const value of Object.values(mat)) if (value instanceof Texture) standard.add(value);
      if (!(params.ints?.F_USE_NPR_LIGHTING || params.over || params.glow || params.flow || params.thin || params.opacity || params.cutoff)) continue;
      materials.set(mat, { params, maps: {}, restore() {}, tick() {} });
    }
  });
  const moving = [...materials.values()].some(m => lively(m.params));
  let active = false;
  let shown = false;
  let disposed = false;
  let clock = 0;
  let ready: Promise<void> | undefined;
  function draw() {
    for (const [mat, { params, maps }] of materials) if (outlined(mat, params)) inks.set(mat, outline(mat, params, maps));
    shells = meshes.filter(m => (Array.isArray(m.material) ? m.material : [m.material]).some(x => inks.has(x as Shaded))).map(m => shell(m, inks));
  }
  function wipe() {
    shells.forEach(s => s.removeFromParent());
    inks.forEach(m => m.dispose());
    shells = [];
    inks = new Map();
  }
  // One texture may serve as a colour and as numbers: each use reads its own copy.
  function as(tex: Texture, colorSpace: Texture["colorSpace"]) {
    if (tex.colorSpace === colorSpace) return tex;
    const copy = tex.clone();
    copy.colorSpace = colorSpace;
    extra.add(copy);
    return copy;
  }
  async function load() {
    const pending = new Map<number, Array<{ maps: Maps; slot: keyof Maps }>>();
    for (const { params, maps } of materials.values()) {
      const want: [keyof Maps, number | undefined][] = slots.map(slot => [slot, params.textures?.[slot]]);
      want.push(["mask", params.glow?.mask], ["color", params.glow?.color], ["over", params.over?.map]);
      for (const [slot, index] of want) {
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
      for (const { maps, slot } of targets) maps[slot] = slot === "color" || slot === "over" ? as(tex, SRGBColorSpace) : slot === "mask" ? as(tex, NoColorSpace) : tex;
    }));
  }
  return {
    async set(on: boolean) {
      if (disposed || active === on) return;
      active = on;
      if (on) await (ready ??= load());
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
