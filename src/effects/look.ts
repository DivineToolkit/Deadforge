// What an emitter looks like on its own, in words.
import { inWords } from "./list.ts";

/** Shape of `crates/dl-effect/src/look.rs`. `kinds` is empty for one that shows nothing itself. */
export type Look = {
  kinds: DrawnAs[];
  /** Everything it draws adds light to what is behind. */
  glows: boolean;
  burst: boolean;
  stream: boolean;
  endless: boolean;
  moves: boolean;
  /** Seconds a particle lives, from and to. */
  life: [number, number] | null;
  /** Textures, materials and models. */
  uses: string[];
  /** Control points beside 0 that something else has to set. */
  points: number[];
};
export type DrawnAs = "sprites" | "ropes" | "trails" | "models" | "decals" | "lights" | "look";
export const DRAWN_AS: Record<DrawnAs, string> = {
  sprites: "Sprites",
  ropes: "Ropes and beams",
  trails: "Trails",
  models: "Models",
  decals: "Decals",
  lights: "Lights",
  look: "Look of a model",
};

const seconds = (n: number) => String(Number(n.toFixed(n < 1 ? 2 : 1)));

/** "Glowing sprites in a burst, each lives 0.3 to 0.6 s" */
export function lookText(l: Look): string {
  if (!l.kinds.length) return "Draws nothing itself";
  const all = l.kinds.map((k) => DRAWN_AS[k].toLowerCase());
  const what = `${l.glows ? "glowing " : ""}${all.length > 1 ? `${all.slice(0, -1).join(", ")} and ${all[all.length - 1]}` : all[0]}`;
  const how = l.burst && l.stream ? " in a burst and a stream" : l.burst ? " in a burst" : l.stream ? (l.endless ? " in a stream without an end" : " in a stream") : "";
  const [from, to] = l.life ?? [0, 0];
  const life = to > 0 ? `, each lives ${from === to ? seconds(to) : `${seconds(from)} to ${seconds(to)}`} s` : "";
  return `${what[0].toUpperCase()}${what.slice(1)}${how}${life}`;
}

/** A texture, material or model by its name alone. */
export const useName = (path: string) => inWords((path.split("/").pop() ?? path).replace(/\.v\w+$/, ""));

/** The first few of them, and how many more. */
export function usesText(uses: string[], most = 2): string {
  const names = [...new Set(uses.map(useName))];
  return names.length > most ? `${names.slice(0, most).join(", ")} and ${names.length - most} more` : names.join(", ");
}

/** What it needs beside the place of the effect. */
export const pointsText = (points: number[]) => (points.length ? `Needs control point${points.length > 1 ? "s" : ""} ${points.join(", ")}` : "Works anywhere");
