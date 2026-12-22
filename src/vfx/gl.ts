// GPU (WebGL 2) renderer for the effect preview. It draws the same simulation as the 2D
// renderer, but the way the game does it more closely: a perspective camera, colors in HDR
// (overbright glow is not clipped), tone mapping, bloom from the brightest pixels, a floor that
// hides what is below it and is lit by the effect's lights, and smoke that fades into the floor.
import type { SheetSequence } from "../types";
import type { Rgb } from "./color";
import { frameAt, type Frame } from "./sheet";
import type { Look, Sim, V3 } from "./sim";

/** A layer's picture: the texture (with any gradient / extra layers already applied) and its sprite sheet. */
export type Sprite = { img: HTMLCanvasElement; sheet: SheetSequence[] | null };

export type GlLayer = { sim: Sim; sprite: Sprite };
export type GlOptions = {
  compare: boolean;
  zoom: number;
  yaw: number; // degrees
  pitch: number; // degrees
  extent: { h: number; up: number; down: number };
  /** Applied to a particle's color (0..255) in the recolored view. */
  recolor: (c: Rgb, age01: number) => Rgb;
  /** Drawn in the recolored view instead, as they are. */
  edited?: GlLayer[] | null;
};

// ---------------------------------------------------------------------------------------------
// small vector / matrix helpers (column-major matrices, as WebGL wants)

type M4 = Float32Array;
const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const add = (a: V3, b: V3): V3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const mul = (a: V3, k: number): V3 => [a[0] * k, a[1] * k, a[2] * k];
const dot = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (v: V3): V3 => {
  const l = Math.hypot(v[0], v[1], v[2]);
  return l > 1e-9 ? [v[0] / l, v[1] / l, v[2] / l] : [0, 0, 1];
};

function perspective(fovy: number, aspect: number, near: number, far: number): M4 {
  const f = 1 / Math.tan(fovy / 2), nf = 1 / (near - far);
  return new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) * nf, -1, 0, 0, 2 * far * near * nf, 0]);
}

function lookAt(eye: V3, target: V3, up: V3): { m: M4; right: V3; up: V3; fwd: V3 } {
  const f = unit(sub(target, eye)), s = unit(cross(f, up)), u = cross(s, f);
  const m = new Float32Array([s[0], u[0], -f[0], 0, s[1], u[1], -f[1], 0, s[2], u[2], -f[2], 0, -dot(s, eye), -dot(u, eye), dot(f, eye), 1]);
  return { m, right: s, up: u, fwd: f };
}

function mmul(a: M4, b: M4): M4 {
  const o = new Float32Array(16);
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) {
    let s = 0;
    for (let k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k];
    o[c * 4 + r] = s;
  }
  return o;
}

const lin = (c: number) => Math.pow(Math.max(0, c) / 255, 2.2);

// ---------------------------------------------------------------------------------------------
// shaders

const PARTICLE_VS = `#version 300 es
layout(location=0) in vec3 aPos; layout(location=1) in vec2 aUv; layout(location=2) in vec4 aCol; layout(location=3) in float aSoft;
uniform mat4 uVP;
out vec2 vUv; out vec4 vCol; out float vSoft; out vec3 vW;
void main() { gl_Position = uVP * vec4(aPos, 1.0); vUv = aUv; vCol = aCol; vSoft = aSoft; vW = aPos; }`;

const PARTICLE_FS = `#version 300 es
precision highp float;
uniform sampler2D uTex; uniform float uGround; uniform vec3 uEye;
in vec2 vUv; in vec4 vCol; in float vSoft; in vec3 vW;
out vec4 o;
void main() {
  // The floor hides what is below it.
  if (uGround > 0.5 && vW.z < -0.5) discard;
  vec4 t = texture(uTex, vUv);
  vec3 c = pow(t.rgb, vec3(2.2)) * vCol.rgb;
  float a = t.a * vCol.a;
  // Soft particles: fade where a sprite comes close to the floor behind it (along the view ray),
  // instead of a hard cut where it goes into the ground.
  if (uGround > 0.5 && vSoft > 0.0 && vW.z < uEye.z) {
    vec3 d = vW - uEye;
    float behind = length(d) * (vW.z / (uEye.z - vW.z));
    a *= clamp(behind / vSoft, 0.0, 1.0);
  }
  o = vec4(c, a);
}`;

