import { Color, CustomBlending, Matrix3, Mesh, MeshBasicMaterial, MeshStandardMaterial, NoColorSpace, OneFactor, SrcAlphaFactor, SRGBColorSpace, Texture, Vector3, ZeroFactor } from "three";
import type { GLTF } from "three/examples/jsm/loaders/GLTFLoader.js";
import { changes, moves, place, valueAt, type Code, type Flow } from "./materialMotion.ts";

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

const slots = ["g_tNprOutlineMask", "g_tTintMaskRimLightMask", "g_tNprTransmissiveColor"] as const;
type Maps = Partial<Record<typeof slots[number] | "mask" | "color" | "over", Texture>>;

// What a glTF material has no place for, whatever the shader switch says.
function complete(mat: Shaded, { additive, gain }: SourceMaterial) {
  if (gain != null) mat.color.multiplyScalar(gain);
  if (!additive) return;
  // The page behind the canvas stays as it is: only the light goes on top.
  Object.assign(mat, {
    blending: CustomBlending, blendSrc: SrcAlphaFactor, blendDst: OneFactor,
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
      float dfLight = ${rimMap ? `texture2D(dfRimMap, ${mat.map ? "vMapUv" : "dfUv"}).g` : "dfRim"};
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
      Object.assign(mat, { onBeforeCompile, customProgramCacheKey, opacity, alphaTest });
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
  gltf.scene.traverse(obj => {
    if (!(obj instanceof Mesh)) return;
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
      extra.forEach(tex => tex.dispose());
      materials.clear();
    },
  };
}
