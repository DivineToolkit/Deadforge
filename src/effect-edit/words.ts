// Plain words for what settings hold, and the changes a control makes to a value.
import type { Choice, Color, Curve, FloatInput, Setting, Source, Value, Vec3, VecInput } from "./model";

const ATTRIBUTES: Record<number, string> = {
  [-1]: "nothing",
  0: "position",
  1: "lifetime",
  2: "position before",
  3: "size",
  4: "roll",
  5: "roll speed",
  6: "color",
  7: "opacity",
  8: "time of birth",
  9: "sequence",
  10: "trail length",
  11: "id",
  12: "yaw",
  13: "second sequence",
  14: "hitbox",
  15: "place on the hitbox",
  16: "second opacity",
  17: "spare vector",
  18: "spare number",
  20: "pitch",
  21: "normal",
  22: "glow color",
  23: "glow opacity",
  26: "spare number 1",
  27: "spare number 2",
  30: "spare vector 2",
  34: "force scale",
  38: "animation frame",
  39: "extra shader value 1",
  40: "extra shader value 2",
};
/** What settings of drawing parts do not do, by the engine's code. */
const IDLE: Record<string, string> = {
  m_nOrientationControlPoint: "It changes nothing in the picture.",
  m_bTintByFOW: "It changes nothing in this version of the game.",
  m_bTintByGlobalLight: "It changes nothing in this version of the game.",
  m_bMaxLuminanceBlendingSequence0: "It changes nothing in this version of the game.",
  m_bSaturateColorPreAlphaBlend: "It changes nothing in this version of the game.",
  m_flDiffuseClamp: "It changes nothing in this version of the game.",
  m_bDrawAsOpaque: "It changes nothing in this version of the game.",
  m_bProjectCharacter: "It does nothing: the material decides what the picture falls on.",
  m_bProjectWorld: "It does nothing: the material decides what the picture falls on.",
  m_bProjectWater: "It does nothing: the material decides what the picture falls on.",
  m_nFogType: "Only “disabled” does something: the fog of the map then leaves it alone.",
  m_bStencilTestExclude: "It does something only when a stencil test ID is set.",
  m_bWriteStencilOnDepthPass: "It does something only when a stencil write ID is set.",
  m_bWriteStencilOnDepthFail: "It does something only when a stencil write ID is set.",
  m_bReverseZBuffering: "When on, it shows only where something solid stands in front of it.",
};
/** What to know about a setting of a drawing part before it is changed; null when it does what it says. */
export const idleText = (cls: string, field: string) => (/^C_OP_Render/.test(cls) && IDLE[field]) || null;
export const attributeName = (n: number) => ATTRIBUTES[n] ?? `value ${n}`;
/** The particle values to choose from, with `now` even when it has no name. */
export function attributes(now: number): [number, string][] {
  const all = Object.keys(ATTRIBUTES).map(Number);
  return [...new Set([...all, now])].sort((a, b) => a - b).map((n) => [n, attributeName(n)]);
}

/** Choices whose names say too little. */
const CHOICES: Record<string, string> = {
  PARTICLE_SET_REPLACE_VALUE: "put in its place",
  PARTICLE_SET_SCALE_INITIAL_VALUE: "multiply the value at birth",
  PARTICLE_SET_ADD_TO_INITIAL_VALUE: "add to the value at birth",
  PARTICLE_SET_RAMP_CURRENT_VALUE: "add this much each second",
  PARTICLE_SET_SCALE_CURRENT_VALUE: "multiply the value now",
  PARTICLE_SET_ADD_TO_CURRENT_VALUE: "add to the value now",
  SCALAR_EXPRESSION_ADD: "first + second",
  SCALAR_EXPRESSION_SUBTRACT: "first − second",
  SCALAR_EXPRESSION_MUL: "first × second",
  SCALAR_EXPRESSION_DIVIDE: "first ÷ second",
  SCALAR_EXPRESSION_INPUT_1: "only the first",
  SCALAR_EXPRESSION_MIN: "the smaller one",
  SCALAR_EXPRESSION_MAX: "the larger one",
  SCALAR_EXPRESSION_MOD: "the rest of first ÷ second",
  SCALAR_EXPRESSION_EQUAL: "1 when they are equal",
  SCALAR_EXPRESSION_GT: "1 when the first is more",
  SCALAR_EXPRESSION_LT: "1 when the first is less",
  VECTOR_EXPRESSION_ADD: "first + second",
  VECTOR_EXPRESSION_SUBTRACT: "first − second",
  VECTOR_EXPRESSION_MUL: "first × second",
  VECTOR_EXPRESSION_DIVIDE: "first ÷ second",
  VECTOR_EXPRESSION_INPUT_1: "only the first",
  VECTOR_EXPRESSION_MIN: "the smaller numbers",
  VECTOR_EXPRESSION_MAX: "the larger numbers",
  VECTOR_EXPRESSION_CROSSPRODUCT: "square to both (cross product)",
  VECTOR_EXPRESSION_LERP: "a blend of both",
  VECTOR_FLOAT_EXPRESSION_DOTPRODUCT: "how alike they point (dot product)",
  VECTOR_FLOAT_EXPRESSION_DISTANCE: "the distance between them",
  VECTOR_FLOAT_EXPRESSION_DISTANCESQR: "the distance, squared",
  VECTOR_FLOAT_EXPRESSION_INPUT1_LENGTH: "the length of the first",
  VECTOR_FLOAT_EXPRESSION_INPUT1_LENGTHSQR: "the length of the first, squared",
  VECTOR_FLOAT_EXPRESSION_INPUT1_NOISE: "smooth noise at the first",
};

