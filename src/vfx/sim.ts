// A small re-implementation of the common parts of a Source 2 particle system, for preview only.
// It reads the emitters, initializers, operators and the first renderer out of the decoded
// .vpcf_c data and plays them on the CPU. What the game sets at run time (control points:
// where the hero aims, how big an ability is) is guessed: see `PreviewInputs`.
import type { Rgb } from "./color";

export type V3 = [number, number, number];
type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => typeof v === "object" && v !== null && !Array.isArray(v);
const clamp01 = (x: number) => (x < 0 ? 0 : x > 1 ? 1 : x);
const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
const DEG = Math.PI / 180;

/** Values the game passes in at run time. The preview can only guess them. */
export type PreviewInputs = {
  /** Every component of control points 1+ (often an ability's radius or length). */
  cpValue: number;
};
export const defaultInputs: PreviewInputs = { cpValue: 200 };

/** Particle fields (Source 2 attribute numbers) the preview keeps. */
export const F = { LIFE: 1, RADIUS: 3, ROLL: 4, ROLL_SPEED: 5, ALPHA: 7, TRAIL: 10, YAW: 12, ALPHA2: 16, SCALAR: 18 } as const;
const NF = 40;

/** What a particle needs to evaluate a parameter. */
export type Ctx = { age01: number; age: number; num01: number; t: number; rnd: number };
type Fn = (c: Ctx) => number;
type VFn = (c: Ctx) => V3;

// ---------------------------------------------------------------------------------------------
// Parameters

function curveAt(curve: unknown, x: number): number | null {
  if (!isObj(curve) || !Array.isArray(curve.m_spline) || curve.m_spline.length === 0) return null;
  const pts = (curve.m_spline as unknown[]).filter(isObj).map((p) => ({
    x: Number(p.x) || 0,
    y: Number(p.y) || 0,
    mi: Number(p.m_flSlopeIncoming) || 0,
    mo: Number(p.m_flSlopeOutgoing) || 0,
  }));
  if (!pts.length) return null;
  if (x <= pts[0].x) return pts[0].y;
  const last = pts[pts.length - 1];
  if (x >= last.x) return last.y;
  for (let i = 0; i < pts.length - 1; i++) {
    const a = pts[i], b = pts[i + 1];
    if (x > b.x) continue;
    const h = b.x - a.x || 1e-6, t = (x - a.x) / h, t2 = t * t, t3 = t2 * t;
    return (2 * t3 - 3 * t2 + 1) * a.y + (t3 - 2 * t2 + t) * h * a.mo + (-2 * t3 + 3 * t2) * b.y + (t3 - t2) * h * b.mi;
  }
  return last.y;
}

/** Map an input value through a float parameter's map type (direct, multiply, remap, curve). */
function mapped(v: Obj, x: number): number {
  const mt = typeof v.m_nMapType === "string" ? v.m_nMapType : "";
  const n = (k: string, d: number) => (typeof v[k] === "number" ? (v[k] as number) : d);
  if (mt.includes("MULT")) return x * n("m_flMultFactor", 1);
  if (mt.includes("REMAP")) {
    const i0 = n("m_flInput0", 0), i1 = n("m_flInput1", 1), o0 = n("m_flOutput0", 0), o1 = n("m_flOutput1", 1);
    let k = (x - i0) / (i1 - i0 || 1e-6);
    k = v.m_nInputMode === "PF_INPUT_MODE_LOOPED" ? k - Math.floor(k) : clamp01(k);
    return lerp(o0, o1, k);
  }
  if (mt.includes("CURVE")) return curveAt(v.m_Curve, x) ?? x;
  return x;
}

/**
 * A float parameter as a function of the particle. Source 2 stores floats as
 * `{ m_nType, ... }`: a literal, a random range, a control-point value, or something of the
 * particle (age, number) mapped through a curve or remap. `null` when it cannot be known here.
 */
export function param(v: unknown, inputs: PreviewInputs = defaultInputs): Fn | null {
  if (typeof v === "number" && Number.isFinite(v)) return () => v;
  if (!isObj(v)) return null;
  const t = typeof v.m_nType === "string" ? v.m_nType : null;
  const lit = typeof v.m_flLiteralValue === "number" ? v.m_flLiteralValue : null;
  if (t === null || t === "PF_TYPE_LITERAL") return lit === null ? null : () => lit;
  if (t.startsWith("PF_TYPE_RANDOM")) {
    const lo = Number(v.m_flRandomMin) || 0, hi = Number(v.m_flRandomMax) || 0;
    return () => lo + Math.random() * (hi - lo);
  }
  if (t === "PF_TYPE_CONTROL_POINT_COMPONENT") {
    const cp = Number(v.m_nControlPoint) || 0;
    const x = cp === 0 ? 0 : inputs.cpValue;
    const val = mapped(v, x);
    return () => val;
  }
  if (t === "PF_TYPE_PARTICLE_AGE_NORMALIZED") return (c) => mapped(v, c.age01);
  if (t === "PF_TYPE_PARTICLE_AGE") return (c) => mapped(v, c.age);
  if (t === "PF_TYPE_PARTICLE_NUMBER_NORMALIZED") return (c) => mapped(v, c.num01);
  if (t === "PF_TYPE_COLLECTION_AGE") return (c) => mapped(v, c.t);
  return null;
}

const zeroCtx: Ctx = { age01: 0, age: 0, num01: 0, t: 0, rnd: 0.5 };

/** The range a float property can take (for lifetimes, emit counts, ...). */
export function range(v: unknown, d: [number, number] | null, inputs: PreviewInputs = defaultInputs): [number, number] | null {
  if (isObj(v) && typeof v.m_nType === "string" && v.m_nType.startsWith("PF_TYPE_RANDOM")) {
    return [Number(v.m_flRandomMin) || 0, Number(v.m_flRandomMax) || 0];
  }
  const f = param(v, inputs);
  if (!f) return d;
  const x = f(zeroCtx);
  return Number.isFinite(x) ? [x, x] : d;
}

/** A float property as one number (the middle of its range). */
export function num(v: unknown, d: number, inputs: PreviewInputs = defaultInputs): number {
  const r = range(v, null, inputs);
  return r ? (r[0] + r[1]) / 2 : d;
}

function vlit(v: unknown): V3 | null {
  if (Array.isArray(v) && v.length >= 3 && v.slice(0, 3).every((x) => typeof x === "number")) return [v[0], v[1], v[2]] as V3;
  return null;
}

