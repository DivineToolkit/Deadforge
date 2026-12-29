// Models that particles are drawn as, and cables: the game's model shader for what effects use of it.
import * as THREE from "three";
import type { Jitter, RendererInfo, Surface, Vec3 } from "./info";
import { BONE_VALUES, STRIP, SURFACE_VALUES, type CableBatch, type Item, type ModelBatch, type PiecePacket } from "./packet.ts";
import { APART, LAMPS, type LampUniforms } from "./shaders.ts";

/** Where the values of a surface begin; the order is that of `crates/dl-effect/src/paint.rs`. */
export const SURFACE = { tint: 0, levels: 12, particle: 15, glowTint: 16, glow: 19, share: 20, edgeTint: 21, range: 24, exponent: 26, cut: 27, opacity: 28, gain: 29, angle: 30, flows: 31, detail: 55, detailTint: 56, detailFlow: 59 } as const;
const v = (i: number) => `s[${i >> 2}].${"xyzw"[i & 3]}`;
const v3 = (i: number) => `vec3(${v(i)}, ${v(i + 1)}, ${v(i + 2)})`;
/** The place in the texture that flow `f` moves. */
const flow = (f: number, by = "uv") => placed(SURFACE.flows + f * 6, by);
const placed = (at: number, by = "uv") => `vec2(dot(${v3(at)}, vec3(${by}, 1.0)), dot(${v3(at + 3)}, vec3(${by}, 1.0)))`;
/** The texture coordinates by which texture `i` lies. */
const lies = (s: Surface, i: number) => (s.second_uv[i] ? "second_uv" : "uv");

/** Bones in one line of their texture, three texels each: the rows of a matrix. */
export const BONES_ACROSS = 256;
const ROWS = 12;

/** The matrices of `bones`, row by row. */
export function boneRows(bones: Float32Array, out: Float32Array, at = 0) {
  for (let i = 0; i < bones.length; i += BONE_VALUES, at += ROWS) {
    const [x, y, z, w, px, py, pz, size] = bones.subarray(i, i + BONE_VALUES);
    const two = 2 * size;
    out[at] = size - two * (y * y + z * z);
    out[at + 1] = two * (x * y - z * w);
    out[at + 2] = two * (x * z + y * w);
    out[at + 3] = px;
    out[at + 4] = two * (x * y + z * w);
    out[at + 5] = size - two * (x * x + z * z);
    out[at + 6] = two * (y * z - x * w);
    out[at + 7] = py;
    out[at + 8] = two * (x * z - y * w);
    out[at + 9] = two * (y * z + x * w);
    out[at + 10] = size - two * (x * x + y * y);
    out[at + 11] = pz;
  }
}

const vec = (v: Vec3) => `vec3(${v.join(", ")})`;
const num = (v: number) => `float(${v})`;

/** Moves a place as the material shakes; `mask`: by which coordinates a texture says how much. */
function shaking(j: Jitter, mask: string | null): string {
  const waves = j.waves.filter((w) => w.far.flat().some(Boolean)).map(({ often, speed, far }) => `
  x = fract(${vec(often.map(Math.abs) as Vec3)} * at + ${vec(often.map(Math.sign) as Vec3)} * t * ${num(speed)}) * 2.0 - 1.0;
  w = x * x * (3.0 - 2.0 * abs(x)) - 0.5;
  far += vec3(${far.map((f) => `dot(${vec(f)}, w)`).join(", ")});`);
  return `uniform float time;
${mask ? "uniform sampler2D map7;" : ""}
vec3 shaken(vec3 at) {
  float t = ${j.every ? `roundEven(time / ${num(j.every)}) * ${num(j.every)}` : "time"};
  vec3 far = ${vec(j.added)}, x, w;${waves.join("")}
${j.steps ? `  far = roundEven(far / ${num(j.steps)}) * ${num(j.steps)};\n` : ""}  return at + far${mask ? ` * textureLod(map7, ${mask}, 0.0).r` : ""};
}
`;
}

const vertexUv = (s: Surface, i: number) => (s.second_uv[i] ? "uv1" : "uv0");

