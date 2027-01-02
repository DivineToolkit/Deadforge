// Changing a group of voicelines or one line: what is said is counted from the very lines the command gets.
import type { LineTakes, Touched, VoicePage } from "./commands.gen.ts";
import type { VoiceFilter, VoiceLine } from "../types.ts";
import { grouped } from "./numbers.ts";

/** A branch of the groups view: the filter fields it sets, and its name. */
export type Branch = { patch: Partial<VoiceFilter>; name: string };
type Label = (hero: string) => string;
type Search = (filter: VoiceFilter) => Promise<Pick<VoicePage, "touched">>;

const count = (n: number, one: string) => `${grouped(n)} ${one}${n === 1 ? "" : "s"}`;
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

/** The other lines that change with the takes of these: named up to three. */
export function alsoWords(also: Touched["also"], label: Label, muted = false, of = 2): string {
  if (!also.length) return "";
  const named = also.slice(0, 3).map((l) => `${label(l.speaker)} "${l.label}"`);
  if (also.length > 3) named.push(`${grouped(also.length - 3)} more`);
  const one = also.length === 1;
  const so = muted ? ", silent there too" : one ? " and changes too" : " and change too";
  return `${count(also.length, "more line")} elsewhere ${one ? "shares" : "share"} ${of === 1 ? "this take" : "these takes"}${so}: ${named.join(", ")}.`;
}

/** A row's line, with all its takes or some. */
export const takesOf = (r: VoiceLine, clips = r.clips): LineTakes => ({ event: r.event, source: r.source, clips });

/** Several rows' lines, with the names `manyAlso` goes by. */
export const rowTakes = (r: VoiceLine) => ({ ...takesOf(r), hero: r.hero, label: r.label });

/** What to add to the result of a change of one line. */
export async function rowAlso(search: (line: LineTakes) => Promise<Pick<VoicePage, "touched">>, line: LineTakes, label: Label, muted = false) {
  const also = alsoWords((await search(line)).touched?.also ?? [], label, muted, line.clips.length);
  return also && " " + also;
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

/** The same for several lines (`named` has their names): one that is itself among them is no news. */
export async function manyAlso(search: (line: LineTakes) => Promise<Pick<VoicePage, "touched">>, targets: (LineTakes & { hero?: string | null; label?: string })[], label: Label, muted = false) {
  if (targets.length === 1) return rowAlso(search, targets[0], label, muted);
  // Counting them takes a question for each line.
  if (!targets.length || targets.length > 40) return "";
  const said = await Promise.all(targets.map(({ event, source, clips }) => search({ event, source, clips })));
  const also = new Map(said.flatMap((p) => p.touched?.also ?? []).map((l) => [l.speaker + "|" + l.label, l]));
  for (const t of targets) also.delete((t.hero ?? "") + "|" + t.label);
  const words = alsoWords([...also.values()], label, muted);
  return words && " " + words;
}
