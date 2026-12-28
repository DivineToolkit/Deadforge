// What a snapshot holds, in words.
import type { Shape } from "./model.ts";
import { grouped } from "../lib/numbers.ts";

const HOLDS: Record<string, string> = { position: "", normal: "directions", skinning: "the bones of its model", velocity: "speeds", radius: "sizes", opacity: "opacities" };

export function shapeText(s: Shape): { name: string; what: string } {
  const more = s.holds.map((h) => HOLDS[h] ?? h).filter(Boolean);
  const size = s.size.map((n) => Math.round(n)).join(" × ");
  const points = `${grouped(s.points)} ${s.points === 1 ? "point" : "points"}`;
  const name = s.file.split("/").pop()!.replace(/\.vsnap$/, "").replace(/_/g, " ");
  return { name, what: `${points}, ${size} units${more.length ? `, with ${more.join(" and ")}` : ""}` };
}