/** `has`: which textures arrived. `outline`: the wider model behind it. */
export function modelVertex(s: Surface, has: readonly boolean[], outline = false): string {
  let code = MODEL_VERTEX;
  const put = (before: string, line: string) => (code = code.replace(before, () => line + before));
  if (s.jitter) {
    put("void main() {", shaking(s.jitter, has[7] ? vertexUv(s, 7) : null));
    if (s.jitter.in_world) put("  mat3 m =", "  at = shaken(at);\n");
    else put("  at = vec3(dot(", "  p.xyz = shaken(p.xyz);\n");
  }
  if (outline && s.outline) {
    if (has[4]) put("void main() {", "uniform sampler2D map4;\n");
    put("  uv = uv0;", `  at += normalize(faces) * ${num(s.outline.width)}${has[4] ? ` * textureLod(map4, ${vertexUv(s, 4)}, 0.0).r` : ""};\n`);
  }
  return code;
}

export const MODEL_VERTEX = `precision highp float;
in vec3 position, normal;
in vec2 uv0, uv1;
// As floats: a mesh without them has none to give.
in vec4 color, joints, weights;
uniform mat4 clip;
uniform vec4 rows[3];
uniform highp sampler2D bones;
uniform int first; // of its bones, -1 without
out vec3 at, faces;
out vec2 uv, second_uv;
out vec4 painted, tint;
uniform vec4 particle;
vec4 row(int bone, int k) { return texelFetch(bones, ivec2(bone % ${BONES_ACROSS} * 3 + k, bone / ${BONES_ACROSS}), 0); }
vec3 toLinear(vec3 c) { return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c)); }
void main() {
  vec4 p = vec4(position, 1.0);
  vec3 up = normal;
  float held = dot(weights, vec4(1.0));
  if (first >= 0 && held > 0.0) {
    vec4 x = vec4(0.0), y = vec4(0.0), z = vec4(0.0);
    for (int i = 0; i < 4; i++) {
      int bone = first + int(joints[i]);
      float share = weights[i] / held;
      if (share > 0.0) { x += share * row(bone, 0); y += share * row(bone, 1); z += share * row(bone, 2); }
    }
    p.xyz = vec3(dot(x, p), dot(y, p), dot(z, p));
    up = vec3(dot(x.xyz, normal), dot(y.xyz, normal), dot(z.xyz, normal));
  }
  at = vec3(dot(rows[0], p), dot(rows[1], p), dot(rows[2], p));
  mat3 m = transpose(mat3(rows[0].xyz, rows[1].xyz, rows[2].xyz));
  // A squeezed model keeps its normals upright.
  vec3 n = up / max(vec3(dot(m[0], m[0]), dot(m[1], m[1]), dot(m[2], m[2])), 1e-12);
  faces = m * n;
  uv = uv0;
  second_uv = uv1;
  painted = vec4(toLinear(color.rgb), color.a);
  tint = particle;
  gl_Position = clip * vec4(at, 1.0);
}`;

/** A tube round the curve that a strip lies on; a corner's x is its way round, its y its step. */
export const CABLE_VERTEX = `precision highp float;
in vec2 corner;
in vec4 flow, p0, p1, p2, p3, rest, color, color1;
in vec3 normal, normal1;
uniform mat4 clip;
uniform vec4 lies; // repeats round and along, added round and along
out vec3 at, faces;
out vec2 uv;
out vec4 painted, tint;
vec3 toLinear(vec3 c) { return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c)); }
vec3 unit(vec3 v, vec3 other) { return dot(v, v) > 1e-12 ? normalize(v) : other; }
void main() {
  float t = corner.y;
  vec4 middle = 0.5 * (2.0 * p1 + (p2 - p0) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t * t * t);
  vec3 way = (0.5 * (p2 - p0) + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t + 1.5 * (3.0 * p1 - p0 - 3.0 * p2 + p3) * t * t).xyz;
  way = unit(way, unit(p2.xyz - p1.xyz, vec3(0.0, 0.0, 1.0)));
  vec3 first = mix(normal, normal1, t);
  first = unit(first - way * dot(first, way), unit(cross(way, abs(way.z) < 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0)), vec3(1.0, 0.0, 0.0)));
  float round = corner.x * 6.2831853;
  faces = cos(round) * first + sin(round) * cross(way, first);
  at = middle.xyz + faces * max(middle.w, 0.0);
  uv = vec2(corner.x, mix(flow.z, rest.x, t)) * lies.xy + lies.zw;
  painted = vec4(1.0);
  tint = mix(vec4(toLinear(color.rgb), color.a), vec4(toLinear(color1.rgb), color1.a), t);
  gl_Position = clip * vec4(at, 1.0);
}`;

