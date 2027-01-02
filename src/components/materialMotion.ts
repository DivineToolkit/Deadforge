import type { Matrix3 } from "three";

/** A number, or the material's formula for it: values and operators, each taking the last values left. */
export type Code = number | (number | string)[];

/** How a texture lies on the model and scrolls over it. */
export type Flow = {
  /** Texture lengths a second. */
  speed?: [Code, Code];
  /** Moves in steps of so many seconds. */
  every?: number;
  scale?: [Code, Code];
  /** In degrees. */
  angle?: Code;
  shift?: [Code, Code];
};

const min = (a: number, b: number) => (a < b ? a : b);
const max = (a: number, b: number) => (a > b ? a : b);
const sat = (x: number) => min(max(x, 0), 1);
const truth = (b: boolean) => (b ? 1 : 0);

/** Every value has four numbers; most of what works on them takes each on its own. */
type Four = number[];
type Fn = [args: number, f: (...x: Four[]) => Four];
const each = (f: (...x: number[]) => number): Fn => [f.length, (...x) => [0, 1, 2, 3].map(i => f(...x.map(v => v[i])))];
const all = (x: number): Four => [x, x, x, x];
const dot = (n: number): Fn => [2, (a, b) => all(a.slice(0, n).reduce((sum, x, i) => sum + x * b[i], 0))];
const long = (v: Four) => Math.hypot(v[0], v[1], v[2]);
const unit = (v: Four, none: Four) => { const l = long(v); return l ? [v[0] / l, v[1] / l, v[2] / l, v[3]] : none; };
// The colour's three numbers, held to 0..1.
const tone = (f: (x: number) => number): Fn => [1, v => [...v.slice(0, 3).map(x => f(sat(x))), v[3]]];

const functions: Record<string, Fn> = {
  "+": each((a, b) => a + b),
  "-": each((a, b) => a - b),
  "*": each((a, b) => a * b),
  "/": each((a, b) => a / b),
  "%": each((a, b) => (a / b - Math.floor(a / b)) * b),
  neg: each(a => -a),
  "|": each((a, b) => truth(a !== 0 || b !== 0)),
  "&": each((a, b) => truth(a !== 0 && b !== 0)),
  "!": each(a => truth(a === 0)),
  "==": each((a, b) => truth(a === b)),
  "!=": each((a, b) => truth(a !== b)),
  ">": each((a, b) => truth(a > b)),
  ">=": each((a, b) => truth(a >= b)),
  "<": each((a, b) => truth(a < b)),
  "<=": each((a, b) => truth(a <= b)),
  sin: each(a => Math.sin(a)),
  cos: each(a => Math.cos(a)),
  tan: each(a => Math.tan(a)),
  frac: each(a => a - Math.floor(a)),
  floor: each(a => Math.floor(a)),
  ceil: each(a => Math.ceil(a)),
  saturate: each(sat),
  clamp: each((a, lo, hi) => min(max(a, lo), hi)),
  lerp: each((a, b, t) => a + (b - a) * t),
  dot4: dot(4),
  dot3: dot(3),
  dot2: dot(2),
  log: each(a => Math.log(a)),
  log2: each(a => Math.log2(a)),
  log10: each(a => Math.log10(a)),
  exp: each(a => Math.exp(a)),
  exp2: each(a => 2 ** a),
  sqrt: each(a => Math.sqrt(a)),
  rsqrt: each(a => 1 / Math.sqrt(a)),
  sign: each(a => (a === 0 ? 0 : a < 0 ? -1 : 1)),
  abs: each(a => Math.abs(a)),
  pow: each((a, b) => a ** b),
  step: each((a, b) => truth(a >= b)),
  smoothstep: each((lo, hi, x) => { const t = sat((x - lo) / (hi - lo)); return (3 - 2 * t) * t * t; }),
  float4: [4, (x, y, z, w) => [x[0], y[0], z[0], w[0]]],
  float3: [3, (x, y, z) => [x[0], y[0], z[0], 0]],
  float2: [2, (x, y) => [x[0], y[0], 0, 0]],
  min: each(min),
  max: each(max),
  SrgbLinearToGamma: tone(x => (x <= 0.0031308 ? x * 12.92 : x ** (1 / 2.4) * 1.055 - 0.055)),
  SrgbGammaToLinear: tone(x => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4)),
  normalize: [1, v => unit(v, [0, 0, 0, v[3]])],
  normalize_safe: [1, v => unit(v, [0, 0, 1, v[3]])],
  length: [1, v => [long(v), long(v), long(v), v[3]]],
  sqr: each(a => a * a),
  rotation2d: [1, ([a]) => [Math.cos(a), -Math.sin(a), Math.sin(a), Math.cos(a)]],
  rotate2d: [2, ([x, y, z, w], [a]) => [x * Math.cos(a) - y * Math.sin(a), x * Math.sin(a) + y * Math.cos(a), z, w]],
  sincos: [1, ([a]) => [Math.sin(a), Math.cos(a), -Math.sin(a), -Math.cos(a)]],
  Remap01ScaleOffset: [1, ([lo, hi]) => (lo === hi ? [0, 1, 0, 0] : [1 / (hi - lo), -lo / (hi - lo), 0, 0])],
  radians: each(a => a * Math.PI / 180),
  degrees: each(a => a * 180 / Math.PI),
  RemapVal: each((v, a, b, c, d) => (a === b ? (v >= b ? d : c) : c + (d - c) * (v - a) / (b - a))),
  RemapValClamped: each((v, a, b, c, d) => (a === b ? (v >= b ? d : c) : c + (d - c) * sat((v - a) / (b - a)))),
};

