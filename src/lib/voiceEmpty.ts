// Why the list of voicelines is empty, and what brings lines back.
import { grouped } from "./numbers.ts";

type Seen = { scope: string[] | null; detected: string[]; total: number; filtered: boolean };
export type Empty = { text: string; button?: string; act?: "scope" | "filters" | "silent" };

const names = (heroes: string[], label: (hero: string) => string) => (heroes.length > 3 ? `${heroes.length} voices` : heroes.map(label).join(", "));

/** `detected` are the heroes the mod has files of, `total` the lines before filters. */
export function whyEmpty({ scope, detected, total, filtered }: Seen, label: (hero: string) => string): Empty {
  if (scope && !scope.length) {
    if (!detected.length) return { text: "Your mod has no voicelines yet. Pick whose lines to change." };
    const who = names(detected, label);
    return { text: `No hero is picked, so no lines are shown. Your mod has files of ${who}.`, button: `Show ${who}`, act: "scope" };
  }
  if (!total) return { text: scope ? `There are no voicelines of ${names(scope, label)}.` : "There are no voicelines in this VPK." };
  const lines = `${grouped(total)} line${total === 1 ? "" : "s"}`;
  if (filtered) return { text: `Nothing matches these filters. They hide ${lines}.`, button: "Clear all filters", act: "filters" };
  return { text: total === 1 ? "The only line here has no audio." : `None of the ${lines} here has audio.`, button: "Show lines without audio", act: "silent" };
}