const TWO: Record<number, string> = { 0: "a * second", 1: "clamp(a + second, 0.0, 1.0)", 2: "clamp(a - second, 0.0, 1.0)" };

/** What a lit outline's colour goes towards, and how far. */
const [DARK, DARKER] = ["vec3(0.003035, 0.000304, 0.000304)", "0.74902"];

/** Cables have none to give. */
const second = (s: Surface) => (s.second_uv.some(Boolean) ? ", second_uv" : "");

/** What a solid outline multiplies onto what is behind it. */
function solidOutline(s: Surface, has: readonly boolean[]): string {
  const { tint, painted } = s.outline!;
  return `precision highp float;
uniform sampler2D map0, map4;
uniform vec4 s[${Math.ceil(SURFACE_VALUES / 4)}];
in vec2 uv${second(s)};
in vec4 painted, tint;
out vec4 shown;
void main() {
${s.alpha === "cut" && has[0] ? `  if (texture(map0, ${flow(0)}).a * tint.a < ${v(SURFACE.cut)}) discard;\n` : ""}  vec3 c = ${vec(tint)} * mix(vec3(1.0), painted.rgb, ${num(painted)});
  shown = vec4(${has[4] ? `mix(vec3(1.0), c, texture(map4, ${lies(s, 4)}).r)` : "c"}, 1.0);
}`;
}

/** `has`: which of the textures arrived. `veil`: seen through as the particle says, whatever the surface. `among`: drawn in
 * turn with the sprites. `apart`: it can lie over what bends the scene, which the game's shader for cables cannot. */