/** Evaluate a color gradient (`m_Stops`) at 0..1. */
export function gradientAt(g: unknown, x: number): V3 | null {
  if (!isObj(g) || !Array.isArray(g.m_Stops) || !g.m_Stops.length) return null;
  const stops = (g.m_Stops as unknown[]).filter(isObj).map((s) => ({ p: Number(s.m_flPosition) || 0, c: vlit(s.m_Color) ?? [255, 255, 255] }));
  stops.sort((a, b) => a.p - b.p);
  if (x <= stops[0].p) return [...stops[0].c];
  for (let i = 0; i < stops.length - 1; i++) {
    const a = stops[i], b = stops[i + 1];
    if (x <= b.p) {
      const k = (x - a.p) / (b.p - a.p || 1e-6);
      return [lerp(a.c[0], b.c[0], k), lerp(a.c[1], b.c[1], k), lerp(a.c[2], b.c[2], k)];
    }
  }
  return [...stops[stops.length - 1].c];
}

/** A vector parameter (`PVEC_TYPE_*`) as a function of the particle, or null. */
export function vparam(v: unknown, inputs: PreviewInputs = defaultInputs): VFn | null {
  const l = vlit(v);
  if (l) return () => l;
  if (!isObj(v)) return null;
  const t = typeof v.m_nType === "string" ? v.m_nType : "";
  if (t === "PVEC_TYPE_LITERAL" || t === "") {
    const x = vlit(v.m_vLiteralValue);
    return x ? () => x : null;
  }
  if (t === "PVEC_TYPE_LITERAL_COLOR") {
    const x = vlit(v.m_LiteralColor);
    return x ? () => x : null;
  }
  if (t === "PVEC_TYPE_RANDOM_UNIFORM" || t === "PVEC_TYPE_RANDOM_UNIFORM_OFFSET") {
    const lo = vlit(v.m_vRandomMin) ?? [0, 0, 0], hi = vlit(v.m_vRandomMax) ?? [0, 0, 0];
    return () => [lerp(lo[0], hi[0], Math.random()), lerp(lo[1], hi[1], Math.random()), lerp(lo[2], hi[2], Math.random())];
  }
  if (t === "PVEC_TYPE_FLOAT_INTERP_GRADIENT" || t === "PVEC_TYPE_FLOAT_INTERP_CLAMPED") {
    const f = param(v.m_FloatInterp, inputs);
    if (!f) return null;
    const i0 = Number(v.m_flInterpInput0 ?? 0), i1 = Number(v.m_flInterpInput1 ?? 1);
    const o0 = vlit(v.m_vInterpOutput0) ?? [0, 0, 0], o1 = vlit(v.m_vInterpOutput1) ?? [1, 1, 1];
    const grad = t === "PVEC_TYPE_FLOAT_INTERP_GRADIENT";
    return (c) => {
      const k = clamp01((f(c) - i0) / (i1 - i0 || 1e-6));
      if (grad) return gradientAt(v.m_Gradient, k) ?? [255, 255, 255];
      return [lerp(o0[0], o1[0], k), lerp(o0[1], o1[1], k), lerp(o0[2], o1[2], k)];
    };
  }
  if (t === "PVEC_TYPE_FLOAT_COMPONENTS") {
    const fs = [v.m_FloatComponentX, v.m_FloatComponentY, v.m_FloatComponentZ].map((x) => param(x, inputs));
    if (fs.some((f) => !f)) return null;
    return (c) => [fs[0]!(c), fs[1]!(c), fs[2]!(c)];
  }
  return null;
}

function vec(v: unknown, d: V3, inputs?: PreviewInputs): V3 {
  const f = vparam(v, inputs);
  return f ? f(zeroCtx) : d;
}

function rgbOf(v: unknown, d: Rgb): Rgb {
  const a = vlit(v) ?? vec(v, d);
  // 0..1 fractions are stored for some fields; 0..255 for most.
  return a.every((x) => x <= 1) && a.some((x) => x % 1 !== 0) ? (a.map((x) => Math.round(x * 255)) as Rgb) : (a as Rgb);
}

function list(root: Obj, key: string): Obj[] {
  const a = root[key];
  return Array.isArray(a) ? a.filter(isObj) : [];
}

const norm = (v: V3): V3 => {
  const l = Math.hypot(v[0], v[1], v[2]);
  return l > 1e-9 ? [v[0] / l, v[1] / l, v[2] / l] : [0, 0, 1];
};

// ---------------------------------------------------------------------------------------------
// Configuration

export type Orientation = "screen" | "normal" | "flat";

export type Render = {
  kind: "sprite" | "trail" | "rope" | "light" | "decal";
  /** Pulls sprites toward the camera by this many units (the game's depth bias), so they are not cut by what is behind them. */
  depthBias: number;
  orientation: Orientation;
  additive: boolean;
  /** Color multiplier before blending (the game's HDR glow); a function of the effect's age. */
  overbright: Fn;
  radiusScale: number;
  /** Trails: length limits in world units. */
  minLength: number;
  maxLength: number;
  /** Sprite-sheet playback (see sheet.ts). */
  animRate: number;
  animFps: boolean;
  /** Count the particle's life as one second (ANIMATION_TYPE_FIT_LIFETIME). */
  animFitLife: boolean;
  /** Trails: how far the streak reaches ahead of the particle (0..1 of its length). */
  forwardShift: number;
  /** Screen-size limits (fractions of the view height). */
  maxSize: number;
  startFadeSize: number;
  endFadeSize: number;
  /** Ropes: how many texture repeats along the rope (null = by world length). */
  ropeTiles: number | null;
  ropeWorldSize: number;
  /** A gradient that replaces / multiplies the texture across the width (ropes, trails). */
  gradient: unknown | null;
  /** Lights: brightness, radius multiplier, and a color scale (null = the particle's color). */
  lightIntensity: number;
  lightRadius: number;
  lightColor: V3 | null;
};

type Init = (p: P, c: Ctx) => void;
type Op = (cur: Float64Array, col: V3, n: V3, c: Ctx, p: P) => void;

export type Config = {
  maxParticles: number;
  emitRate: number;
  emitStart: number;
  emitDuration: number; // 0 = forever
  bursts: { time: number; count: number }[];
  /** Keep this many alive (C_OP_MaintainEmitter), 0 = none. */
  maintain: number;
  life: [number, number];
  texture: string | null;
  /** More textures the renderer layers over the main one (multiplied in the preview). */
  extraTextures: string[];
  additive: boolean;
  render: Render;
  /** Sprite-sheet sequence a particle uses: fixed, or random in a range. */
  sequence: [number, number];
  /** Does any operator turn particles (SpinUpdate / Spin)? */
  found: string[];
  children: { path: string; delay: number }[];
  emits: boolean;
  draws: boolean;
  /** Initial value of every particle field before the initializers run. */
  base: { f: Float64Array; color: Rgb; normal: V3 };
  inits: Init[];
  ops: Op[];
  movement: { gravity: V3; drag: number } | null;
  /** Particles start on the parent effect's particles, and keep following them. */
  fromParent: boolean;
  followParent: boolean;
  /** Particles follow their velocity direction for the normal (C_OP_RemapVelocityToVector). */
  speedForTrails: boolean;
};

