// What the game's effects are made of.
import { plainName } from "../effects/classes.ts";
import { effectName } from "../effects/list.ts";
import { rowsOf, wayTo, type Known, type Node } from "../effects/tree.ts";
import type { Need, Part, Snapshot } from "./model.ts";
import { attributeName } from "./words.ts";

const POSITION = 0;
/** Names that tell the parts of one list apart: with the value each sets, the picture it draws, or its number. */
export function partNames(parts: Pick<Part, "class" | "writes" | "texture">[]): string[] {
  const same = (all: string[], i: number) => all.filter((n) => n === all[i]).length > 1;
  const plain = parts.map((p) => plainName(p.class));
  const told = parts.map(({ writes, texture }, i) => {
    const value = writes != null && writes >= 0 && (writes !== POSITION || same(plain, i)) ? attributeName(writes) : null;
    if (value && !plain[i].toLowerCase().includes(value)) return `${plain[i]}: ${value}`;
    return texture && same(plain, i) ? `${plain[i]}: ${(texture.split("/").pop() ?? texture).replace(/\.vtex$/, "")}` : plain[i];
  });
  return told.map((n, i) => (same(told, i) ? `${n} (${told.slice(0, i + 1).filter((o) => o === n).length})` : n));
}

/** How many effects have a part of each class. */
export function usesOf(known: Map<string, Known> | null): Map<string, number> {
  const uses = new Map<string, number>();
  for (const k of known?.values() ?? []) for (const c of new Set(k.classes)) uses.set(c, (uses.get(c) ?? 0) + 1);
  return uses;
}

/** How often `root` starts the file of the system at `place`. */
export function timesIn(root: Node, place: number[]): number {
  const [node] = wayTo(root, place).slice(-1);
  return rowsOf(root).filter((r) => r.node.path === node.path).length;
}

/** The note on every one of them; null when there is only one. */
export function sharedText(times: number): string | null {
  if (times < 2) return null;
  return times === 2 ? "This effect starts this emitter twice. What you change here changes the other one as well." : `This effect starts this emitter ${times} times. What you change here changes all of them.`;
}

/** The effects outside `root` that a change of the system at `place` changes too: they start it, or one above it. */
export function othersOf(root: Node, place: number[], known: Map<string, Known> | null): string[] {
  const way = wayTo(root, place);
  const inside = new Set(rowsOf(root).map((r) => r.node.path));
  // What starts the effect itself plays all of it.
  const shared = way.length > 1 ? way.slice(1) : way;
  return [...new Set(shared.flatMap((n) => known?.get(n.path)?.parents ?? []))].filter((p) => !inside.has(p));
}

/** An emitter in a list: a copy of the mod's own is told from the one it was made from. */
export const emitterName = (path: string) => `${effectName(path)}${path.startsWith("particles/deadforge/") ? " (your copy)" : ""}`;

/** What a new part that works by a snapshot asks for; null for others. `name`: what the list of new parts calls it. */
export function newSnapshotText(cls: string, name: string): string | null {
  if (cls.endsWith("Emitter") && /snapshot/i.test(name)) return "Gives nothing until a snapshot is chosen in the emitter's own settings.";
  return cls === "C_INIT_InitFromCPSnapshot" ? "Does nothing until a snapshot is chosen in the emitter's own settings." : null;
}

/** These go by a number of their own while there is no snapshot. */
const WITHOUT = ["C_OP_MaintainEmitter", "C_OP_DecayMaintainCount"];
/** Where a part of the effect has its snapshot from. */
export function snapshotText(cls: string, { point, made_by, chosen_at }: Snapshot): string {
  if (made_by) return `Its snapshot is the one that “${plainName(made_by)}” of this emitter makes, at control point ${point}.`;
  if (chosen_at === point) return `Its snapshot is the one chosen in the emitter's own settings, at control point ${point}.`;
  const own = chosen_at == null ? "The emitter's own settings can put one there, or the effect above." : `The emitter's own settings put one on control point ${chosen_at}, not on this one. The effect above can also give it.`;
  const without = WITHOUT.includes(cls) ? `Goes by its own number while control point ${point} has no snapshot.` : `${cls.endsWith("Emitter") ? "Gives" : "Does"} nothing until control point ${point} has a snapshot.`;
  return `${without} ${own}`;
}

/** What a control point is read as. */
export function neededAs(n: Pick<Need, "is_value" | "is_place" | "is_snapshot">): string {
  if (n.is_snapshot) return n.is_place ? "A place and the points of a snapshot" : "The points of a snapshot";
  return n.is_value ? "Numbers or a colour" : "A place";
}

/** Where a control point has it from. */
export function neededFrom(n: Pick<Need, "is_open" | "no_snapshot" | "code">): string {
  const snapshot = n.no_snapshot ? "Nothing in the effect puts a snapshot there. One comes from the emitter's own settings or from the effect above." : "";
  const code = n.code ? `The game's code usually sets it to ${n.code}.` : "";
  return [code, snapshot].filter(Boolean).join(" ") || (n.is_open ? "It stays at 0 unless the game's code or an effect above sets it." : "");
}
