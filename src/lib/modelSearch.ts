// The Extractor's search: what the page's own filter hides from it is counted, never lost.
import { grouped } from "./numbers.ts";

export function searchModels<T>(models: T[], query: string, text: (m: T) => string, inFilter: (m: T) => boolean): { shown: T[]; outside: number } {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return { shown: models.filter(inFilter), outside: 0 };
  const found = models.filter((m) => {
    const hay = text(m).toLowerCase();
    return words.every((w) => hay.includes(w));
  });
  const shown = found.filter(inFilter);
  return { shown, outside: found.length - shown.length };
}

/** `only`: the name of the filter that hides `outside` models. */
export const outsideText = (only: string, shown: number, outside: number) =>
  `${shown ? `Only ${only} is shown.` : `Nothing in ${only} matches.`} ${grouped(outside)} ${shown ? "more " : ""}${outside === 1 ? "model matches" : "models match"} elsewhere.`;