export function surfaceFragment(s: Surface, has: readonly boolean[], { veil = false, among = false, apart = true, outline = false } = {}): string {
  if (outline && s.outline?.solid) return solidOutline(s, has);
  const clear = veil || s.alpha === "blend";
  const tinted = (k: string) => `c = mix(c, c * by.rgb, ${k} * ${v(SURFACE.particle)});`;
  const details = s.details != null && has[5] && !outline;
  const [tint, particle] = [s.masks_tint ? "mask" : "1.0", s.masks_particle ? "mask" : "1.0"];
  const alpha = s.alpha === "none" ? "" : `  float a = ${has[0] ? `texture(map0, ${s.two_alphas == null ? flow(0) : flow(1, lies(s, 0))}).a` : "1.0"};
${s.two_alphas == null || !has[1] ? "" : `  float second = texture(map1, ${flow(2, lies(s, 1))}).r;\n  a = ${TWO[s.two_alphas] ?? TWO[0]};`}
  float turned = abs(dot(n, toEye)), power = ${v(SURFACE.angle)};
  if (power != 0.0) a *= pow(max(power > 0.0 ? turned : 1.0 - turned, 0.001), abs(power));
  a *= by.a;`;
  return `precision highp float;
uniform sampler2D map0, map1, map2, map3${s.details != null && has[5] ? ", map5, map6" : ""};
uniform vec4 s[${Math.ceil(SURFACE_VALUES / 4)}];
uniform vec3 eye, light, mean;
in vec3 at, faces;
in vec2 uv${second(s)};
in vec4 painted, tint;
out vec4 shown;
${s.lit ? LAMPS : ""}
${apart && (clear || among) ? APART : ""}
void main() {
  vec4 by = tint${s.painted ? " * painted" : ""};
${s.alpha === "blend" ? "  // Where it is clear it still hides what is drawn after it.\n" : "  if (by.a <= 0.0) discard;\n"}  vec3 toEye = normalize(eye - at);
  vec3 n = ${outline ? "toEye" : "normalize(faces) * (gl_FrontFacing ? 1.0 : -1.0)"};
${alpha}
${s.alpha === "cut" ? `  if (a < ${v(SURFACE.cut)}) discard;` : ""}
  vec3 c = ${has[0] ? `texture(map0, ${flow(0)}).rgb` : "vec3(1.0)"};
  float mask = ${has[2] ? "texture(map2, uv).r" : "1.0"};
  ${s.particle_first ? tinted(particle) : ""}
${s.levels ? `  c = (c - mean) * ${v(12)} + mean;
  vec3 share = vec3(0.2125, 0.7154, 0.0721) * max(c, vec3(0.0));
  float grey = dot(share, max(c, vec3(0.0))) / max(share.r + share.g + share.b, 1e-6);
  c = max((grey + (c - grey) * ${v(13)}) * ${v(14)}, vec3(0.0));` : ""}
  c = mix(c, vec3(dot(vec4(c, 1.0), vec4(${v3(0)}, ${v(3)})), dot(vec4(c, 1.0), vec4(${v3(4)}, ${v(7)})), dot(vec4(c, 1.0), vec4(${v3(8)}, ${v(11)}))), ${tint});
  ${s.particle_first ? "" : tinted(particle)}
${details ? `  vec3 detail = texture(map5, ${placed(SURFACE.detailFlow, lies(s, 5))}).rgb * ${v3(SURFACE.detailTint)};
  float much = ${v(SURFACE.detail)}${has[6] ? ` * texture(map6, ${flow(0)}).r` : ""};` : ""}
  vec3 bare = c;
${details && s.details === 0 ? "  c += detail * much;" : details && s.details === 2 ? "  c *= 1.0 + much * (2.0 * detail - 1.0);" : ""}
${outline ? `  c = mix(c, ${DARK}, ${DARKER});` : ""}
${s.glows ? `  float where = ${has[3] ? `texture(map3, ${flow(3, lies(s, 3))}).r` : "1.0"}, scale = ${v(SURFACE.glow)};
  vec3 glow = ${v3(SURFACE.glowTint)} * mix(vec3(1.0), bare, ${v(SURFACE.share)})${details && s.details === 1 ? " + detail * much" : ""};
  float edge = pow(max(dot(toEye, n), 0.0), ${v(SURFACE.exponent)}), wide = ${v(SURFACE.range + 1)} - ${v(SURFACE.range)};
  edge = clamp((edge - ${v(SURFACE.range)}) / (wide == 0.0 ? 1e-6 : wide), 0.0, 1.0);
  vec3 inner = mix(${v3(SURFACE.edgeTint)}, vec3(1.0), edge);
  glow *= inner;
  c *= mix(vec3(1.0), inner, where);
  c = mix(c, glow, clamp(scale, 0.0, 1.0) * where);` : ""}
  vec3 rgb = ${s.lit ? `c * (light * (0.6 + 0.4 * n.z) + lamps(at, n))${s.glows ? " + c * scale * where" : ""}` : `c${s.additive ? ` * ${v(SURFACE.gain)}` : ""}`};
${s.alpha === "blend" ? `  a = clamp(a * ${v(SURFACE.opacity)}, 0.0, 1.0);
  shown = vec4(min(max(rgb, 0.0) * a, 65000.0), ${s.additive ? "0.0" : "a"});` : veil ? "  shown = vec4(min(max(rgb, 0.0) * by.a, 65000.0), by.a);" : "  shown = vec4(min(max(rgb, 0.0), 65000.0), 1.0);"}
${apart && among && !clear ? "  if (elsewhere()) discard;\n" : ""}${apart && clear ? "  // It hides others wherever it goes.\n  if (elsewhere()) shown = vec4(0.0);\n" : ""}}`;
}

/** Where a camera of the game's space stands. */
export type View = { clip: THREE.Matrix4; eye: THREE.Vector3 };

type Pictures = (texture: number, srgb: boolean) => THREE.Texture | null;

/** The material of a surface; `picture` gives a texture of the effect. */
export function surfaceMaterial(s: Surface, vertexShader: string | null, picture: Pictures, lamps: LampUniforms, { first = false, veil = false, among = false, apart = true, outline = false } = {}): THREE.RawShaderMaterial {
  const maps = s.textures.map((t, i) => (t == null ? null : picture(t, i === 0 || i === 5)));
  const has = maps.map(Boolean);
  const blend = veil || s.alpha === "blend";
  const material = new THREE.RawShaderMaterial({
    glslVersion: THREE.GLSL3,
    uniforms: {
      ...lamps,
      time: { value: 0 },
      ...Object.fromEntries(maps.map((value, i) => [`map${i}`, { value }])),
      s: { value: new Float32Array(Math.ceil(SURFACE_VALUES / 4) * 4) },
      rows: { value: new Float32Array(12) },
      bones: { value: null },
      first: { value: -1 },
      particle: { value: new THREE.Vector4() },
      lies: { value: new THREE.Vector4() },
      clip: { value: new THREE.Matrix4() },
      eye: { value: new THREE.Vector3() },
      light: { value: new THREE.Vector3(1, 1, 1) },
      mean: { value: new THREE.Vector3(...s.mean) },
    },
    vertexShader: vertexShader ?? modelVertex(s, has, outline),
    fragmentShader: surfaceFragment(s, has, { veil, among, apart, outline }),
    side: s.both_sides ? THREE.DoubleSide : THREE.FrontSide,
    // What hides others is otherwise drawn before every sprite.
    transparent: blend || among,
    depthWrite: first || (!veil && !s.keeps_depth),
    colorWrite: !first,
    ...(!blend && { blending: THREE.NoBlending }),
    ...(blend && { blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor, blendSrcAlpha: THREE.OneFactor, blendDstAlpha: THREE.OneMinusSrcAlphaFactor }),
  });
  if (outline) line(material, !!s.outline?.solid);
  return material;
}

