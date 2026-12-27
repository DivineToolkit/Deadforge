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
const functions: Record<string, (...x: number[]) => number> = {
  "+": (a, b) => a + b,
  "-": (a, b) => a - b,
  "*": (a, b) => a * b,
  "/": (a, b) => a / b,
  neg: a => -a,
  sin: a => Math.sin(a),
  cos: a => Math.cos(a),
  abs: a => Math.abs(a),
  frac: a => a - Math.floor(a),
  floor: a => Math.floor(a),
  saturate: a => min(max(a, 0), 1),
  clamp: (a, lo, hi) => min(max(a, lo), hi),
  lerp: (a, b, t) => a + (b - a) * t,
  min: (a, b) => min(a, b),
  max: (a, b) => max(a, b),
  first: (a, _) => a,
  second: (_, b) => b,
  RemapVal: (v, a, b, c, d) => (a === b ? (v >= b ? d : c) : c + (d - c) * (v - a) / (b - a)),
};

export function valueAt(code: Code, time: number): number {
  if (typeof code === "number") return code;
  const stack: number[] = [];
  const kept: number[] = [];
  for (const op of code) {
    if (typeof op === "number") stack.push(op);
    else if (op === "time") stack.push(time);
    else if (op.startsWith("store")) kept[+op.slice(5)] = stack.pop()!;
    else if (op.startsWith("load")) stack.push(kept[+op.slice(4)]);
    else {
      const f = functions[op];
      stack.push(f(...stack.splice(stack.length - f.length)));
    }
  }
  return stack[0];
}

export const changes = (code?: Code) => Array.isArray(code);
export const moves = (flow?: Flow) => !!flow && (!!flow.speed || changes(flow.angle) || [...(flow.scale ?? []), ...(flow.shift ?? [])].some(changes));

/** The matrix that takes a vertex's texture coordinates to where the game reads the texture. */
export function place(flow: Flow, time: number, out: Matrix3): Matrix3 {
  const { speed = [0, 0], every, scale = [1, 1], shift = [0, 0] } = flow;
  const [sx, sy, dx, dy] = [...scale, ...shift].map(s => valueAt(s, time));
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
