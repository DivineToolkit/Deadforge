// The few settings most changes need, from whichever parts hold them.
import type { Doc, On, Setting } from "./model";
import { SYSTEM, onPart } from "./model.ts";

/** `of`: the class of the part it is in; null for the emitter itself. */
export type Basic = { label: string; on: On; setting: Setting; of: string | null };

/** By class: fields with what they are to a creator. */
const FIELDS: Record<string, [field: string, label: string][]> = {
  C_OP_InstantaneousEmitter: [["m_nParticlesToEmit", "Amount"]],
  C_OP_ContinuousEmitter: [["m_flEmitRate", "Amount a second"], ["m_flEmissionDuration", "Keeps coming for"]],
  C_OP_MaintainEmitter: [["m_nParticlesToMaintain", "Amount"]],
  C_INIT_RandomColor: [["m_ColorMin", "Colour from"], ["m_ColorMax", "Colour to"]],
  C_INIT_CreateWithinSphereTransform: [["m_fRadiusMax", "Starts within"], ["m_fSpeedMin", "Speed from"], ["m_fSpeedMax", "Speed to"]],
  C_INIT_RingWave: [["m_flInitialRadius", "Ring size"], ["m_flInitialSpeedMin", "Speed from"], ["m_flInitialSpeedMax", "Speed to"]],
  C_OP_ColorInterpolate: [["m_ColorFade", "Colour later"]],
  C_OP_InterpolateRadius: [["m_flStartScale", "Size at the start, times"], ["m_flEndScale", "Size at the end, times"]],
  C_OP_RenderSprites: [["m_flOverbrightFactor", "Brightness"], ["m_flRadiusScale", "Drawn size, times"], ["m_vecColorScale", "Colour tint"]],
  C_OP_RenderRopes: [["m_flOverbrightFactor", "Brightness"], ["m_flRadiusScale", "Drawn size, times"], ["m_vecColorScale", "Colour tint"]],
  C_OP_RenderTrails: [["m_flOverbrightFactor", "Brightness"], ["m_flRadiusScale", "Drawn size, times"], ["m_vecColorScale", "Colour tint"]],
};
/** Parts that write one value of the particle: what each value is to a creator. */
const WRITES: Record<string, string> = { C_INIT_InitFloat: "m_InputValue", C_INIT_InitVec: "m_InputValue" };
const VALUES: Record<number, string> = { 1: "Lifetime", 3: "Size", 5: "Turning speed", 6: "Colour", 7: "Opacity" };
/** What the emitter gives every particle when no part does. */
const CONSTANTS: [field: string, attribute: number][] = [
  ["m_ConstantColor", 6],
  ["m_flConstantRadius", 3],
  ["m_flConstantLifespan", 1],
];
const ORDER = ["Colour", "Size", "Amount", "Keeps", "Lifetime", "Speed", "Brightness"];

/** Parts whose settings `basicsOf` needs. */
export const basicParts = (doc: Doc): { on: On; class: string }[] =>
  doc.lists.flatMap((l) => l.parts.filter((p) => p.enabled && (p.class in FIELDS || p.class in WRITES)).map((p) => ({ on: onPart(l, p), class: p.class })));

export function basicsOf(system: Setting[], parts: { on: On; class: string; settings: Setting[] }[]): Basic[] {
  const out: Basic[] = [];
  const written = new Set<number>();
  for (const { on, class: of, settings } of parts) {
    const get = (field: string) => settings.find((s) => s.field === field);
    for (const [field, label] of FIELDS[of] ?? []) {
      const setting = get(field);
      // Those the file leaves alone stay with the rest, but for the main one of the part.
      if (setting && (setting.state === "stored" || field === FIELDS[of][0][0])) out.push({ label, on, setting, of });
    }
    if (of === "C_INIT_RandomColor") written.add(6);
    const output = get("m_nOutputField")?.value;
    const setting = WRITES[of] && get(WRITES[of]);
    if (setting && output?.kind === "int") {
      written.add(output.value);
      if (VALUES[output.value]) out.push({ label: VALUES[output.value], on, setting, of });
    }
  }
  for (const [field, attribute] of CONSTANTS) {
    const setting = system.find((s) => s.field === field);
    if (setting && !written.has(attribute)) out.push({ label: VALUES[attribute], on: SYSTEM, setting, of: null });
  }
  const rank = (b: Basic) => {
    const i = ORDER.findIndex((o) => b.label.startsWith(o));
    return i < 0 ? ORDER.length : i;
  };
  return out.map((b, i) => ({ b, i })).sort((x, y) => rank(x.b) - rank(y.b) || x.i - y.i).map((x) => x.b);
}