/** A formula that never ends is left after so many steps, as at 0. */
const STEPS = 10_000;

/** The first number of what a formula makes. `go`, `if` and `call` name places in the list. */
export function valueAt(code: Code, time: number): number {
  if (typeof code === "number") return code;
  const stack: Four[] = [];
  const kept: Four[] = [];
  const back: number[] = [];
  let steps = 0;
  for (let i = 0; i < code.length; ) {
    if (++steps > STEPS) return 0;
    const op = code[i++];
    if (typeof op === "number") { stack.push(all(op)); continue; }
    const [word, a, b] = op.split(" ");
    if (word === "time") stack.push(all(time));
    else if (word === "go") i = +a;
    else if (word === "if") i = stack.pop()![0] !== 0 ? +a : +b;
    else if (word === "call") { back.push(i); i = +a; }
    else if (word === "return") i = back.pop()!;
    else if (word === "swizzle") { const v = stack.pop()!; stack.push([0, 2, 4, 6].map(at => v[(+a >> at) & 3])); }
    else if (word.startsWith("store")) kept[+word.slice(5)] = stack.pop()!;
    else if (word.startsWith("load")) stack.push(kept[+word.slice(4)]);
    else {
      const [args, f] = functions[word];
      stack.push(f(...stack.splice(stack.length - args)));
    }
  }
  return stack[0][0];
}

export const changes = (code?: Code) => Array.isArray(code);
export const moves = (flow?: Flow) => !!flow && (!!flow.speed || changes(flow.angle) || [...(flow.scale ?? []), ...(flow.shift ?? [])].some(changes));

/** The matrix that takes a vertex's texture coordinates to where the game reads the texture. */
export function place(flow: Flow, time: number, out: Matrix3): Matrix3 {
  const { speed = [0, 0], every, scale = [1, 1], shift = [0, 0] } = flow;
  const [sx, sy] = scale.map(s => valueAt(s, time));
  // Whole lengths of a texture that repeats only cost precision.
  const [dx, dy] = shift.map(s => valueAt(s, time) % 1);
  const t = every ? even(time / every) * every : time;
  const [u, v] = speed.map(s => valueAt(s, time) * t).map(s => s - Math.floor(s));
  const a = valueAt(flow.angle ?? 0, time) * Math.PI / 180;
  const [c, s] = [Math.cos(a), Math.sin(a)];
  const x = dx + 0.5 - 0.5 * sx * (c - s);
  const y = dy + 0.5 - 0.5 * sy * (s + c);
  return out.set(sx * c, -sx * s, sx * (c * u - s * v) + x, sy * s, sy * c, sy * (s * u + c * v) + y, 0, 0, 1);
}

// Halves go to the even number, as on the graphics card.
function even(x: number) {
  const r = Math.round(x);
  return r - x === 0.5 && r % 2 ? r - 1 : r;
}