/** Choices without the start they share: "ALPHA", "BLEND_ADD" as "alpha", "blend add". Ones the engine only counts with are left out. */
export function choiceNames(choices: string[], now?: Choice): [string, string][] {
  const words = choices.map((c) => c.split("_"));
  let shared = 0;
  if (words.length > 1) while (words.every((w) => w.length > shared + 1 && w[shared] === words[0][shared])) shared++;
  const all = choices.map((c, i): [string, string] => [c, CHOICES[c] ?? words[i].slice(shared).join(" ").toLowerCase()]);
  return all.filter(([c, name]) => c === now || !["invalid", "count", "uninitialized"].includes(name));
}

/** How a number is decided, for the creator. "other" keeps what is there. */
export type How = "fixed" | "random" | "life" | "age" | "point" | "other";
export const HOW: Record<Exclude<How, "other">, string> = {
  fixed: "the same for all",
  random: "random between two",
  life: "over each particle's life",
  age: "over the effect's age",
  point: "from a control point",
};
const CLAMPED = "PF_INPUT_MODE_CLAMPED";
const steady = (f: FloatInput) => f.map.map === "remap" || f.map.map === "direct" || f.map.map === "curve";

export function howOf(f: FloatInput): How {
  const direct = f.map.map === "direct";
  switch (f.source.from) {
    case "literal":
      return direct ? "fixed" : "other";
    case "random":
      return direct ? "random" : "other";
    case "particle_life":
      return steady(f) ? "life" : "other";
    case "effect_age":
      return steady(f) ? "age" : "other";
    case "point":
      return steady(f) || f.map.map === "times" ? "point" : "other";
    default:
      return "other";
  }
}

/** The least and the most a number can be, as far as the input tells. */
export function rangeOf(f: FloatInput): [number, number] {
  if (f.map.map === "remap" || f.map.map === "remap_biased") return f.map.output;
  if (f.map.map === "curve" && f.map.curve.keys.length) return [f.map.curve.keys[0].y, f.map.curve.keys[f.map.curve.keys.length - 1].y];
  const times = f.map.map === "times" ? f.map.factor : 1;
  if (f.source.from === "literal") return [f.source.value * times, f.source.value * times];
  if (f.source.from === "random" || f.source.from === "random_biased") return [f.source.min * times, f.source.max * times];
  if (f.source.from === "noise") return f.source.output;
  return [0, 1];
}

/** The same number decided another way. What carries over is kept: a fixed 5 becomes 5 to 5. */
export function withHow(f: FloatInput, how: Exclude<How, "other">): FloatInput {
  const [a, b] = rangeOf(f);
  const over = (from: "particle_life" | "effect_age"): FloatInput => ({ source: { from }, map: { map: "remap", input: [0, 1], output: [a, b], mode: CLAMPED } });
  if (how === "fixed") return { source: { from: "literal", value: a }, map: { map: "direct" } };
  if (how === "random") return { source: { from: "random", min: a, max: b, mode: "PF_RANDOM_MODE_CONSTANT", seed: 0, sign_flip: false }, map: { map: "direct" } };
  if (how === "life") return over("particle_life");
  if (how === "age") return over("effect_age");
  return { source: { from: "point", point: 1, component: 0 }, map: { map: "direct" } };
}