/** Drawn after all that hides others, and part of the scene. */
function line(m: THREE.RawShaderMaterial, solid: boolean) {
  delete m.uniforms.part;
  Object.assign(m, { side: THREE.BackSide, transparent: true, depthWrite: false });
  // Each point is darkened once.
  if (solid) Object.assign(m, {
    blending: THREE.CustomBlending, blendSrc: THREE.ZeroFactor, blendDst: THREE.SrcColorFactor, blendSrcAlpha: THREE.ZeroFactor, blendDstAlpha: THREE.OneFactor,
    stencilWrite: true, stencilRef: 16, stencilFuncMask: 16, stencilWriteMask: 16, stencilFunc: THREE.NotEqualStencilFunc, stencilZPass: THREE.ReplaceStencilOp,
  });
}

const values = (m: THREE.RawShaderMaterial, from: Float32Array) => (m.uniforms.s.value as Float32Array).set(from);

/** What a renderer draws, and its turn among the sprites, which not every model takes. */
export type Turned = Pick<ModelBatch, "items" | "bones"> & { turn: number };

/** The outlines of models. */
export const OUTLINES = { lit: 0.5, solid: 0.6 } as const;
/** Drawn after what hides others: sprites that multiply, models that begin farther away than the sprites, cables, the sprites in
 * their turns, nearer models. */
export const [UNDER, BEHIND, CABLES, TURNS, BEFORE] = [1, 2, 3, 4, 1e6];

type Shown = { item: Item; surface: Surface; turn: number; first: number };
type Dress = { color: THREE.RawShaderMaterial; depth: THREE.RawShaderMaterial | null; veil: THREE.RawShaderMaterial | null; among: THREE.RawShaderMaterial | null; outline: THREE.RawShaderMaterial | null };
const worn = (d: Dress) => [d.color, d.depth, d.veil, d.among, d.outline].filter((m) => m != null);
const PLACE = new THREE.Matrix4();
const fades = (i: Item) => i.tint[3] < 1;
const isClear = ({ item, surface }: Shown) => fades(item) || surface.alpha === "blend";

/** Every model of the effect, one draw call for each piece of each particle. */
export class Statues {
  readonly group = new THREE.Group();
  private pieces: (THREE.BufferGeometry | null)[][];
  private boxes: THREE.Box3[];
  private surfaces: Surface[];
  private dress: Dress[];
  private pool: THREE.Mesh<THREE.BufferGeometry, THREE.RawShaderMaterial>[] = [];
  private items: Shown[] = [];
  /** Every moved bone of a frame. */
  private bones: THREE.DataTexture | null = null;

