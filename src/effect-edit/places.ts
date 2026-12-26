// A place of its own for each new particle: the arithmetic behind the panel.
import type { Doc, Places, Vec3 } from "./model";

/** As many as the backend takes. */
export const MOST_PLACES = 30;

export type Shape = "row" | "ring" | "grid";
export const SHAPES: [Shape, string][] = [
  ["row", "Row"],
  ["ring", "Ring"],
  ["grid", "Grid"],
];

const neat = (v: number) => Math.round(v * 100) / 100 || 0;
/** `n` places on the ground around the middle, each `apart` from the next. */
export function arranged(shape: Shape, n: number, apart: number): Vec3[] {
  const all = Array.from({ length: n }, (_, i) => i);
  // The first is on the left: that is where y grows.
  if (shape === "row") return all.map((i) => [0, neat(((n - 1) / 2 - i) * apart), 0]);
  if (shape === "ring") {
    const radius = n < 2 ? 0 : apart / (2 * Math.sin(Math.PI / n));
    return all.map((i) => [neat(radius * Math.cos((2 * Math.PI * i) / n)), neat(radius * Math.sin((2 * Math.PI * i) / n)), 0]);
  }
  const wide = Math.ceil(Math.sqrt(n));
  const deep = Math.ceil(n / wide);
  return all.map((i) => [neat(((deep - 1) / 2 - Math.floor(i / wide)) * apart), neat(((wide - 1) / 2 - (i % wide)) * apart), 0]);
}

/** One more, as far from the last as that is from the one before. */
export function oneMore(at: Vec3[]): Vec3[] {
  const [before, last] = [at[at.length - 2], at[at.length - 1] ?? [0, 0, 0]];
  const step = before && last.map((v, a) => v - before[a]);
  const by = step?.some(Boolean) ? step : [0, -20, 0];
  return [...at, last.map((v, a) => neat(v + by[a])) as Vec3];
}

/** Whether particles keep coming, so that more come than there are places. */
export const keepsComing = (doc: Pick<Doc, "lists">) => {
  const on = doc.lists.find((l) => l.list === "m_Emitters")?.parts.filter((p) => p.enabled) ?? [];
  return on.length !== 1 || on[0].class !== "C_OP_InstantaneousEmitter";
};

/** What fixed places begin with. */
export const firstPlaces = (doc: Pick<Doc, "lists" | "places">, at: Vec3[]): Places => ({ at, point: doc.places.point, again: keepsComing(doc) });