const SOURCES: Record<Source["from"], string> = {
  unset: "Not decided",
  literal: "A fixed number",
  random: "Random",
  random_biased: "Random, more often near one end",
  effect_age: "The effect's age in seconds",
  endcap_age: "The seconds since the effect was told to end",
  particle_age: "The particle's age in seconds",
  particle_life: "How far the particle is through its life",
  particle_speed: "The particle's speed",
  particle_number_share: "The particle's place among all, 0 to 1",
  particle_number: "The particle's number",
  rope_place: "The particle's place in its rope",
  rope_share: "The place along the rope, 0 to 1",
  point: "A number of a control point",
  point_change_age: "The seconds since a control point changed",
  point_speed: "The speed of a control point",
  point_distance: "The distance to a control point",
  noise: "Smooth noise",
  attribute: "A value of the particle",
  attribute_at_birth: "A value of the particle at its birth",
  vector_attribute: "One number of a vector of the particle",
  other: "A way this version cannot show",
};
export const sourceName = (s: Source) => SOURCES[s.from] + ("reverse" in s && s.reverse ? ", from the last" : "");

/** How three numbers are decided. */
export type VecHow = "color" | "fixed" | "random" | "gradient" | "point" | "components" | "other";
export const VEC_HOW: Record<Exclude<VecHow, "other">, string> = {
  color: "one color",
  fixed: "the same for all",
  random: "random between two",
  gradient: "a gradient",
  point: "from a control point",
  components: "each number on its own",
};
export function vecHowOf(v: VecInput): VecHow {
  return v.from === "literal" ? "fixed" : v.from === "color" || v.from === "random" || v.from === "gradient" || v.from === "point" || v.from === "components" ? v.from : "other";
}
const VEC_SOURCES: Partial<Record<VecInput["from"], string>> = {
  unset: "Not decided",
  attribute: "A value of the particle",
  attribute_at_birth: "A value of the particle at its birth",
  velocity: "The particle's speed and direction",
  point_position: "A place seen from a control point",
  point_direction: "A direction seen from a control point",
  point_delta: "The way from one control point to another",
  between: "Between two values",
  random_offset: "A value of the particle, moved at random",
};
export const vecSourceName = (v: VecInput) => VEC_SOURCES[v.from] ?? "A way this version cannot show";

const byte = (n: number) => Math.min(255, Math.max(0, Math.round(n)));
const literal = (value: number): FloatInput => ({ source: { from: "literal", value }, map: { map: "direct" } });
/** The first and the last of what the input can be, as numbers: the engine takes a colour of 255 as 1. */
function ends(v: VecInput): [Vec3, Vec3] {
  const rgb = (c: Color): Vec3 => [c[0] / 255, c[1] / 255, c[2] / 255];
  switch (v.from) {
    case "literal":
      return [v.value, v.value];
    case "color":
      return [rgb(v.color), rgb(v.color)];
    case "random":
      return [v.min, v.max];
    case "gradient":
      return v.stops.length ? [rgb(v.stops[0].color), rgb(v.stops[v.stops.length - 1].color)] : [[1, 1, 1], [1, 1, 1]];
    case "between":
      return v.output;
    case "components": {
      const all = v.parts.map(rangeOf);
      return [all.map((r) => r[0]) as Vec3, all.map((r) => r[1]) as Vec3];
    }
    default:
      return [[0, 0, 0], [0, 0, 0]];
  }
}
export function withVecHow(v: VecInput, how: Exclude<VecHow, "other">): VecInput {
  const [a, b] = ends(v);
  const color = (x: Vec3): Color => [...x.map((n) => byte(n * 255)), 255];
  if (how === "color") return { from: "color", color: color(a) };
  if (how === "fixed") return { from: "literal", value: a };
  if (how === "random") return { from: "random", min: a, max: b };
  if (how === "gradient")
    return { from: "gradient", input: { source: { from: "particle_life" }, map: { map: "direct" } }, range: [0, 1], stops: [{ position: 0, color: color(a) }, { position: 1, color: color(b) }] };
  if (how === "components") return { from: "components", parts: [literal(a[0]), literal(a[1]), literal(a[2])] };
  return { from: "point", point: 1, scale: [1, 1, 1] };
}

