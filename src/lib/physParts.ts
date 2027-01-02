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