/** The texture a renderer shows: the old `m_hTexture`, or the main one of `m_vecTexturesInput`
 * (not a mask, noise or distortion texture when there is a better one). */
function textureOf(o: Obj): string | null {
  if (typeof o.m_hTexture === "string" && o.m_hTexture) return o.m_hTexture;
  const all = list(o, "m_vecTexturesInput")
    .map((t) => ({ path: typeof t.m_hTexture === "string" ? t.m_hTexture : "", type: typeof t.m_nTextureType === "string" ? t.m_nTextureType : "" }))
    .filter((t) => t.path);
  const plain = all.filter((t) => !t.type || t.type.includes("DIFFUSE"));
  const good = plain.find((t) => !/\/(mask|noise)/.test(t.path)) ?? plain[0] ?? all.find((t) => !/\/(mask|noise)|distort/.test(t.path)) ?? all[0];
  return good ? good.path : null;
}

function gradientOf(o: Obj): unknown | null {
  for (const t of list(o, "m_vecTexturesInput")) if (t.m_bReplaceTextureWithGradient === true && isObj(t.m_Gradient)) return t.m_Gradient;
  return null;
}

const SET = (o: Obj) => (typeof o.m_nSetMethod === "string" ? o.m_nSetMethod : "PARTICLE_SET_REPLACE_VALUE");
const field = (o: Obj, key: string, d: number) => (typeof o[key] === "number" ? Math.max(0, Math.min(NF - 1, o[key] as number)) : d);

function writeFloat(method: string, cur: Float64Array, init: Float64Array, f: number, v: number) {
  if (method.includes("SCALE_INITIAL")) cur[f] = init[f] * v;
  else if (method.includes("SCALE_CURRENT")) cur[f] *= v;
  else if (method.includes("ADD_TO_INITIAL")) cur[f] = init[f] + v;
  else if (method.includes("ADD_TO_CURRENT")) cur[f] += v;
  else cur[f] = v;
}

/** Degrees in the files, radians for drawing. */
const angleField = (f: number) => f === F.ROLL || f === F.ROLL_SPEED || f === F.YAW;