const FLOOR_VS = `#version 300 es
layout(location=0) in vec3 aPos;
uniform mat4 uVP; out vec3 vW;
void main() { gl_Position = uVP * vec4(aPos, 1.0); vW = aPos; }`;

const FLOOR_FS = `#version 300 es
precision highp float;
uniform vec4 uL[8]; uniform vec3 uLc[8]; uniform int uN; uniform float uStep; uniform float uFar; uniform vec3 uSky;
in vec3 vW; out vec4 o;
void main() {
  vec3 base = vec3(0.034, 0.037, 0.044);
  vec2 q = vW.xy / uStep;
  vec2 g = abs(fract(q - 0.5) - 0.5) / fwidth(q);
  float line = 1.0 - min(min(g.x, g.y), 1.0);
  float r = length(vW.xy);
  vec3 col = base * (1.0 + 0.35 * line * (1.0 - smoothstep(uFar * 0.15, uFar * 0.45, r)));
  for (int i = 0; i < 8; i++) {
    if (i >= uN) break;
    vec3 d = uL[i].xyz - vW;
    float dist = max(length(d), 1.0);
    float x = dist / uL[i].w;
    // Windowed inverse-square falloff: bright near the light, gone at its radius.
    float att = pow(clamp(1.0 - x, 0.0, 1.0), 2.0) / (1.0 + 16.0 * x * x);
    float ndl = clamp(d.z / dist + 0.35, 0.0, 1.0);
    col += base * uLc[i] * att * ndl * 2.5;
  }
  col = mix(col, uSky, smoothstep(uFar * 0.35, uFar, r));
  o = vec4(col, 1.0);
}`;

const FULL_VS = `#version 300 es
out vec2 vUv;
void main() { vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2); vUv = p; gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0); }`;

const BRIGHT_FS = `#version 300 es
precision highp float;
uniform sampler2D uTex; in vec2 vUv; out vec4 o;
void main() {
  vec3 c = texture(uTex, vUv).rgb;
  float m = max(c.r, max(c.g, c.b));
  o = vec4(c * (max(m - 0.7, 0.0) / max(m, 1e-4)), 1.0);
}`;

const BLUR_FS = `#version 300 es
precision highp float;
uniform sampler2D uTex; uniform vec2 uDir; in vec2 vUv; out vec4 o;
void main() {
  vec3 s = texture(uTex, vUv).rgb * 0.227;
  s += texture(uTex, vUv + uDir * 1.385).rgb * 0.316; s += texture(uTex, vUv - uDir * 1.385).rgb * 0.316;
  s += texture(uTex, vUv + uDir * 3.231).rgb * 0.070; s += texture(uTex, vUv - uDir * 3.231).rgb * 0.070;
  o = vec4(s, 1.0);
}`;

const FINAL_FS = `#version 300 es
precision highp float;
uniform sampler2D uHdr; uniform sampler2D uB1; uniform sampler2D uB2; uniform float uSplit; uniform vec2 uSize;
in vec2 vUv; out vec4 o;
vec3 aces(vec3 x) { return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0); }
void main() {
  vec3 c = texture(uHdr, vUv).rgb + texture(uB1, vUv).rgb * 0.55 + texture(uB2, vUv).rgb * 0.45;
  c = pow(aces(c * 1.15), vec3(1.0 / 2.2));
  if (uSplit > 0.5 && abs(vUv.x * uSize.x - uSize.x * 0.5) < 0.75) c = vec3(0.165, 0.18, 0.21);
  o = vec4(c, 1.0);
}`;

function compile(gl: WebGL2RenderingContext, vs: string, fs: string): WebGLProgram {
  const mk = (type: number, src: string) => {
    const s = gl.createShader(type)!;
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? "shader error");
    return s;
  };
  const p = gl.createProgram()!;
  gl.attachShader(p, mk(gl.VERTEX_SHADER, vs));
  gl.attachShader(p, mk(gl.FRAGMENT_SHADER, fs));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) ?? "link error");
  return p;
}

type Target = { fb: WebGLFramebuffer; tex: WebGLTexture; w: number; h: number };

