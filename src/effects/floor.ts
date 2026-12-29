// What an effect's lights and decals do to the floor and to the hero.
import * as THREE from "three";
import type { Decal } from "./info";
import type { Mark } from "./packet.ts";
import { LAMPS, LAMP_LIMIT, type LampUniforms } from "./shaders.ts";
import type { View } from "./solids.ts";

/** How much light the floor and the hero give back; the stage has no colour of its own. */
const GIVES = 0.18;

const PLANE = `precision highp float;
in vec2 corner;
uniform mat4 clip;
uniform vec4 box; // middle and reach
out vec3 at;
void main() {
  at = vec3(box.xy + box.w * corner, 0.0);
  gl_Position = clip * vec4(at, 1.0);
}`;

const LIT = `precision highp float;
in vec3 at;
out vec4 shown;
${LAMPS}
void main() { shown = vec4(min(lamps(at, vec3(0.0, 0.0, 1.0)) * ${GIVES}, 65000.0), 0.0); }`;

/** The picture repeats from the middle of the box; a row of the box is as long as one over its size. */
const tiled = (d: Decal) => d.tile.map((t, i) => (t > 0 ? `  uv[${i}] = (uv[${i}] - 0.5) / (length(rows[${i}].xyz) * ${t.toFixed(4)}) + 0.5;\n` : "")).join("");

const MARK = (d: Decal, has: readonly boolean[]) => `precision highp float;
in vec3 at;
out vec4 shown;
uniform sampler2D map0, map1;
uniform vec3 light;
uniform vec4 box, rows[3], tint, first, last;
${LAMPS}
void main() {
  vec3 q = vec3(dot(rows[0], vec4(at, 1.0)), dot(rows[1], vec4(at, 1.0)), dot(rows[2], vec4(at, 1.0))) + 0.5;
  if (any(lessThan(q, vec3(0.0))) || any(greaterThan(q, vec3(1.0)))) discard;
  vec2 uv = vec2(q.x, ${d.upright ? "q.y" : "1.0 - q.y"});
${tiled(d)}  float a = tint.a;
  if (last.z > 0.0) a *= 1.0 - clamp(-4.0 * (normalize(box.xyz - at + vec3(0.0, 0.0, 1e-4)).z + 0.05), 0.0, 1.0);
  if (first.y > 0.0) a *= smoothstep(0.0, 1.0, min(min(min(q.x, 1.0 - q.x), min(q.y, 1.0 - q.y)), min(q.z, 1.0 - q.z)) / first.y);
  vec4 t = ${has[0] ? "texture(map0, uv)" : "vec4(1.0)"};
  a = first.z > 0.5 ? min((a + t.a - 1.0) / max(first.w, 1e-4), 1.0) : t.a * a;
  if (a < 1.0 / 255.0) discard;
  vec3 c = t.rgb * tint.rgb;
  c = mix(c, vec3(dot(c, vec3(0.2125, 0.7154, 0.0721))), last.w);
  float wide = a * last.x;
  vec3 falls = light + lamps(at, vec3(0.0, 0.0, 1.0));
  vec3 glow = c * ${has[1] ? "texture(map1, uv).r" : "0.0"} * first.x * a * last.y;
  shown = ${d.multiplies ? `vec4(min(glow, 65000.0), wide * (1.0 - clamp(dot(c, vec3(1.0 / 3.0)), 0.0, 1.0)))` : "vec4(min(c * falls * wide + glow, 65000.0), wide)"};
}`;

const over = { transparent: true, depthWrite: false, side: THREE.DoubleSide, blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor, blendSrcAlpha: THREE.OneFactor, blendDstAlpha: THREE.OneFactor } as const;

function square(): THREE.BufferGeometry {
  const g = new THREE.BufferGeometry();
  g.setAttribute("corner", new THREE.BufferAttribute(new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), 2));
  g.setIndex([0, 1, 2, 2, 1, 3]);
  return g;
}

/** Decals and light on the floor, drawn before all else. */
export class Floor {
  readonly group = new THREE.Group();
  private shape = square();
  private lit: THREE.Mesh<THREE.BufferGeometry, THREE.RawShaderMaterial>;
  private paints: THREE.RawShaderMaterial[] = [];
  private pool: THREE.Mesh<THREE.BufferGeometry, THREE.RawShaderMaterial>[] = [];
  private marks: Mark[] = [];
  private lamps: LampUniforms;

  constructor(lamps: LampUniforms) {
    this.lamps = lamps;
    this.lit = this.mesh(this.material(LIT, {}));
    this.lit.visible = false;
  }

  private material(fragmentShader: string, more: Record<string, THREE.IUniform>) {
    return new THREE.RawShaderMaterial({ glslVersion: THREE.GLSL3, vertexShader: PLANE, fragmentShader, uniforms: { clip: { value: new THREE.Matrix4() }, box: { value: new THREE.Vector4() }, ...this.lamps, ...more }, ...over });
  }

  private mesh(m: THREE.RawShaderMaterial) {
    const mesh = new THREE.Mesh(this.shape, m);
    mesh.frustumCulled = false;
    this.group.add(mesh);
    return mesh;
  }

  load(decals: Decal[], picture: (texture: number, srgb: boolean) => THREE.Texture | null) {
    this.clear();
    this.paints = decals.map((d) => {
      const maps = d.textures.map((t, i) => (t == null ? null : picture(t, i === 0)));
      return this.material(MARK(d, maps.map(Boolean)), {
        map0: { value: maps[0] },
        map1: { value: maps[1] },
        light: { value: new THREE.Vector3(1, 1, 1) },
        rows: { value: new Float32Array(12) },
        tint: { value: new THREE.Vector4() },
        first: { value: new THREE.Vector4() },
        last: { value: new THREE.Vector4() },
      });
    });
  }