export function extract(root: unknown, inputs: PreviewInputs = defaultInputs): Config {
  const r: Obj = isObj(root) ? root : {};
  const P_ = (v: unknown) => param(v, inputs);
  const N_ = (v: unknown, d: number) => num(v, d, inputs);
  const V_ = (v: unknown, d: V3) => vec(v, d, inputs);
  const baseF = new Float64Array(NF);
  baseF[F.LIFE] = N_(r.m_flConstantLifespan, 1);
  baseF[F.RADIUS] = N_(r.m_flConstantRadius, 5);
  baseF[F.ROLL] = N_(r.m_flConstantRotation, 0) * DEG;
  baseF[F.ROLL_SPEED] = N_(r.m_flConstantRotationSpeed, 0) * DEG;
  const cc = Array.isArray(r.m_ConstantColor) ? (r.m_ConstantColor as number[]) : null;
  baseF[F.ALPHA] = cc && typeof cc[3] === "number" ? cc[3] / 255 : 1;
  baseF[F.TRAIL] = 0.1;
  baseF[F.ALPHA2] = 1;
  const seqConst = N_(r.m_nConstantSequenceNumber, 0);

  const c: Config = {
    maxParticles: Math.min(1000, Math.max(1, N_(r.m_nMaxParticles, 1000))),
    emitRate: 0,
    emitStart: 0,
    emitDuration: 0,
    bursts: [],
    maintain: 0,
    life: [baseF[F.LIFE], baseF[F.LIFE]],
    texture: null,
    extraTextures: [],
    additive: false,
    render: {
      kind: "sprite", orientation: "screen", additive: false, overbright: () => 1, radiusScale: 1,
      minLength: 0, maxLength: 2000, animRate: 0.1, animFps: false, animFitLife: false, forwardShift: 0, maxSize: 5000, startFadeSize: 5000, endFadeSize: 5000,
      ropeTiles: null, ropeWorldSize: 2000, depthBias: 0, gradient: null, lightIntensity: 1, lightRadius: 1, lightColor: null,
    },
    sequence: [seqConst, seqConst],
    found: [],
    children: [],
    emits: true,
    draws: !Array.isArray(r.m_Renderers) || r.m_Renderers.length === 0,
    base: { f: baseF, color: cc ? [cc[0], cc[1], cc[2]] : [255, 255, 255], normal: vlit(r.m_ConstantNormal) ?? [0, 0, 1] },
    inits: [],
    ops: [],
    movement: null,
    speedForTrails: false,
    fromParent: false,
    followParent: false,
  };
  const seen = new Set<string>();
  const note = (s: string) => seen.has(s) || (seen.add(s), c.found.push(s));
  let hasEmitter = false;
  let rendered = false;

  // ---- emitters
  for (const o of list(r, "m_Emitters")) {
    switch (o._class) {
      case "C_OP_ContinuousEmitter":
        hasEmitter = true;
        c.emitRate = Math.max(c.emitRate, N_(o.m_flEmitRate, 100) * N_(o.m_flEmissionScale, 1) || N_(o.m_flEmitRate, 100));
        c.emitStart = N_(o.m_flStartTime, 0);
        c.emitDuration = N_(o.m_flEmissionDuration, 0);
        note("continuous emitter");
        break;
      case "C_OP_InstantaneousEmitter":
        hasEmitter = true;
        c.bursts.push({ time: N_(o.m_flStartTime, 0), count: Math.max(1, Math.round(N_(o.m_nParticlesToEmit, 10))) });
        note("burst emitter");
        break;
      case "C_OP_MaintainEmitter":
        hasEmitter = true;
        c.maintain = Math.max(1, Math.round(N_(o.m_nParticlesToMaintain, 10)));
        c.emitStart = N_(o.m_flStartTime, 0);
        note("keeps particles alive");
        break;
      case "C_OP_NoiseEmitter":
        hasEmitter = true;
        c.emitRate = (N_(o.m_flOutputMin, 0) + N_(o.m_flOutputMax, 100)) / 2;
        c.emitDuration = N_(o.m_flEmissionDuration, 0);
        note("noise emitter");
        break;
    }
  }

  // ---- initializers: run once per particle, in file order
  for (const o of list(r, "m_Initializers")) {
    const cls = String(o._class ?? "");
    switch (cls) {
      case "C_INIT_InitFloat": {
        const f = field(o, "m_nOutputField", F.RADIUS);
        const v = P_(o.m_InputValue);
        if (!v) break;
        const m = SET(o), k = angleField(f) ? DEG : 1;
        c.inits.push((p, x) => writeFloat(m, p.f, p.f, f, v(x) * k));
        if (f === F.LIFE) {
          const lr = range(o.m_InputValue, null, inputs);
          if (lr) c.life = m.includes("SCALE") ? [c.life[0] * lr[0], c.life[1] * lr[1]] : lr;
        }
        note(f === F.LIFE ? "lifetime" : f === F.RADIUS ? "size" : f === F.ALPHA ? "opacity" : f === F.ROLL ? "rotation" : f === F.TRAIL ? "trail length" : "particle values");
        break;
      }
      case "C_INIT_RandomLifeTime": {
        const lo = N_(o.m_fLifetimeMin, 1), hi = N_(o.m_fLifetimeMax, lo);
        c.life = [lo, hi];
        c.inits.push((p) => (p.f[F.LIFE] = lerp(lo, hi, Math.random())));
        note("lifetime");
        break;
      }
      case "C_INIT_RandomRadius": {
        const lo = N_(o.m_flRadiusMin, 5), hi = N_(o.m_flRadiusMax, lo);
        c.inits.push((p) => (p.f[F.RADIUS] = lerp(lo, hi, Math.random())));
        note("size");
        break;
      }
      case "C_INIT_RandomAlpha": {
        const lo = N_(o.m_nAlphaMin, 255) / 255, hi = N_(o.m_nAlphaMax, 255) / 255;
        c.inits.push((p) => (p.f[F.ALPHA] = lerp(lo, hi, Math.random())));
        note("opacity");
        break;
      }
      case "C_INIT_RandomRotation": {
        const lo = N_(o.m_flDegreesMin, 0), hi = N_(o.m_flDegreesMax, 360), off = N_(o.m_flDegrees, 0);
        const fld = field(o, "m_nFieldOutput", F.ROLL);
        c.inits.push((p) => (p.f[fld] = (off + lerp(lo, hi, Math.random())) * DEG * (o.m_bRandomlyFlipDirection && Math.random() < 0.5 ? -1 : 1)));
        note("rotation");
        break;
      }
      case "C_INIT_RandomRotationSpeed": {
        const lo = N_(o.m_flDegreesMin, 0), hi = N_(o.m_flDegreesMax, 360), off = N_(o.m_flDegrees, 0);
        c.inits.push((p) => (p.f[F.ROLL_SPEED] = (off + lerp(lo, hi, Math.random())) * DEG * (o.m_bRandomlyFlipDirection && Math.random() < 0.5 ? -1 : 1)));
        note("spin");
        break;
      }
      case "C_INIT_RandomTrailLength": {
        const lo = N_(o.m_flMinLength, 0.1), hi = N_(o.m_flMaxLength, lo);
        c.inits.push((p) => (p.f[F.TRAIL] = lerp(lo, hi, Math.random())));
        break;
      }
      case "C_INIT_RandomSequence":
        c.sequence = [N_(o.m_nSequenceMin, 0), N_(o.m_nSequenceMax, N_(o.m_nSequenceMin, 0))];
        note("random sprite frame");
        break;
      case "C_INIT_RandomColor": {
        const lo = rgbOf(o.m_ColorMin, [255, 255, 255]), hi = rgbOf(o.m_ColorMax, lo);
        c.inits.push((p) => {
          const t = Math.random();
          p.c = [lerp(lo[0], hi[0], t), lerp(lo[1], hi[1], t), lerp(lo[2], hi[2], t)];
        });
        note("random color");
        break;
      }
      case "C_INIT_InitVec": {
        const fld = field(o, "m_nOutputField", 6);
        const v = vparam(o.m_InputValue, inputs);
        if (!v) break;
        if (fld === 6) c.inits.push((p, x) => (p.c = v(x)));
        else if (fld === 21) c.inits.push((p, x) => (p.n = norm(v(x))));
        else if (fld === 2) c.inits.push((p, x) => ([p.vx, p.vy, p.vz] = v(x)));
        break;
      }
      case "C_INIT_CreateWithinSphere":
      case "C_INIT_CreateWithinSphereTransform": {
        const rad = [P_(o.m_fRadiusMin) ?? (() => 0), P_(o.m_fRadiusMax) ?? P_(o.m_fRadiusMin) ?? (() => 0)];
        const spd = [P_(o.m_fSpeedMin) ?? (() => 0), P_(o.m_fSpeedMax) ?? P_(o.m_fSpeedMin) ?? (() => 0)];
        const bias = V_(o.m_vecDistanceBias, [1, 1, 1]);
        const abs = V_(o.m_vecDistanceBiasAbs, [0, 0, 0]);
        const lo = V_(o.m_LocalCoordinateSystemSpeedMin, [0, 0, 0]), hi = V_(o.m_LocalCoordinateSystemSpeedMax, [0, 0, 0]);
        c.inits.push((p, x) => {
          // A random direction, squashed by the distance bias (e.g. [1,1,0] spawns on a disc).
          const u = Math.random() * 2 - 1, th = Math.random() * Math.PI * 2, s = Math.sqrt(1 - u * u);
          const b: V3 = [s * Math.cos(th) * bias[0], s * Math.sin(th) * bias[1], u * bias[2]];
          for (let k = 0; k < 3; k++) if (abs[k] > 0) b[k] = Math.abs(b[k]); // one side only (e.g. upward)
          const d = norm(b);
          const R = lerp(rad[0](x), rad[1](x), Math.random());
          const S = lerp(spd[0](x), spd[1](x), Math.random());
          p.x = b[0] * R; p.y = b[1] * R; p.z = b[2] * R;
          p.dir = d;
          p.vx = d[0] * S + lerp(lo[0], hi[0], Math.random());
          p.vy = d[1] * S + lerp(lo[1], hi[1], Math.random());
          p.vz = d[2] * S + lerp(lo[2], hi[2], Math.random());
        });
        note("spawn in a sphere");
        break;
      }
      case "C_INIT_CreateWithinBox": {
        const lo = V_(o.m_vecMin, [0, 0, 0]), hi = V_(o.m_vecMax, [0, 0, 0]);
        c.inits.push((p) => {
          p.x = lerp(lo[0], hi[0], Math.random()); p.y = lerp(lo[1], hi[1], Math.random()); p.z = lerp(lo[2], hi[2], Math.random());
        });
        note("spawn in a box");
        break;
      }
      case "C_INIT_RingWave": {
        const rad = P_(o.m_flInitialRadius) ?? (() => 0), thick = P_(o.m_flThickness) ?? (() => 0);
        const s0 = P_(o.m_flInitialSpeedMin) ?? (() => 0), s1 = P_(o.m_flInitialSpeedMax) ?? s0;
        const even = o.m_bEvenDistribution === true, per = Math.max(1, N_(o.m_flParticlesPerOrbit, -1) > 0 ? N_(o.m_flParticlesPerOrbit, 1) : c.maxParticles);
        c.inits.push((p, x) => {
          const a = even ? ((p.idx % per) / per) * Math.PI * 2 : Math.random() * Math.PI * 2;
          const R = rad(x) + thick(x) * Math.random(), S = lerp(s0(x), s1(x), Math.random());
          const d: V3 = [Math.cos(a), Math.sin(a), 0];
          p.x = d[0] * R; p.y = d[1] * R; p.z = 0;
          p.dir = d;
          p.vx = d[0] * S; p.vy = d[1] * S; p.vz = 0;
        });
        note("spawn on a ring");
        break;
      }
      case "C_INIT_CreateSpiralSphere": {
        const R = N_(o.m_flInitialRadius, 0), s0 = N_(o.m_flInitialSpeedMin, 0), s1 = N_(o.m_flInitialSpeedMax, s0);
        c.inits.push((p) => {
          // Fibonacci sphere over the particles of the burst.
          const n = Math.max(2, p.of), i = p.idx % n, golden = Math.PI * (3 - Math.sqrt(5));
          const z = 1 - (2 * i + 1) / n, s = Math.sqrt(1 - z * z), a = i * golden;
          const d: V3 = [s * Math.cos(a), s * Math.sin(a), z], S = lerp(s0, s1, Math.random());
          p.x = d[0] * R; p.y = d[1] * R; p.z = d[2] * R;
          p.dir = d;
          p.vx = d[0] * S; p.vy = d[1] * S; p.vz = d[2] * S;
        });
        note("spawn on a sphere");
        break;
      }
      case "C_INIT_CreateFromParentParticles":
        c.fromParent = true;
        note("spawns on its parent effect's particles");
        break;
      case "C_INIT_CreateOnModel":
      case "C_INIT_CreateOnModelAtHeight":
        // The hero's body: stand in a body-sized column.
        c.inits.push((p) => {
          const a = Math.random() * Math.PI * 2, rr = Math.sqrt(Math.random()) * 22;
          p.x = Math.cos(a) * rr; p.y = Math.sin(a) * rr; p.z = Math.random() * 170;
          p.dir = norm([p.x, p.y, 0.3]);
        });
        note("spawns on the hero model (guessed body shape)");
        break;
      case "C_INIT_CreateSequentialPath":
      case "C_INIT_CreateSequentialPathV2": {
        const n = Math.max(2, N_(o.m_flNumToAssign, 32));
        const pp = isObj(o.m_PathParams) ? o.m_PathParams : {};
        const end = Number(pp.m_nEndControlPointNumber ?? 1) === 0 ? 0 : inputs.cpValue * 2;
        const bulge = N_(pp.m_flBulge, 0);
        c.inits.push((p) => {
          const t = (p.idx % n) / (n - 1);
          p.x = end * t; p.y = 0; p.z = 60 + Math.sin(t * Math.PI) * bulge;
          p.dir = [1, 0, 0];
        });
        note("along a path between two points (end point guessed)");
        break;
      }
      case "C_INIT_PositionOffset": {
        const lo = V_(o.m_OffsetMin, [0, 0, 0]), hi = V_(o.m_OffsetMax, lo);
        c.inits.push((p) => {
          p.x += lerp(lo[0], hi[0], Math.random()); p.y += lerp(lo[1], hi[1], Math.random()); p.z += lerp(lo[2], hi[2], Math.random());
        });
        break;
      }
      case "C_INIT_PositionPlaceOnGround":
        c.inits.push((p) => (p.z = Math.max(0, N_(o.m_flOffset, 0))));
        break;
      case "C_INIT_VelocityRandom": {
        const s0 = P_(o.m_fSpeedMin) ?? (() => 0), s1 = P_(o.m_fSpeedMax) ?? s0;
        const lo = V_(o.m_LocalCoordinateSystemSpeedMin, [0, 0, 0]), hi = V_(o.m_LocalCoordinateSystemSpeedMax, [0, 0, 0]);
        c.inits.push((p, x) => {
          const d = norm([Math.random() * 2 - 1, Math.random() * 2 - 1, Math.random() * 2 - 1]), S = lerp(s0(x), s1(x), Math.random());
          p.vx += d[0] * S + lerp(lo[0], hi[0], Math.random());
          p.vy += d[1] * S + lerp(lo[1], hi[1], Math.random());
          p.vz += d[2] * S + lerp(lo[2], hi[2], Math.random());
        });
        note("random velocity");
        break;
      }
      case "C_INIT_InitialVelocityNoise": {
        const lo = V_(o.m_vecOutputMin, [0, 0, 0]), hi = V_(o.m_vecOutputMax, [0, 0, 0]);
        c.inits.push((p) => {
          p.vx += lerp(lo[0], hi[0], Math.random()); p.vy += lerp(lo[1], hi[1], Math.random()); p.vz += lerp(lo[2], hi[2], Math.random());
        });
        note("velocity noise");
        break;
      }
      case "C_INIT_RandomVector": {
        const lo = V_(o.m_vecMin, [0, 0, 0]), hi = V_(o.m_vecMax, [0, 0, 0]);
        c.inits.push((p) => {
          p.vx = lerp(lo[0], hi[0], Math.random()); p.vy = lerp(lo[1], hi[1], Math.random()); p.vz = lerp(lo[2], hi[2], Math.random());
        });
        break;
      }
      case "C_INIT_RemapInitialDirectionToTransformToVector":
        if (field(o, "m_nFieldOutput", 21) === 21) c.inits.push((p) => (p.n = [...p.dir]));
        break;
      case "C_INIT_RandomYawFlip":
        c.inits.push((p) => Math.random() < 0.5 && (p.f[F.ROLL] = -p.f[F.ROLL]));
        break;
      default:
        break;
    }
  }

  // ---- operators: run every frame, in file order, on the particle's current values
  for (const o of list(r, "m_Operators")) {
    const cls = String(o._class ?? "");
    switch (cls) {
      case "C_OP_InheritFromParentParticles":
      case "C_OP_InheritFromParentParticlesV2":
        if (field(o, "m_nFieldOutput", 0) === 0) c.followParent = true;
        break;
      case "C_OP_BasicMovement":
        c.movement = { gravity: V_(o.m_Gravity, [0, 0, 0]), drag: N_(o.m_fDrag, 0) };
        note("movement");
        break;
      case "C_OP_SetFloat":
      case "C_OP_SetFloatAttributeToVectorExpression": {
        const f = field(o, "m_nOutputField", F.RADIUS);
        const v = P_(o.m_InputValue);
        if (!v) break;
        const m = SET(o), k = angleField(f) ? DEG : 1;
        const lerpTo = P_(o.m_Lerp);
        c.ops.push((cur, _c, _n, x, p) => {
          const before = cur[f];
          writeFloat(m, cur, p.f, f, v(x) * k);
          if (lerpTo) cur[f] = lerp(before, cur[f], clamp01(lerpTo(x)));
        });
        note(f === F.ALPHA ? "opacity over life" : f === F.RADIUS ? "size over life" : "value over life");
        break;
      }
      case "C_OP_SetVec": {
        const f = field(o, "m_nOutputField", 6);
        const v = vparam(o.m_InputValue, inputs);
        if (!v || (f !== 6 && f !== 21)) break;
        const scale = SET(o).includes("SCALE");
        c.ops.push((_cur, col, n, x, p) => {
          const val = v(x);
          if (f === 21) {
            const nn = norm(val);
            n[0] = nn[0]; n[1] = nn[1]; n[2] = nn[2];
          } else if (scale) {
            col[0] = (p.c[0] * val[0]) / 255; col[1] = (p.c[1] * val[1]) / 255; col[2] = (p.c[2] * val[2]) / 255;
          } else {
            col[0] = val[0]; col[1] = val[1]; col[2] = val[2];
          }
        });
        if (f === 6) note("color over life");
        break;
      }
      case "C_OP_ColorInterpolate": {
        const to = rgbOf(o.m_ColorFade, [255, 255, 255]);
        const t0 = N_(o.m_flFadeStartTime, 0), t1 = N_(o.m_flFadeEndTime, 1), ease = o.m_bEaseInOut === true;
        c.ops.push((_cur, col, _n, x) => {
          let k = clamp01((x.age01 - t0) / (t1 - t0 || 1e-6));
          if (ease) k = k * k * (3 - 2 * k);
          col[0] = lerp(col[0], to[0], k); col[1] = lerp(col[1], to[1], k); col[2] = lerp(col[2], to[2], k);
        });
        note("color over life");
        break;
      }
      case "C_OP_InterpolateRadius": {
        const s = N_(o.m_flStartScale, 1), e = N_(o.m_flEndScale, 1), t0 = N_(o.m_flStartTime, 0), t1 = N_(o.m_flEndTime, 1);
        const b = N_(o.m_flBias, 0);
        const pw = b > 0 && b < 1 && b !== 0.5 ? Math.log(b) / Math.log(0.5) : 1;
        c.ops.push((cur, _c, _n, x, p) => {
          const k = Math.pow(clamp01((x.age01 - t0) / (t1 - t0 || 1e-6)), pw);
          cur[F.RADIUS] = p.f[F.RADIUS] * lerp(s, e, k);
        });
        note("size over life");
        break;
      }
      case "C_OP_FadeOutSimple": {
        const t = N_(o.m_flFadeOutTime, 0.25), f = field(o, "m_nFieldOutput", F.ALPHA);
        c.ops.push((cur, _c, _n, x) => x.age01 > 1 - t && (cur[f] *= clamp01((1 - x.age01) / (t || 1e-6))));
        note("fade out");
        break;
      }
      case "C_OP_FadeInSimple": {
        const t = N_(o.m_flFadeInTime, 0.25), f = field(o, "m_nFieldOutput", F.ALPHA);
        c.ops.push((cur, _c, _n, x) => x.age01 < t && (cur[f] *= clamp01(x.age01 / (t || 1e-6))));
        note("fade in");
        break;
      }
      case "C_OP_FadeOut":
      case "C_OP_FadeIn": {
        const out = cls === "C_OP_FadeOut";
        const t = (N_(out ? o.m_flFadeOutTimeMin : o.m_flFadeInTimeMin, 0.25) + N_(out ? o.m_flFadeOutTimeMax : o.m_flFadeInTimeMax, 0.25)) / 2;
        c.ops.push((cur, _c, _n, x) => {
          if (out && x.age01 > 1 - t) cur[F.ALPHA] *= clamp01((1 - x.age01) / (t || 1e-6));
          if (!out && x.age01 < t) cur[F.ALPHA] *= clamp01(x.age01 / (t || 1e-6));
        });
        note(out ? "fade out" : "fade in");
        break;
      }
      case "C_OP_FadeAndKill": {
        const fi = N_(o.m_flEndFadeInTime, 0), fo = N_(o.m_flStartFadeOutTime, 1), fe = N_(o.m_flEndFadeOutTime, 1);
        c.ops.push((cur, _c, _n, x) => {
          if (x.age01 < fi) cur[F.ALPHA] *= clamp01(x.age01 / (fi || 1e-6));
          if (x.age01 > fo) cur[F.ALPHA] *= clamp01(1 - (x.age01 - fo) / (fe - fo || 1e-6));
        });
        note("fade and kill");
        break;
      }
      case "C_OP_LerpScalar": {
        const f = field(o, "m_nFieldOutput", F.RADIUS), to = N_(o.m_flOutput, 1) * (angleField(f) ? DEG : 1);
        const t0 = N_(o.m_flStartTime, 0), t1 = N_(o.m_flEndTime, 1);
        c.ops.push((cur, _c, _n, x) => (cur[f] = lerp(cur[f], to, clamp01((x.age01 - t0) / (t1 - t0 || 1e-6)))));
        break;
      }
      case "C_OP_RampScalarLinearSimple":
      case "C_OP_RampScalarLinear": {
        const f = field(o, "m_nField", F.RADIUS), k = angleField(f) ? DEG : 1;
        const rate = (cls.endsWith("Simple") ? N_(o.m_Rate, 0) : (N_(o.m_RateMin, 0) + N_(o.m_RateMax, 0)) / 2) * k;
        // Start / end are seconds of the particle's age.
        const t0 = N_(o.m_flStartTime, 0), t1 = N_(o.m_flEndTime, 1e9);
        c.ops.push((cur, _c, _n, x) => (cur[f] += rate * Math.max(0, Math.min(x.age, t1) - t0)));
        break;
      }
      case "C_OP_ClampScalar": {
        const f = field(o, "m_nFieldOutput", F.RADIUS), lo = N_(o.m_flOutputMin, 0), hi = N_(o.m_flOutputMax, 1);
        c.ops.push((cur) => (cur[f] = Math.max(lo, Math.min(hi, cur[f]))));
        break;
      }
      case "C_OP_SpinUpdate":
        c.ops.push((cur, _c, _n, x) => (cur[F.ROLL] += cur[F.ROLL_SPEED] * x.age));
        note("spin");
        break;
      case "C_OP_Spin":
      case "C_OP_SpinYaw": {
        const rate = N_(o.m_nSpinRateDegrees, 0) * DEG, stop = N_(o.m_fSpinRateStopTime, 0);
        const f = cls === "C_OP_Spin" ? F.ROLL : F.YAW;
        c.ops.push((cur, _c, _n, x) => (cur[f] += rate * (stop > 0 ? Math.min(x.age, stop) : x.age)));
        note("spin");
        break;
      }
      case "C_OP_RemapVelocityToVector":
        if (field(o, "m_nFieldOutput", 21) === 21) {
          c.ops.push((_cur, _c, n, _x, p) => {
            const d = norm([p.vx, p.vy, p.vz]);
            n[0] = d[0]; n[1] = d[1]; n[2] = d[2];
          });
        }
        break;
      case "C_OP_OscillateScalar": {
        const f = field(o, "m_nField", F.ALPHA), r0 = N_(o.m_RateMin, 0), r1 = N_(o.m_RateMax, 0);
        const q0 = N_(o.m_FrequencyMin, 1), q1 = N_(o.m_FrequencyMax, 1);
        c.ops.push((cur, _c, _n, x, p) => (cur[f] += ((lerp(r0, r1, p.rnd) / (Math.PI * 2 * lerp(q0, q1, p.rnd) || 1)) * Math.sin(x.age * Math.PI * 2 * lerp(q0, q1, p.rnd))) * (angleField(f) ? DEG : 1)));
        break;
      }
      default:
        break;
    }
  }

  // ---- the first renderer that draws particles decides how they look
  for (const o of list(r, "m_Renderers")) {
    const cls = String(o._class ?? "");
    if ((cls === "C_OP_RenderStandardLight" || cls === "C_OP_RenderDeferredLight") && !rendered) {
      rendered = true;
      c.draws = true;
      const R = c.render;
      R.kind = "light";
      R.lightIntensity = N_(o.m_flIntensity, 1);
      R.lightRadius = N_(o.m_flRadiusMultiplier, 1) * N_(o.m_flRadiusScale, 1);
      const cs = vec(o.m_vecColorScale, [0, 0, 0], inputs);
      R.lightColor = cs.some((x) => x > 0) ? cs : null;
      note("dynamic light (shown as light on the floor)");
      continue;
    }
    if ((cls === "C_OP_RenderProjected" || cls === "C_OP_RenderDecal") && !rendered) {
      // A decal projected on the ground: drawn as a picture lying on the floor. Its texture is
      // the material's color texture (the app reads it from the material).
      rendered = true;
      c.draws = true;
      const R = c.render;
      R.kind = "decal";
      R.orientation = "flat";
      R.additive = false;
      const mats = list(o, "m_vecProjectedMaterials").map((m) => m.m_hMaterial).filter((m): m is string => typeof m === "string" && !!m);
      const mat = mats[0] ?? (typeof o.m_hMaterial === "string" ? o.m_hMaterial : null);
      c.texture = mat ?? textureOf(o);
      note("ground decal (drawn flat on the floor)");
      continue;
    }
    if (cls !== "C_OP_RenderSprites" && cls !== "C_OP_RenderTrails" && cls !== "C_OP_RenderRopes") {
      if (cls === "C_OP_RenderModels") note("model renderer (not drawn)");
      else if (cls === "C_OP_RenderStandardLight" || cls === "C_OP_RenderDeferredLight") note("dynamic light");
      else if (cls === "C_OP_RenderProjected" || cls === "C_OP_RenderDecal") note("ground decal (not drawn)");
      continue;
    }
    if (rendered) continue;
    rendered = true;
    c.draws = true;
    const ori = typeof o.m_nOrientationType === "string" ? o.m_nOrientationType : "";
    const blend = typeof o.m_nOutputBlendMode === "string" ? o.m_nOutputBlendMode : "";
    const R = c.render;
    R.kind = cls === "C_OP_RenderSprites" ? "sprite" : cls === "C_OP_RenderTrails" ? "trail" : "rope";
    R.orientation = ori.includes("WORLD_Z_ALIGNED") ? "flat" : ori === "PARTICLE_ORIENTATION_ALIGN_TO_PARTICLE_NORMAL" ? "normal" : "screen";
    R.additive = blend.includes("ADD") || o.m_bAdditive === true;
    R.overbright = P_(o.m_flOverbrightFactor) ?? (() => 1);
    R.radiusScale = N_(o.m_flRadiusScale, 1);
    R.minLength = N_(o.m_flMinLength, 0);
    R.maxLength = N_(o.m_flMaxLength, 2000);
    R.animRate = N_(o.m_flAnimationRate, 0.1);
    R.animFps = o.m_bAnimateInFPS === true;
    // Files older than version 10 always play at a fixed rate.
    R.animFitLife = Number(r.m_nBehaviorVersion) >= 10 && o.m_nAnimationType === "ANIMATION_TYPE_FIT_LIFETIME";
    R.forwardShift = Math.max(0, Math.min(1, N_(o.m_flForwardShift, 0)));
    R.maxSize = N_(o.m_flMaxSize, 5000);
    R.startFadeSize = N_(o.m_flStartFadeSize, 5000);
    R.endFadeSize = N_(o.m_flEndFadeSize, 5000);
    R.ropeWorldSize = N_(o.m_flTextureVWorldSize, 10) || 10;
    R.depthBias = N_(o.m_flDepthBias, 0);
    R.gradient = gradientOf(o);
    c.texture = textureOf(o);
    c.extraTextures = list(o, "m_vecTexturesInput")
      .filter((t) => typeof t.m_hTexture === "string" && t.m_hTexture && t.m_hTexture !== c.texture)
      .filter((t) => !t.m_nTextureType || String(t.m_nTextureType).includes("DIFFUSE"))
      .map((t) => t.m_hTexture as string)
      .filter((t) => !/\/mask/.test(t))
      .slice(0, 2);
    c.additive = R.additive;
    note(R.kind === "sprite" ? "sprites" : R.kind === "trail" ? "trails (streaks)" : "ropes (beams)");
  }
  // Rope texture repeats from the particle scalar (e.g. 0..30 over the rope).
  if (c.render.kind === "rope") {
    const ro = list(r, "m_Renderers").find((o) => o._class === "C_OP_RenderRopes");
    if (ro && ro.m_bUseScalarForTextureCoordinate === true) {
      const sf = typeof ro.m_nScalarFieldForTextureCoordinate === "number" ? ro.m_nScalarFieldForTextureCoordinate : F.SCALAR;
      for (const o of [...list(r, "m_Initializers"), ...list(r, "m_Operators")]) {
        if ((o._class === "C_INIT_InitFloat" || o._class === "C_OP_SetFloat") && field(o, "m_nOutputField", 3) === sf && isObj(o.m_InputValue)) {
          const v = o.m_InputValue;
          c.render.ropeTiles = Math.abs((Number(v.m_flOutput1) || 0) - (Number(v.m_flOutput0) || 0)) || null;
        }
      }
    }
  }

  for (const ch of list(r, "m_Children")) {
    if (ch.m_bDisableChild === true || ch.m_bEndCap === true) continue;
    const ref = typeof ch.m_ChildRef === "string" ? ch.m_ChildRef : "";
    if (!ref) continue;
    c.children.push({ path: ref.endsWith("_c") ? ref : ref + "_c", delay: Math.max(0, N_(ch.m_flDelay, 0)) });
  }
  if (c.children.length) note(`${c.children.length} child effect${c.children.length === 1 ? "" : "s"}`);
  // Nothing emitted by name: a parent of child effects draws nothing itself; anything else
  // still shows a default stream so the preview is not blank.
  if (!hasEmitter && c.children.length) {
    c.emits = false;
  } else if (!hasEmitter) {
    c.emitRate = N_(r.m_nInitialParticles, 20);
    note("no emitter found, showing a default stream");
  }
  c.life = [Math.max(0.05, Math.min(c.life[0], c.life[1])), Math.max(0.05, c.life[0], c.life[1])];
  return c;
}