const FLOATS = 10; // pos3 uv2 col4 soft1
const MAX_QUADS = 16384;

export class GlView {
  private gl: WebGL2RenderingContext;
  private particle: WebGLProgram;
  private floor: WebGLProgram;
  private bright: WebGLProgram;
  private blur: WebGLProgram;
  private final: WebGLProgram;
  private vbo: WebGLBuffer;
  private ibo: WebGLBuffer;
  private vao: WebGLVertexArrayObject;
  private floorVao: WebGLVertexArrayObject;
  private floorVbo: WebGLBuffer;
  private emptyVao: WebGLVertexArrayObject;
  private data = new Float32Array(MAX_QUADS * 4 * FLOATS);
  private textures = new WeakMap<Sprite, WebGLTexture>();
  private hdr!: Target;
  private half: Target[] = [];
  private quarter: Target[] = [];
  private w = 0;
  private h = 0;

  /** Throws when WebGL 2 or float render targets are not available (use the 2D renderer then). */
  constructor(canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2", { antialias: true, alpha: false, premultipliedAlpha: false });
    if (!gl) throw new Error("WebGL 2 is not available");
    if (!gl.getExtension("EXT_color_buffer_float")) throw new Error("float render targets are not available");
    this.gl = gl;
    this.particle = compile(gl, PARTICLE_VS, PARTICLE_FS);
    this.floor = compile(gl, FLOOR_VS, FLOOR_FS);
    this.bright = compile(gl, FULL_VS, BRIGHT_FS);
    this.blur = compile(gl, FULL_VS, BLUR_FS);
    this.final = compile(gl, FULL_VS, FINAL_FS);

    this.vao = gl.createVertexArray()!;
    gl.bindVertexArray(this.vao);
    this.vbo = gl.createBuffer()!;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.vbo);
    gl.bufferData(gl.ARRAY_BUFFER, this.data.byteLength, gl.DYNAMIC_DRAW);
    const st = FLOATS * 4;
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, st, 0);
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 2, gl.FLOAT, false, st, 12);
    gl.enableVertexAttribArray(2);
    gl.vertexAttribPointer(2, 4, gl.FLOAT, false, st, 20);
    gl.enableVertexAttribArray(3);
    gl.vertexAttribPointer(3, 1, gl.FLOAT, false, st, 36);
    const idx = new Uint16Array(MAX_QUADS * 6);
    // 16-bit indices reach 65536 vertices: quads are drawn in chunks of 16384 (= 65536 / 4).
    for (let q = 0; q < MAX_QUADS; q++) idx.set([q * 4, q * 4 + 1, q * 4 + 2, q * 4, q * 4 + 2, q * 4 + 3], q * 6);
    this.ibo = gl.createBuffer()!;
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.ibo);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, idx, gl.STATIC_DRAW);

    this.floorVao = gl.createVertexArray()!;
    gl.bindVertexArray(this.floorVao);
    this.floorVbo = gl.createBuffer()!;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.floorVbo);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 12, 0);
    this.emptyVao = gl.createVertexArray()!;
    gl.bindVertexArray(null);
  }

  private target(w: number, h: number): Target {
    const gl = this.gl;
    const tex = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, w, h, 0, gl.RGBA, gl.HALF_FLOAT, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    const fb = gl.createFramebuffer()!;
    gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
    return { fb, tex, w, h };
  }

  private size(w: number, h: number) {
    if (w === this.w && h === this.h) return;
    this.w = w;
    this.h = h;
    this.hdr = this.target(w, h);
    const hw = Math.max(1, w >> 1), hh = Math.max(1, h >> 1), qw = Math.max(1, w >> 2), qh = Math.max(1, h >> 2);
    this.half = [this.target(hw, hh), this.target(hw, hh)];
    this.quarter = [this.target(qw, qh), this.target(qw, qh)];
  }

  private texture(sp: Sprite): WebGLTexture {
    let t = this.textures.get(sp);
    if (t) return t;
    const gl = this.gl;
    t = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, sp.img);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    // Ropes repeat their texture along their length; sheets must not bleed into the next frame.
    const wrap = sp.sheet ? gl.CLAMP_TO_EDGE : gl.REPEAT;
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, wrap);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, wrap);
    this.textures.set(sp, t);
    return t;
  }

  /** Draw a frame of the effect into the canvas (width x height pixels). */
  render(layers: GlLayer[], width: number, height: number, o: GlOptions) {
    const gl = this.gl;
    this.size(width, height);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.hdr.fb);
    gl.viewport(0, 0, width, height);
    const sky: V3 = [0.012, 0.014, 0.019];
    gl.clearColor(sky[0], sky[1], sky[2], 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const views = o.compare
      ? [{ x: 0, w: Math.floor(width / 2), recolored: false }, { x: Math.floor(width / 2), w: width - Math.floor(width / 2), recolored: true }]
      : [{ x: 0, w: width, recolored: true }];
    gl.enable(gl.SCISSOR_TEST);
    for (const v of views) {
      gl.viewport(v.x, 0, v.w, height);
      gl.scissor(v.x, 0, v.w, height);
      this.scene((v.recolored && o.edited) || layers, v.w, height, v.recolored && !o.edited, o, sky);
    }
    gl.disable(gl.SCISSOR_TEST);
    this.post(width, height, o.compare);
  }

  private scene(layers: GlLayer[], w: number, h: number, recolored: boolean, o: GlOptions, sky: V3) {
    const gl = this.gl;
    const e = o.extent;
    // Camera: orbit around the middle of the effect, far enough to fit it.
    // The game's camera: 90 degrees across (a narrower view would make sprites look bigger
    // than in game, and the game shrinks and fades sprites by how much of the view they fill).
    const aspect = w / h;
    const fovx = Math.PI / 2;
    const fovy = 2 * Math.atan(Math.tan(fovx / 2) / aspect);
    const half = (e.up + e.down) / 2;
    const target: V3 = [0, 0, (e.up - e.down) / 2];
    // Far enough that the effect's reach fills about 85% of the width, and its height fits.
    const fitW = e.h / (Math.tan(fovx / 2) * 0.85);
    const fitH = half / (Math.tan(fovy / 2) * 0.8);
    const dist = (Math.max(fitW, fitH, 30) + e.h * 0.5) / Math.max(0.1, o.zoom);
    const yaw = (o.yaw * Math.PI) / 180, pitch = (o.pitch * Math.PI) / 180;
    const eye: V3 = add(target, mul([-Math.sin(yaw) * Math.cos(pitch), -Math.cos(yaw) * Math.cos(pitch), Math.sin(pitch)], dist));
    const view = lookAt(eye, target, [0, 0, 1]);
    const proj = perspective(fovy, aspect, Math.max(1, dist * 0.01), dist * 60);
    const vp = mmul(proj, view.m);
    const above = eye[2] > 0;

    // Lights of the effect (light layers): for the floor and to light smoke.
    const lights: { p: V3; c: V3; r: number }[] = [];
    for (const l of layers) {
      const Rn = l.sim.cfg.render;
      if (Rn.kind !== "light" || !l.sim.cfg.draws) continue;
      for (const p of l.sim.parts) {
        if (lights.length >= 8) break;
        const lk = l.sim.look(p);
        // The color scale may be stored 0..1 or 0..255; either way the light's color stays a color (0..255).
        const sc = Rn.lightColor ? (Rn.lightColor.some((x) => x > 1) ? Rn.lightColor.map((x) => x / 255) : Rn.lightColor) : [1, 1, 1];
        const base = [lk.c[0] * sc[0], lk.c[1] * sc[1], lk.c[2] * sc[2]].map((x) => Math.max(0, Math.min(255, Math.round(x)))) as Rgb;
        const c = recolored ? o.recolor(base, lk.age01) : base;
        lights.push({ p: [p.x, p.y, p.z], c: mul([lin(c[0]), lin(c[1]), lin(c[2])], Rn.lightIntensity), r: Math.max(1, lk.r * Rn.lightRadius) });
      }
    }

    // Floor
    if (above) {
      const F = Math.max(e.h, 100) * 25;
      gl.useProgram(this.floor);
      gl.bindVertexArray(this.floorVao);
      gl.bindBuffer(gl.ARRAY_BUFFER, this.floorVbo);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-F, -F, 0, F, -F, 0, F, F, 0, -F, -F, 0, F, F, 0, -F, F, 0]), gl.DYNAMIC_DRAW);
      gl.uniformMatrix4fv(gl.getUniformLocation(this.floor, "uVP"), false, vp);
      const step = Math.pow(10, Math.floor(Math.log10(Math.max(1, e.h)))) * (e.h / Math.pow(10, Math.floor(Math.log10(Math.max(1, e.h)))) > 4 ? 1 : 0.5);
      gl.uniform1f(gl.getUniformLocation(this.floor, "uStep"), step);
      gl.uniform1f(gl.getUniformLocation(this.floor, "uFar"), F * 0.5);
      gl.uniform3fv(gl.getUniformLocation(this.floor, "uSky"), sky);
      gl.uniform1i(gl.getUniformLocation(this.floor, "uN"), lights.length);
      const L = new Float32Array(32), Lc = new Float32Array(24);
      lights.forEach((l, i) => {
        L.set([l.p[0], l.p[1], l.p[2], l.r], i * 4);
        Lc.set(l.c, i * 3);
      });
      gl.uniform4fv(gl.getUniformLocation(this.floor, "uL"), L);
      gl.uniform3fv(gl.getUniformLocation(this.floor, "uLc"), Lc);
      gl.disable(gl.BLEND);
      gl.drawArrays(gl.TRIANGLES, 0, 6);
    }

    // Particles
    gl.useProgram(this.particle);
    gl.bindVertexArray(this.vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.vbo);
    gl.uniformMatrix4fv(gl.getUniformLocation(this.particle, "uVP"), false, vp);
    gl.uniform1f(gl.getUniformLocation(this.particle, "uGround"), above ? 1 : 0);
    gl.uniform3fv(gl.getUniformLocation(this.particle, "uEye"), eye);
    gl.uniform1i(gl.getUniformLocation(this.particle, "uTex"), 0);
    gl.activeTexture(gl.TEXTURE0);
    gl.enable(gl.BLEND);

    let additiveLayer = false;
    // World size of one pixel at a point (for beams thinner than a pixel).
    const pxWorld = (2 * Math.tan(fovy / 2)) / h;
    const minWidth = (half: number, q: V3): [number, number] => {
      const m = 0.7 * pxWorld * Math.max(1, dot(sub(q, eye), view.fwd));
      // Glowing beams keep their full brightness when widened (in game they alias to bright pixels).
      return half >= m ? [half, 1] : [m, additiveLayer ? 1 : Math.max(0.15, half / m)];
    };
    const lightAt = (q: V3): number => {
      let s = 0;
      for (const l of lights) {
        const d = Math.hypot(q[0] - l.p[0], q[1] - l.p[1], q[2] - l.p[2]);
        const x = d / l.r, a = Math.max(0, 1 - x);
        s += ((l.c[0] + l.c[1] + l.c[2]) / 3) * ((a * a) / (1 + 16 * x * x)) * 1.5;
      }
      return s;
    };

    for (const layer of layers) {
      const s = layer.sim, cfg = s.cfg, Rn = cfg.render;
      if (!cfg.draws || Rn.kind === "light" || !s.parts.length) continue;
      const glow = Rn.overbright({ age01: 0, age: 0, num01: 0, t: s.t, rnd: 0.5 });
      additiveLayer = Rn.additive;
      const looks = s.parts.map((p) => {
        const pos: V3 = [p.x, p.y, p.z];
        return { p, lk: s.look(p), pos, depth: dot(sub(pos, eye), view.fwd) };
      });
      if (!Rn.additive && Rn.kind !== "rope") looks.sort((a, b) => b.depth - a.depth);
      let n = 0;
      const d = this.data;
      const colorOf = (lk: Look, pos: V3): [number, number, number] => {
        const base: Rgb = [Math.min(255, Math.round(lk.c[0])), Math.min(255, Math.round(lk.c[1])), Math.min(255, Math.round(lk.c[2]))];
        const c = recolored ? o.recolor(base, lk.age01) : base;
        // Smoke and debris are lit by the level (and the effect's own lights); glows light themselves.
        const k = glow * (Rn.additive ? 1 : 1.6 + lightAt(pos));
        return [lin(c[0]) * k, lin(c[1]) * k, lin(c[2]) * k];
      };
      const quad = (a: V3, b: V3, c: V3, dd: V3, uv: Frame, col: [number, number, number], alpha: number, soft: number) => {
        if (n >= MAX_QUADS) return;
        const put = (i: number, q: V3, u: number, v: number) => {
          const k = (n * 4 + i) * FLOATS;
          d[k] = q[0]; d[k + 1] = q[1]; d[k + 2] = q[2];
          d[k + 3] = u; d[k + 4] = v;
          d[k + 5] = col[0]; d[k + 6] = col[1]; d[k + 7] = col[2]; d[k + 8] = alpha;
          d[k + 9] = soft;
        };
        put(0, a, uv[0], uv[1]);
        put(1, b, uv[2], uv[1]);
        put(2, c, uv[2], uv[3]);
        put(3, dd, uv[0], uv[3]);
        n++;
      };

      if (Rn.kind === "rope") {
        looks.sort((a, b) => a.p.idx - b.p.idx);
        const perSeg = Rn.ropeTiles != null ? Rn.ropeTiles / Math.max(1, looks.length - 1) : null;
        let v = 0;
        for (let i = 0; i + 1 < looks.length; i++) {
          const A = looks[i], B = looks[i + 1];
          const seg = sub(B.pos, A.pos), len = Math.hypot(...seg);
          if (len < 1e-3) continue;
          const tiles = perSeg ?? len / Rn.ropeWorldSize;
          const nrm: V3 = Rn.orientation === "screen" ? sub(A.pos, eye) : Rn.orientation === "flat" ? [0, 0, 1] : A.lk.n;
          // At least about a pixel wide, as the game draws thin beams; the light is spread, not added.
          const [ha, ka] = minWidth(A.lk.r * Rn.radiusScale, A.pos), [hb] = minWidth(B.lk.r * Rn.radiusScale, B.pos);
          const wa = mul(unit(cross(seg, nrm)), ha), wb = mul(unit(cross(seg, nrm)), hb);
          const col = colorOf(A.lk, A.pos);
          // U across the rope, V along it.
          quad(sub(A.pos, wa), add(A.pos, wa), add(B.pos, wb), sub(B.pos, wb), [0, v, 1, v + tiles], col, A.lk.a * ka, 0);
          v += tiles;
        }
      } else {
        for (const { p, lk, pos, depth } of looks) {
          if (lk.a <= 0.003 || lk.r <= 0 || depth <= 0) continue;
          const uv = frameAt(layer.sprite.sheet, p.seq, cfg.render, lk) ?? [0, 0, 1, 1];
          const col = colorOf(lk, pos);
          if (Rn.kind === "trail") {
            const sp = Math.hypot(p.vx, p.vy, p.vz);
            const len = Math.max(Rn.minLength, Math.min(Rn.maxLength, sp * lk.trail));
            const dir: V3 = sp > 1e-6 ? [p.vx / sp, p.vy / sp, p.vz / sp] : [0, 0, 1];
            const tail = sub(pos, mul(dir, len * (1 - Rn.forwardShift))), head = add(pos, mul(dir, len * Rn.forwardShift));
            const [hw, kw] = minWidth(lk.r * Rn.radiusScale, pos);
            const wd = mul(unit(cross(dir, sub(pos, eye))), hw);
            // U across the streak, V from tail to head.
            quad(sub(tail, wd), add(tail, wd), add(head, wd), sub(head, wd), uv, col, lk.a * kw, 0);
            continue;
          }
          // Sprites: the game limits and fades sprites by their size on screen (radius / distance).
          let r = lk.r;
          r = Math.min(r, Rn.maxSize * depth);
          const frac = r / depth;
          let a = lk.a;
          if (frac > Rn.startFadeSize) a *= Math.max(0, 1 - (frac - Rn.startFadeSize) / Math.max(1e-3, Rn.endFadeSize - Rn.startFadeSize));
          if (a <= 0.003) continue;
          const cr = Math.cos(lk.roll), sr = Math.sin(lk.roll);
          let ax: V3, ay: V3;
          if (Rn.orientation === "screen") {
            ax = add(mul(view.right, cr), mul(view.up, sr));
            ay = sub(mul(view.up, cr), mul(view.right, sr));
          } else {
            const nn: V3 = Rn.orientation === "flat" ? [0, 0, 1] : lk.n;
            const ref: V3 = Math.abs(nn[2]) < 0.95 ? [0, 0, 1] : [1, 0, 0];
            const u = unit(cross(nn, ref)), w2 = cross(nn, u);
            ax = add(mul(u, cr), mul(w2, sr));
            ay = sub(mul(w2, cr), mul(u, sr));
          }
          ax = mul(ax, r);
          ay = mul(ay, -r); // texture v grows downward
          const soft = Rn.orientation === "screen" ? r * 0.6 : 0;
          const lift: V3 = Rn.kind === "decal" ? [0, 0, 1.5 - pos[2]] : Rn.orientation === "flat" && pos[2] < 1 ? [0, 0, 1 - pos[2]] : [0, 0, 0];
          // Depth bias: the game pulls the sprite toward the camera so the floor does not cut it.
          const bias = Rn.depthBias > 0 && Rn.orientation === "screen" ? mul(unit(sub(eye, pos)), Math.min(Rn.depthBias, depth * 0.5)) : ([0, 0, 0] as V3);
          const c0 = add(add(pos, lift), bias);
          quad(sub(sub(c0, ax), ay), sub(add(c0, ax), ay), add(add(c0, ax), ay), add(sub(c0, ax), ay), uv, col, a, soft);
        }
      }
      if (!n) continue;
      gl.bindTexture(gl.TEXTURE_2D, this.texture(layer.sprite));
      if (Rn.additive) gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE, gl.ZERO, gl.ONE);
      else gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, d, 0, n * 4 * FLOATS);
      gl.drawElements(gl.TRIANGLES, n * 6, gl.UNSIGNED_SHORT, 0);
    }
    gl.disable(gl.BLEND);
  }

  private pass(prog: WebGLProgram, to: Target | null, w: number, h: number, tex: [string, WebGLTexture][], set?: () => void) {
    const gl = this.gl;
    gl.bindFramebuffer(gl.FRAMEBUFFER, to ? to.fb : null);
    gl.viewport(0, 0, w, h);
    gl.useProgram(prog);
    tex.forEach(([name, t], i) => {
      gl.activeTexture(gl.TEXTURE0 + i);
      gl.bindTexture(gl.TEXTURE_2D, t);
      gl.uniform1i(gl.getUniformLocation(prog, name), i);
    });
    set?.();
    gl.bindVertexArray(this.emptyVao);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  /** Bloom from the brightest pixels, then tone mapping onto the canvas. */
  private post(width: number, height: number, split: boolean) {
    const gl = this.gl;
    const [h0, h1] = this.half, [q0, q1] = this.quarter;
    const blur = (src: Target, tmp: Target, dst: Target) => {
      this.pass(this.blur, tmp, tmp.w, tmp.h, [["uTex", src.tex]], () => gl.uniform2f(gl.getUniformLocation(this.blur, "uDir"), 1 / src.w, 0));
      this.pass(this.blur, dst, dst.w, dst.h, [["uTex", tmp.tex]], () => gl.uniform2f(gl.getUniformLocation(this.blur, "uDir"), 0, 1 / tmp.h));
    };
    this.pass(this.bright, h0, h0.w, h0.h, [["uTex", this.hdr.tex]]);
    blur(h0, h1, h0);
    blur(h0, h1, h0);
    this.pass(this.blur, q0, q0.w, q0.h, [["uTex", h0.tex]], () => gl.uniform2f(gl.getUniformLocation(this.blur, "uDir"), 1 / h0.w, 0));
    blur(q0, q1, q0);
    blur(q0, q1, q0);
    this.pass(this.final, null, width, height, [["uHdr", this.hdr.tex], ["uB1", h0.tex], ["uB2", q0.tex]], () => {
      gl.uniform1f(gl.getUniformLocation(this.final, "uSplit"), split ? 1 : 0);
      gl.uniform2f(gl.getUniformLocation(this.final, "uSize"), width, height);
    });
  }

  dispose() {
    this.gl.getExtension("WEBGL_lose_context")?.loseContext();
  }
}
