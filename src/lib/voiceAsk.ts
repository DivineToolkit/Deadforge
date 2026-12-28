// Changing a whole group of voicelines: what is asked is counted from the very filter the command gets.
import type { Touched, VoicePage } from "./commands.gen.ts";
import type { VoiceFilter } from "../types.ts";

/** A branch of the groups view: the filter fields it sets, and its name. */
export type Branch = { patch: Partial<VoiceFilter>; name: string };
type Label = (hero: string) => string;
type Search = (filter: VoiceFilter) => Promise<Pick<VoicePage, "touched">>;

const count = (n: number, one: string) => `${n.toLocaleString()} ${one}${n === 1 ? "" : "s"}`;
export const takes = (n: number) => count(n, "take");

/** The branch's name with the filters that narrow it. */
export function groupWords(filter: VoiceFilter, { patch, name }: Branch, label: Label): string {
  const by: string[] = [];
  if (filter.hero) by.push(label(filter.hero));
  if (filter.text.trim()) by.push(`search "${filter.text.trim()}"`);
  if (filter.topic && patch.topic === undefined) by.push(`only "${filter.topic}"`);
  const more = [filter.category, filter.perspective, filter.origin, filter.edited, filter.min_duration, filter.max_duration];
  if (more.some((x) => x != null) || (filter.sub && patch.sub === undefined)) by.push("your other filters");
  return `"${name}"` + (by.length ? ` (${by.join(", ")})` : "");
}

/** The lines outside the group that change with it: named up to three. */
export function alsoWords(also: Touched["also"], label: Label, muted = false): string {
  if (!also.length) return "";
  const named = also.slice(0, 3).map((l) => `${label(l.speaker)} "${l.label}"`);
  if (also.length > 3) named.push(`${(also.length - 3).toLocaleString()} more`);
  const one = also.length === 1;
  const so = muted ? ", silent there too" : one ? " and changes too" : " and change too";
  return `${count(also.length, "more line")} elsewhere ${one ? "shares" : "share"} these takes${so}: ${named.join(", ")}.`;
}

/** The filter for the command and the question before it; no question when no line there has a sound. */
export async function replacePlan(search: Search, filter: VoiceFilter, branch: Branch, files: number, label: Label) {
  const where: VoiceFilter = { ...filter, ...branch.patch };
  const t = (await search(where)).touched;
  if (!t) throw new Error("the lines were not counted");
  if (!t.clips) return { where, question: null };
  const whose = t.speakers.length > 3 ? count(t.speakers.length, "voice") : t.speakers.map(label).join(", ");
  const sounds = files === 1 ? "this file" : `these ${files} files in random order`;
  const also = alsoWords(t.also, label);
  const question = `Replace ${count(t.lines, "line")} (${takes(t.clips)}) in ${groupWords(filter, branch, label)} with ${sounds}?\n\nWhose lines: ${whose}.${also && "\n\n" + also}\n\nYou can undo it with Ctrl+Z.`;
  return { where, question };
}