// ---------------------------------------------------------------------------------------------
// Playback

export type P = {
  x: number; y: number; z: number;
  vx: number; vy: number; vz: number;
  age: number;
  /** Spawn number, and how many the burst it came in had. */
  idx: number;
  of: number;
  num01: number;
  /** Initial field values (`F`), color and normal. */
  f: Float64Array;
  c: V3;
  n: V3;
  /** Direction from the spawn center (for rings / spheres). */
  dir: V3;
  seq: number;
  rnd: number;
  /** The parent particle this one sits on (`idx` in the parent), or -1. */
  pidx: number;
};

/** A particle as it looks now. */
export type Look = { r: number; a: number; c: Rgb; roll: number; trail: number; n: V3; age01: number; age: number };

export class Sim {
  t = 0;
  parts: P[] = [];
  private acc = 0;
  private spawned = 0;
  private burstsDone = new Set<number>();
  cfg: Config;
  /** The effect this one is a child of (for particles that start on the parent's particles). */
  parent: Sim | null = null;
  constructor(cfg: Config) {
    this.cfg = cfg;
  }

  reset() {
    this.t = 0;
    this.parts = [];
    this.acc = 0;
    this.spawned = 0;
    this.burstsDone.clear();
  }

  private spawn(of: number) {
    const c = this.cfg;
    if (this.parts.length >= c.maxParticles) return;
    const idx = this.spawned++;
    const p: P = {
      x: 0, y: 0, z: 0, vx: 0, vy: 0, vz: 0, age: 0, idx, of,
      num01: c.maxParticles > 1 ? (idx % c.maxParticles) / (c.maxParticles - 1) : 0,
      f: Float64Array.from(c.base.f),
      c: [...c.base.color] as V3,
      n: [...c.base.normal] as V3,
      dir: [0, 0, 1],
      seq: Math.round(lerp(c.sequence[0], c.sequence[1], Math.random())),
      rnd: Math.random(),
      pidx: -1,
    };
    const ctx: Ctx = { age01: 0, age: 0, num01: p.num01, t: this.t, rnd: p.rnd };
    for (const init of c.inits) init(p, ctx);
    const pp = c.fromParent ? this.parent?.parts : null;
    if (pp && pp.length) {
      const q = pp[idx % pp.length];
      p.x += q.x; p.y += q.y; p.z += q.z;
      p.vx += q.vx; p.vy += q.vy; p.vz += q.vz;
      p.pidx = q.idx;
    }
    p.f[F.LIFE] = Math.max(0.02, p.f[F.LIFE]);
    this.parts.push(p);
  }

