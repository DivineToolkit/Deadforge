// A search that names a hero as the game shows them also looks for the code name their files go by.
import type { HeroNames } from "./commands.gen";
import { codeOf } from "./heroCode.ts";

/** `query` with a shown hero name, alone or between slashes, written as its code; the same text when it names none. */
export function heroQuery(query: string, names: HeroNames): string {
  const code = (x: string) => {
    const c = codeOf(x, names.shown, {});
    return names.shown[c] && c !== x.toLowerCase() ? c : x;
  };
  // "Lady Geist" is one name of two words.
  const whole = code(query.trim());
  if (whole !== query.trim()) return whole;
  return query.replace(/[^\s/_.]+/g, code);
}

/** What either of two searches found, the files of `first` first. */
export function bothSearches<T extends { matches: number; exts: Record<string, number>; rows: { path: string; ext: string }[] }>(first: T, then: T): T {
  const had = new Set(first.rows.map((r) => r.path));
  const more = then.rows.filter((r) => !had.has(r.path));
  const exts = { ...first.exts };
  for (const [x, n] of Object.entries(then.exts)) exts[x] = (exts[x] ?? 0) + n;
  // A file both found is counted once, as far as the rows show it.
  for (const r of then.rows) if (had.has(r.path)) exts[r.ext] -= 1;
  return { ...first, matches: first.matches + then.matches - (then.rows.length - more.length), exts, rows: [...first.rows, ...more] };
}