  constructor(models: (PiecePacket[] | null)[], surfaces: Surface[], picture: Pictures, lamps: LampUniforms) {
    this.surfaces = surfaces;
    this.pieces = models.map((m) => (m ?? []).map((p) => {
      if (!p.faces.length) return null;
      const g = new THREE.BufferGeometry();
      g.setAttribute("position", new THREE.BufferAttribute(p.places, 3));
      g.setAttribute("normal", new THREE.BufferAttribute(p.normals, 3));
      const uv0 = new THREE.BufferAttribute(p.uvs, 2);
      g.setAttribute("uv0", uv0);
      g.setAttribute("uv1", p.seconds === p.uvs ? uv0 : new THREE.BufferAttribute(p.seconds, 2));
      g.setAttribute("color", new THREE.BufferAttribute(p.colors, 4, true));
      if (p.held) {
        g.setAttribute("joints", new THREE.BufferAttribute(p.held.bones, 4));
        g.setAttribute("weights", new THREE.BufferAttribute(p.held.weights, 4, true));
      }
      g.setIndex(new THREE.BufferAttribute(p.faces, 1));
      return g;
    }));
    this.boxes = models.map((m) => (m ?? []).reduce((b, p) => b.union(new THREE.Box3().setFromArray(p.places)), new THREE.Box3()));
    this.dress = surfaces.map((s) => ({ color: surfaceMaterial(s, null, picture, lamps), depth: s.depth_first ? surfaceMaterial(s, null, picture, lamps, { first: true }) : null, veil: s.alpha === "blend" ? null : surfaceMaterial(s, null, picture, lamps, { veil: true }), among: s.alpha === "blend" ? null : surfaceMaterial(s, null, picture, lamps, { among: true }), outline: s.outline ? surfaceMaterial(s, null, picture, lamps, { outline: true }) : null }));
    this.group.matrixWorldAutoUpdate = false;
  }

  light(by: readonly [number, number, number]) {
    for (const m of this.dress.flatMap(worn)) m.uniforms.light.value.set(...by);
  }

  /** `time`: seconds into the effect. */
  show(all: Turned[], time = 0) {
    for (const m of this.dress.flatMap(worn)) m.uniforms.time.value = time;
    let before = 0;
    const starts = all.map(({ bones }) => (before += bones.length / BONE_VALUES) - bones.length / BONE_VALUES);
    this.items = all.flatMap(({ items, turn }, n) => items.flatMap((item) => {
      const [surface, piece] = [this.surfaces[item.surface], this.pieces[item.model]?.[item.piece]];
      return surface && piece ? [{ item, surface, turn, first: item.bones && piece.hasAttribute("joints") ? starts[n] + item.bones - 1 : -1 }] : [];
    }));
    if (before) this.move(all, before);
  }

  private move(all: Turned[], count: number) {
    const lines = Math.ceil(count / BONES_ACROSS);
    if (!this.bones || this.bones.image.height < lines) {
      this.bones?.dispose();
      this.bones = new THREE.DataTexture(new Float32Array(lines * BONES_ACROSS * ROWS), BONES_ACROSS * 3, lines, THREE.RGBAFormat, THREE.FloatType);
      for (const m of this.dress.flatMap(worn)) m.uniforms.bones.value = this.bones;
    }
    let at = 0;
    for (const { bones } of all) {
      boneRows(bones, this.bones.image.data as unknown as Float32Array, at);
      at += (bones.length / BONE_VALUES) * ROWS;
    }
    this.bones.needsUpdate = true;
  }

  /** `sprites`: how far they count as being. The game compares it with where the box of a model begins. */
  place({ clip, eye }: View, sprites = Infinity) {
    const near = ({ item: { model, matrix: m } }: Shown) => this.boxes[model].clone().applyMatrix4(PLACE.set(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9], m[10], m[11], 0, 0, 0, 1)).distanceToPoint(eye);
    const [inTurn, rest] = [this.items.filter((i) => i.item.in_turn), this.items.filter((i) => !i.item.in_turn)];
    const [solid, apart] = [rest.filter((i) => !isClear(i)), rest.filter(isClear).map((i) => ({ ...i, far: near(i) }))];
    apart.sort((a, b) => b.far - a.far);
    let used = 0;
    const put = (order: number, { item, first }: Shown) => {
      const { color, depth, veil, among } = this.dress[item.surface];
      if (depth) this.draw(used++, order, item, first, depth);
      this.draw(used++, order, item, first, (fades(item) && veil) || (item.in_turn && among) || color);
    };
    solid.forEach((i) => put(0, i));
    for (const i of solid) {
      const { outline } = this.dress[i.item.surface];
      if (outline) this.draw(used++, i.surface.outline!.solid ? OUTLINES.solid : OUTLINES.lit, i.item, i.first, outline);
    }
    inTurn.forEach((i) => put(TURNS + i.turn, i));
    apart.forEach((i) => put(i.far > sprites ? BEHIND : BEFORE, i));
    this.pool.forEach((m, i) => (m.visible = i < used));
    for (const m of this.dress.flatMap(worn)) {
      m.uniforms.clip.value.copy(clip);
      m.uniforms.eye.value.copy(eye);
    }
  }

  private draw(at: number, order: number, item: Item, first: number, material: THREE.RawShaderMaterial) {
    let mesh = this.pool[at];
    if (!mesh) {
      mesh = this.pool[at] = new THREE.Mesh(this.pieces[item.model][item.piece]!, material);
      Object.assign(mesh, { frustumCulled: false, matrixAutoUpdate: false, matrixWorldAutoUpdate: false });
      this.group.add(mesh);
    }
    mesh.geometry = this.pieces[item.model][item.piece]!;
    mesh.material = material;
    mesh.renderOrder = order;
    // One that is turned inside out shows its other side.
    const [a, b, c, , d, e, f, , g, h, i] = item.matrix;
    mesh.matrixWorld.makeScale(a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g) < 0 ? -1 : 1, 1, 1);
    mesh.onBeforeRender = () => {
      values(material, item.values);
      (material.uniforms.rows.value as Float32Array).set(item.matrix);
      material.uniforms.particle.value.fromArray(item.tint);
      material.uniforms.first.value = first;
      material.uniformsNeedUpdate = true;
    };
  }

  dispose() {
    this.group.clear();
    this.pieces.flat().forEach((g) => g?.dispose());
    this.bones?.dispose();
    this.dress.flatMap(worn).forEach((m) => m.dispose());
  }
}