  /** False inside a composite effect: the composite restarts every layer together. */
  autoReset = true;

  /** Does the effect end by itself (bursts, or emission with a duration)? */
  get finite() {
    const c = this.cfg;
    return c.emits && c.maintain === 0 && (c.emitDuration > 0 || c.emitRate === 0);
  }

  /** Seconds after which the effect is over and the preview restarts. */
  get cycle() {
    const c = this.cfg;
    const emitEnd = c.emitDuration > 0 ? c.emitStart + c.emitDuration : Math.max(c.emitStart + 3, ...c.bursts.map((b) => b.time + 0.5));
    return emitEnd + c.life[1] + 0.5;
  }

  step(dt: number) {
    const c = this.cfg;
    dt = Math.min(dt, 0.05);
    const t0 = this.t;
    this.t += dt;
    if (!c.emits) return;
    if (this.autoReset && this.t > this.cycle && this.finite) this.reset();
    const active = this.t >= c.emitStart && (c.emitDuration <= 0 || this.t <= c.emitStart + c.emitDuration);
    if (active && c.emitRate > 0) {
      this.acc += c.emitRate * dt;
      while (this.acc >= 1) {
        this.acc -= 1;
        this.spawn(c.maxParticles);
      }
    }
    if (c.maintain > 0 && this.t >= c.emitStart) while (this.parts.length < Math.min(c.maintain, c.maxParticles)) this.spawn(c.maintain);
    c.bursts.forEach((b, i) => {
      if (!this.burstsDone.has(i) && this.t >= b.time && t0 <= b.time + dt) {
        this.burstsDone.add(i);
        const n = Math.min(b.count, c.maxParticles);
        for (let k = 0; k < n; k++) this.spawn(n);
      }
    });
    const mv = c.movement;
    // The game's drag is "fraction of speed lost per 1/30 s".
    const keep = mv ? Math.pow(Math.max(0, 1 - mv.drag), dt * 30) : 1;
    const follow = c.followParent && this.parent ? new Map(this.parent.parts.map((q) => [q.idx, q])) : null;
    for (const p of this.parts) {
      p.age += dt;
      const q = follow && p.pidx >= 0 ? follow.get(p.pidx) : undefined;
      if (q) {
        p.x = q.x; p.y = q.y; p.z = q.z;
        continue;
      }
      if (mv) {
        p.vx = (p.vx + mv.gravity[0] * dt) * keep;
        p.vy = (p.vy + mv.gravity[1] * dt) * keep;
        p.vz = (p.vz + mv.gravity[2] * dt) * keep;
        p.x += p.vx * dt;
        p.y += p.vy * dt;
        p.z += p.vz * dt;
      }
    }
    this.parts = this.parts.filter((p) => p.age < p.f[F.LIFE]);
  }

  private cur = new Float64Array(NF);

  /** A particle's values at this moment: radius, alpha, color (before any recolor), roll, ... */
  look(p: P): Look {
    const c = this.cfg;
    const life = p.f[F.LIFE];
    const ctx: Ctx = { age01: clamp01(p.age / life), age: p.age, num01: p.num01, t: this.t, rnd: p.rnd };
    const cur = this.cur;
    cur.set(p.f);
    const col: V3 = [p.c[0], p.c[1], p.c[2]];
    const n: V3 = [p.n[0], p.n[1], p.n[2]];
    for (const op of c.ops) op(cur, col, n, ctx, p);
    return {
      r: Math.max(0, cur[F.RADIUS]),
      a: clamp01(cur[F.ALPHA]) * clamp01(cur[F.ALPHA2]),
      c: [col[0], col[1], col[2]],
      roll: cur[F.ROLL],
      trail: cur[F.TRAIL],
      n,
      age01: ctx.age01,
      age: p.age,
    };
  }
}