/** A curve through these points: straight between them. */
export function straight(points: [number, number][]): Curve {
  const p = [...points].sort((a, b) => a[0] - b[0]);
  const slope = (i: number) => (p[i] && p[i + 1] && p[i + 1][0] > p[i][0] ? (p[i + 1][1] - p[i][1]) / (p[i + 1][0] - p[i][0]) : 0);
  const [xs, ys] = [p.map((k) => k[0]), p.map((k) => k[1])];
  return {
    keys: p.map(([x, y], i) => ({ x, y, slope_in: slope(i ? i - 1 : 0), slope_out: slope(i < p.length - 1 ? i : i - 1) })),
    tangents: p.map(() => ["CURVE_TANGENT_LINEAR", "CURVE_TANGENT_LINEAR"]),
    min: [Math.min(...xs), Math.min(...ys)],
    max: [Math.max(...xs), Math.max(...ys)],
  };
}

const digits = (v: number) => String(Number(v.toFixed(Math.abs(v) < 0.1 ? 4 : 3)));
/** A value in a few words, for the list of changes. */
export function brief(v: Value): string {
  switch (v.kind) {
    case "bool":
      return v.on ? "on" : "off";
    case "int":
    case "float":
      return digits(v.value);
    case "choice":
      return CHOICES[v.choice] ?? String(v.choice).toLowerCase().replace(/_/g, " ");
    case "vector":
      return v.value.map(digits).join(", ");
    case "color":
      return v.color.slice(0, 3).join(", ");
    case "text":
      return v.text || "nothing";
    case "file":
      return v.name.split("/").pop() || "no file";
    case "float_input": {
      const [a, b] = rangeOf(v).map(digits);
      const how = howOf(v);
      const times = v.map.map === "times" ? ` times ${digits(v.map.factor)}` : "";
      if (v.source.from === "literal" && times) return digits(v.source.value) + times;
      if (how === "point" && v.source.from === "point") return `control point ${v.source.point}${times}`;
      return how === "fixed" ? a : how === "other" ? sourceName(v.source).toLowerCase() + times : `${a} to ${b}${how === "random" ? ", random" : ` ${HOW[how]}`}`;
    }
    case "vec_input": {
      const how = vecHowOf(v.input);
      if (v.input.from === "color") return v.input.color.slice(0, 3).join(", ");
      if (v.input.from === "point") return `control point ${v.input.point} times ${v.input.scale.map(digits).join(", ")}`;
      if (v.input.from === "literal") return v.input.value.map(digits).join(", ");
      return how === "other" ? vecSourceName(v.input).toLowerCase() : VEC_HOW[how];
    }
    case "transform":
    case "model":
      return `control point ${v.point}`;
    case "curve":
      return "a curve";
    case "gradient":
      return "a gradient";
    case "list":
      return v.items.length === 1 ? "1 entry" : `${v.items.length} entries`;
    case "object":
      return "other settings";
    case "null":
      return "nothing";
  }
}

/** What to begin with where the file and the game's own value tell nothing; null when only the game knows. */
export function blank(s: Pick<Setting, "takes" | "choices">): Value | null {
  switch (s.takes) {
    case "bool":
      return { kind: "bool", on: false };
    case "int":
    case "attribute":
      return { kind: "int", value: 0 };
    case "float":
      return { kind: "float", value: 0 };
    case "choice":
      return s.choices?.length ? { kind: "choice", choice: s.choices[0] } : null;
    case "vector":
      return { kind: "vector", value: [0, 0, 0] };
    case "color":
      return { kind: "color", color: [255, 255, 255, 255] };
    case "text":
      return { kind: "text", text: "" };
    case "file":
      return { kind: "file", name: "" };
    case "float_input":
      return { kind: "float_input", ...literal(0) };
    case "vec_input":
      return { kind: "vec_input", input: { from: "literal", value: [0, 0, 0] } };
    case "curve":
      return { kind: "curve", ...straight([[0, 0], [1, 1]]) };
    case "gradient":
      return { kind: "gradient", stops: [{ position: 0, color: [255, 255, 255, 255] }, { position: 1, color: [255, 255, 255, 0] }] };
    default:
      return null;
  }
}