/** Steps of a segment's curve, and corners round the tube when the file sets none. */
const [STEPS, SIDES] = [16, 16];

function tube(sides: number): THREE.InstancedBufferGeometry {
  const g = new THREE.InstancedBufferGeometry();
  const corners = Array.from({ length: (STEPS + 1) * (sides + 1) }, (_, i) => [(i % (sides + 1)) / sides, Math.floor(i / (sides + 1)) / STEPS]).flat();
  const faces = Array.from({ length: STEPS * sides }, (_, i) => {
    const a = Math.floor(i / sides) * (sides + 1) + (i % sides);
    return [a, a + 1, a + sides + 1, a + 1, a + sides + 2, a + sides + 1];
  }).flat();
  g.setAttribute("corner", new THREE.BufferAttribute(new Float32Array(corners), 2));
  g.setIndex(faces);
  g.instanceCount = 0;
  return g;
}

/** One cable renderer. */
export class Cable {
  readonly info: RendererInfo;
  readonly mesh: THREE.Mesh<THREE.InstancedBufferGeometry, THREE.RawShaderMaterial>;

  constructor(info: RendererInfo, surface: Surface, picture: Pictures, lamps: LampUniforms) {
    this.info = info;
    this.mesh = new THREE.Mesh(tube(Math.min(Math.max(info.sides ?? SIDES, 3), 64)), surfaceMaterial(surface, CABLE_VERTEX, picture, lamps, { apart: false }));
    this.mesh.frustumCulled = false;
    this.mesh.material.userData.inScene = true;
  }

  light(by: readonly [number, number, number]) {
    this.mesh.material.uniforms.light.value.set(...by);
  }

  show(b: CableBatch | null) {
    const g = this.mesh.geometry;
    g.instanceCount = b?.count ?? 0;
    if (!b?.count) return;
    const u = this.mesh.material.uniforms;
    values(this.mesh.material, b.values);
    u.lies.value.fromArray(b.lies);
    // Else the old buffers stay on the graphics card.
    g.dispose();
    const [floats, bytes] = [new THREE.InstancedInterleavedBuffer(b.floats, STRIP.floats), new THREE.InstancedInterleavedBuffer(b.bytes, STRIP.floats * 4)];
    for (const [name, size, at] of [["flow", 4, 4], ["p0", 4, 9], ["p1", 4, 13], ["p2", 4, 17], ["p3", 4, 21], ["rest", 4, 25], ["normal", 3, 31], ["normal1", 3, 34]] as const)
      g.setAttribute(name, new THREE.InterleavedBufferAttribute(floats, size, at));
    [["color", 8], ["color1", 29]].forEach(([name, at]) => g.setAttribute(name as string, new THREE.InterleavedBufferAttribute(bytes, 4, (at as number) * 4, true)));
  }

  place({ clip, eye }: View) {
    this.mesh.material.uniforms.clip.value.copy(clip);
    this.mesh.material.uniforms.eye.value.copy(eye);
  }

  dispose() {
    this.mesh.geometry.dispose();
    this.mesh.material.dispose();
  }
}
