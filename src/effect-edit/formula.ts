// What the parts that work something out do, in one line.
import { attributeName, brief } from "./words.ts";
import type { FloatInput, Setting, Value, VecInput } from "./model.ts";

/** The sign or words for each way to work it out; `a`, `b` and `t` are what goes in. */
const WAYS: Record<string, (a: string, b: string, t: string) => string> = {
  SCALAR_EXPRESSION_ADD: (a, b) => `${a} + ${b}`,
  SCALAR_EXPRESSION_SUBTRACT: (a, b) => `${a} − ${b}`,
  SCALAR_EXPRESSION_MUL: (a, b) => `${a} × ${b}`,
  SCALAR_EXPRESSION_DIVIDE: (a, b) => `${a} ÷ ${b}`,
  SCALAR_EXPRESSION_INPUT_1: (a) => a,
  SCALAR_EXPRESSION_MIN: (a, b) => `the smaller of ${a} and ${b}`,
  SCALAR_EXPRESSION_MAX: (a, b) => `the larger of ${a} and ${b}`,
  SCALAR_EXPRESSION_MOD: (a, b) => `what is left of ${a} after whole parts of ${b}`,
  SCALAR_EXPRESSION_EQUAL: (a, b) => `1 while ${a} equals ${b}, else 0`,
  SCALAR_EXPRESSION_GT: (a, b) => `1 while ${a} is more than ${b}, else 0`,
  SCALAR_EXPRESSION_LT: (a, b) => `1 while ${a} is less than ${b}, else 0`,
  VECTOR_EXPRESSION_ADD: (a, b) => `${a} + ${b}`,
  VECTOR_EXPRESSION_SUBTRACT: (a, b) => `${a} − ${b}`,
  VECTOR_EXPRESSION_MUL: (a, b) => `${a} × ${b}, each number on its own`,
  VECTOR_EXPRESSION_DIVIDE: (a, b) => `${a} ÷ ${b}, each number on its own`,
  VECTOR_EXPRESSION_INPUT_1: (a) => a,
  VECTOR_EXPRESSION_MIN: (a, b) => `the smaller numbers of ${a} and ${b}`,
  VECTOR_EXPRESSION_MAX: (a, b) => `the larger numbers of ${a} and ${b}`,
  VECTOR_EXPRESSION_CROSSPRODUCT: (a, b) => `a direction square to both ${a} and ${b}`,
  VECTOR_EXPRESSION_LERP: (a, b, t) => `between ${a} at 0 and ${b} at 1, by ${t}`,
  VECTOR_FLOAT_EXPRESSION_DOTPRODUCT: (a, b) => `how far ${a} and ${b} point the same way, times their lengths`,
  VECTOR_FLOAT_EXPRESSION_DISTANCE: (a, b) => `the distance from ${a} to ${b}`,
  VECTOR_FLOAT_EXPRESSION_DISTANCESQR: (a, b) => `the distance from ${a} to ${b}, squared`,
  VECTOR_FLOAT_EXPRESSION_INPUT1_LENGTH: (a) => `the length of ${a}`,
  VECTOR_FLOAT_EXPRESSION_INPUT1_LENGTHSQR: (a) => `the length of ${a}, squared`,
  VECTOR_FLOAT_EXPRESSION_INPUT1_NOISE: (a) => `smooth noise at ${a}`,
};
const ALONE = /_INPUT_?1(_\w+)?$/;
const AXES = ["x", "y", "z"];

/** One thing that goes in, short enough for a line. */
function term(v: Value | null | undefined): string {
  if (!v) return "0";
  if (v.kind === "float_input") return number(v);
  if (v.kind === "vec_input") return vector(v.input);
  return brief(v);
}
const inside = (text: string) => (/[ ,]/.test(text) && !/^control point \d+$/.test(text) ? `(${text})` : text);

function number(f: FloatInput): string {
  const s = f.source;
  const named =
    s.from === "attribute"
      ? attributeName(s.attribute)
      : s.from === "attribute_at_birth"
        ? `${attributeName(s.attribute)} at birth`
        : s.from === "vector_attribute"
          ? `${AXES[s.component] ?? ""} of ${attributeName(s.attribute)}`
          : s.from === "point"
            ? `${AXES[s.component] ?? ""} of control point ${s.point}`
            : null;
  if (s.from === "unset") return "0";
  if (!named) return inside(brief({ kind: "float_input", ...f }));
  if (f.map.map === "direct") return inside(named);
  if (f.map.map === "times") return f.map.factor === 1 ? inside(named) : `(${named} × ${Number(f.map.factor.toFixed(4))})`;
  return `(${named}, remapped)`;
}

