// The parts of a model's physics as the Physics page lists them.
import { kindGuess } from "../components/physPresets.ts";

export type PartGroup = "Hair" | "Clothes" | "Dangling" | "Body parts" | "Other parts";
export const PART_GROUPS: PartGroup[] = ["Hair", "Clothes", "Dangling", "Body parts", "Other parts"];

/** What a part is, going by its own name, else by its bones'. */
export const partGroup = (label: string, bones: string[]): PartGroup => (kindGuess([label]) ?? kindGuess(bones))?.cat ?? "Other parts";

/** A bone's name as people read it: "hair_front_l_0" is "Hair front left 0". */
export function partName(raw: string): string {
  const words = raw
    .replace(/^\$/, "")
    .replace(/_+/g, " ")
    .replace(/(^| )l(?= |$)/gi, "$1left")
    .replace(/(^| )r(?= |$)/gi, "$1right")
    .trim();
  return words ? words[0].toUpperCase() + words.slice(1) : raw;
}

/** Whether every word of the search is in one of the names. */
export function namesMatch(search: string, names: string[]): boolean {
  const text = names.join(" ").toLowerCase();
  return search
    .toLowerCase()
    .split(/\s+/)
    .every((w) => text.includes(w));
}

/** Words that tell parts of one kind apart. */
const OWN = /^(\d+|left|right|end|start|top|bottom|mid)$/i;
/** What a part shares with the others of its kind: its name without numbers, sides and ends. */
const familyOf = (label: string) =>
  partName(label)
    .split(" ")
    .filter((w) => !OWN.test(w))
    .join(" ");

/** Parts told apart only by a number or a side, under the name they share, where the first of them stands. In a short
 *  list (under `from`), and with fewer than three of a kind, each stays on its own (`name` is null). */
export function families<P extends { label: string }>(parts: P[], from = 9): { name: string | null; parts: P[] }[] {
  const of = new Map<string, P[]>();
  for (const p of parts) of.set(familyOf(p.label), [...(of.get(familyOf(p.label)) ?? []), p]);
  return parts.flatMap((p): { name: string | null; parts: P[] }[] => {
    const name = familyOf(p.label);
    const all = of.get(name)!;
    if (parts.length < from || all.length < 3 || !name) return [{ name: null, parts: [p] }];
    return all[0] === p ? [{ name, parts: all }] : [];
  });
}

/** What tells a part apart from the others of its family. */
export function inFamily(family: string, label: string): string {
  const rest = partName(label)
    .split(" ")
    .filter((w) => OWN.test(w))
    .join(" ");
  return rest ? rest[0].toUpperCase() + rest.slice(1) : family;
}

const WAYS: Record<string, string> = { n: "forward", s: "back", e: "to the right", w: "to the left", ne: "forward right", nw: "forward left", se: "back right", sw: "back left" };
/** An animation's name as people read it: "item_run_n" is "Item run forward". */
export const clipLabel = (raw: string) => partName(raw.split("/").pop() ?? raw).replace(/ ([ns]?[ew]|[ns])$/i, (_, way: string) => " " + WAYS[way.toLowerCase()]);