  light(by: readonly [number, number, number]) {
    for (const p of this.paints) p.uniforms.light.value.set(...by);
  }

  show(marks: Mark[]) {
    this.marks = marks.filter((m) => this.paints[m.decal] && Math.abs(m.values[2]) < m.values[3]);
  }

  place({ clip }: View) {
    this.marks.forEach(({ decal, values: v }, i) => {
      const [mesh, material] = [(this.pool[i] ??= this.mesh(this.paints[decal])), this.paints[decal]];
      mesh.material = material;
      mesh.onBeforeRender = () => {
        const u = material.uniforms;
        u.box.value.fromArray(v);
        (u.rows.value as Float32Array).set(v.subarray(4, 16));
        [u.tint, u.first, u.last].forEach((to, k) => to.value.fromArray(v, 16 + k * 4));
        material.uniformsNeedUpdate = true;
      };
    });
    this.pool.forEach((m, i) => (m.visible = i < this.marks.length));
    const { lampAt, lampLine, lampCount } = this.lamps;
    // As far as the lights reach.
    const reach = Array.from({ length: lampCount.value }, (_, i) => Math.hypot(lampAt.value[i * 4], lampAt.value[i * 4 + 1]) + lampAt.value[i * 4 + 3] + Math.hypot(...lampLine.value.subarray(i * 4, i * 4 + 3)));
    this.lit.visible = reach.length > 0;
    this.lit.material.uniforms.box.value.set(0, 0, 0, Math.max(0, ...reach));
    for (const m of [this.lit.material, ...this.paints]) m.uniforms.clip.value.copy(clip);
  }

  clear() {
    this.pool.forEach((m) => m.removeFromParent());
    this.pool = [];
    this.marks = [];
    this.paints.forEach((p) => p.dispose());
    this.paints = [];
    this.lit.visible = false;
  }

  dispose() {
    this.clear();
    this.lit.material.dispose();
    this.shape.dispose();
  }
}

/** A hero that is hardly seen, but takes the light of the effect. `inch`: how long one is on the page. */
export function shade(lamps: LampUniforms, inch: number): THREE.ShaderMaterial {
  return new THREE.ShaderMaterial({
    glslVersion: THREE.GLSL3,
    uniforms: { ...lamps, color: { value: new THREE.Color(0x8f86b0) } },
    vertexShader: `out vec3 at, faces;
#include <skinning_pars_vertex>
void main() {
  #include <beginnormal_vertex>
  #include <begin_vertex>
  #include <skinbase_vertex>
  #include <skinnormal_vertex>
  #include <skinning_vertex>
  vec4 p = modelMatrix * vec4(transformed, 1.0);
  at = p.zxy / ${inch.toFixed(4)};
  faces = (mat3(modelMatrix) * objectNormal).zxy;
  gl_Position = projectionMatrix * viewMatrix * p;
}`,
    fragmentShader: `in vec3 at, faces;
out vec4 shown;
uniform vec3 color;
${LAMPS}
void main() { shown = vec4(color * 0.045 + min(lamps(at, normalize(faces)) * ${GIVES}, 65000.0), 0.045); }`,
    ...over,
    side: THREE.FrontSide,
  });
}

/** The share of its range where a standard light is as strong as its own rule says. */
const MATCH = 0.15;

/** The game draws a standard light as one that fades with the square of the distance. */
function asDrawn(l: Float32Array): { l: Float32Array; tangent: [number, number] } {
  const [c, a, q] = l.subarray(7, 10);
  if (c === 0 && a === 0 && q === 1) return { l, tangent: [0, 0] };
  const at = l[3] * MATCH || 100;
  const out = l.slice();
  for (let i = 4; i < 7; i++) out[i] *= (at * at) / Math.max(c + at * (a + at * q), 1e-6);
  out[15] = l[3] * 0.75;
  const tan = (cos: number) => Math.sqrt(1 - cos * cos) / Math.max(cos, 1e-3);
  return { l: out, tangent: l[14] < -1.5 ? [0, 0] : [1 / Math.max(tan(l[14]), 1e-3), tan(l[13]) / Math.max(tan(l[14]), 1e-3)] };
}

/** The lights of a frame, the strongest first when there are too many. Each is `LAMP_VALUES` numbers. */
export function setLamps(u: LampUniforms, lamps: Float32Array[]) {
  const drawn = lamps.map(asDrawn);
  const strength = ({ l }: { l: Float32Array }) => Math.max(l[4], l[5], l[6]) * l[3];
  const used = (drawn.length > LAMP_LIMIT ? drawn.sort((a, b) => strength(b) - strength(a)) : drawn).slice(0, LAMP_LIMIT);
  u.lampCount.value = used.length;
  used.forEach(({ l, tangent }, i) => {
    u.lampAt.value.set(l.subarray(0, 4), i * 4);
    u.lampColor.value.set([l[4], l[5], l[6], l[13]], i * 4);
    u.lampFades.value.set([l[14], ...tangent, 0], i * 4);
    u.lampWay.value.set([l[10], l[11], l[12], l[15]], i * 4);
    u.lampLine.value.set(l.subarray(16, 19), i * 4);
  });
}