function vector(v: VecInput): string {
  const times = (name: string, scale: number[]) => (scale.every((n) => n === 1) ? inside(name) : `(${name} × ${scale.map((n) => Number(n.toFixed(4))).join(", ")})`);
  if (v.from === "unset") return "0";
  if (v.from === "attribute") return times(attributeName(v.attribute), v.scale);
  if (v.from === "attribute_at_birth") return times(`${attributeName(v.attribute)} at birth`, v.scale);
  if (v.from === "point") return times(`control point ${v.point}`, v.scale);
  if (v.from === "components") return `(${v.parts.map(number).join(", ")})`;
  return inside(brief({ kind: "vec_input", input: v }));
}

export type Formula = { text: string; /** What goes in but counts for nothing. */ idle: string[] };

/** What an expression part does; null for other parts. */
export function formulaOf(cls: string, settings: Setting[]): Formula | null {
  if (!/Expression$/.test(cls)) return null;
  const value = (...names: string[]) => settings.find((s) => names.includes(s.field))?.value;
  const way = value("m_nExpression");
  const work = way?.kind === "choice" ? WAYS[String(way.choice)] : undefined;
  if (way?.kind !== "choice" || !work) return null;
  const name = String(way.choice);
  const second = value("m_flInput2", "m_vInput2", "m_vecInput2");
  const by = value("m_flLerp");
  let what = work(term(value("m_flInput1", "m_vInput1", "m_vecInput1")), term(second), term(by));
  const whole = (field: string) => {
    const v = value(field);
    return v?.kind === "int" ? v.value : 0;
  };
  const normal = value("m_bNormalizedOutput");
  if (normal?.kind === "bool" && normal.on) what += ", made 1 long";
  const remap = value("m_flOutputRemap");
  const method = value("m_nSetMethod");
  const remapped = remap?.kind === "float_input" && remap.map.map !== "direct";
  // These two remap what the set method gives, not what goes into it.
  const late = remapped && cls.includes("FloatAttributeToVector") && method?.kind === "choice" && method.choice !== "PARTICLE_SET_REPLACE_VALUE";
  if (remapped && !late) what += ", then remapped";
  const idle = [ALONE.test(name) && second && "the second input", !name.endsWith("_LERP") && by && settings.some((s) => s.field === "m_flLerp" && s.state === "stored") && "the blend"].filter((x) => !!x) as string[];
  return { text: sentence(cls, whole, method, what) + partly(value("m_flInterpolation")) + (late ? ` The new ${attributeName(whole("m_nOutputField"))} is then remapped${cls.startsWith("C_OP_") ? ", each time anew" : ""}.` : ""), idle };
}

/** How far each step goes from the old number to the new one; at 1 that is all the way. */
function partly(share: Value | null | undefined): string {
  if (share?.kind !== "float_input") return "";
  if (share.source.from !== "literal") return ` At each step it goes only part of the way there: ${number(share).replace(/^\((.*)\)$/, "$1")}, where 1 is all of it.`;
  const part = share.source.value;
  if (part >= 1) return "";
  return part <= 0 ? " Its interpolation is 0, so it never gets there." : ` At each step it goes only ${Number((part * 100).toFixed(1))}% of the way there.`;
}

function sentence(cls: string, whole: (field: string) => number, method: Value | null | undefined, what: string): string {
  if (cls.includes("ControlPointField")) return `${AXES[whole("m_nOutVectorField")] ?? "A number"} of control point ${whole("m_nOutputCP")} becomes ${what}.`;
  if (cls.includes("ControlPoint")) return `Control point ${whole("m_nOutputCP")} becomes ${what}.`;
  const field = attributeName(whole("m_nOutputField"));
  const Field = field[0].toUpperCase() + field.slice(1);
  // At birth nothing goes on.
  const always = cls.startsWith("C_OP_") ? " at every step" : "";
  switch (method?.kind === "choice" ? method.choice : null) {
    case "PARTICLE_SET_SCALE_INITIAL_VALUE":
      return `${Field} becomes what it was at birth, times this: ${what}.`;
    case "PARTICLE_SET_ADD_TO_INITIAL_VALUE":
      return `${Field} becomes what it was at birth, plus this: ${what}.`;
    case "PARTICLE_SET_RAMP_CURRENT_VALUE":
      return `${Field} changes each second by this: ${what}.`;
    case "PARTICLE_SET_SCALE_CURRENT_VALUE":
      return `${Field} is multiplied${always} by this: ${what}.`;
    case "PARTICLE_SET_ADD_TO_CURRENT_VALUE":
      return `${Field} grows${always} by this: ${what}.`;
    default:
      return `${Field} becomes ${what}.`;
  }
}
