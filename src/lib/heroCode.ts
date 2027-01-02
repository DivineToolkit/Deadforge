// From any name a hero's files go by to the hero, and to the name shown.

import type { HeroNames } from "./commands.gen";

export const NO_NAMES: HeroNames = { game: {}, shown: {} };

const plain = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");

/** Codes by the names of a game, letters and digits alone: long lists ask for thousands. */
const byName = new WeakMap<Record<string, string>, Map<string, string>>();
function named(game: Record<string, string>): Map<string, string> {
  let all = byName.get(game);
  if (!all) {
    // Of two heroes with one name the first counts.
    all = new Map(Object.entries(game).reverse().map(([code, name]) => [plain(name), code]));
    byName.set(game, all);
  }
  return all;
}

/** A hero's code name, by the `game`'s names. `old`: older code names, with those of today. */
export function codeOf(x: string, game: Record<string, string>, old: Record<string, string>): string {
  const c = x.toLowerCase().replace(/_v\d+$/, "");
  if (old[c]) return old[c];
  if (game[c]) return c;
  return named(game).get(plain(c)) ?? c;
}

const words = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).replace(/_/g, " ");

/** "Holliday (astro)": the hero's name now, and what the file or code calls it. What is no hero stays as it is. */
export function labelOf(x: string | null | undefined, names: HeroNames, old: Record<string, string>): string {
  if (!x) return "–";
  const c = x.toLowerCase();
  if (c === "(none)") return "No hero";
  if (c.startsWith("npc_")) return words(c.slice(4));
  // "haze_wip" is a form of Haze.
  for (let part = c; part; part = part.slice(0, Math.max(0, part.lastIndexOf("_")))) {
    const code = codeOf(part, names.game, old);
    const name = names.shown[code];
    if (!name) continue;
    const other = plain(name) === plain(c) ? code : x;
    return other.toLowerCase() === name.toLowerCase() ? name : `${name} (${other})`;
  }
  return x;
}

/** The code of every name a hero goes by: the game's, older and newer codes. */
const called = new WeakMap<HeroNames, Map<string, string>>();
function codes(names: HeroNames, old: Record<string, string>): Map<string, string> {
  let all = called.get(names);
  if (!all) {
    all = new Map(named(names.game));
    for (const [code, now] of Object.entries(old)) all.set(plain(code), now);
    for (const code of Object.keys(names.game)) all.set(plain(code), code);
    called.set(names, all);
  }
  return all;
}

/** What the files may say for a word that a hero's name now has in it: "holl" is "astro" there, and "abrams" is "atlas" or "bull". */
export function codesFor(word: string, names: HeroNames, old: Record<string, string>): string[] {
  const w = word.toLowerCase();
  const all = Object.entries(names.shown)
    .filter(([, name]) => name.toLowerCase().includes(w))
    .flatMap(([code]) => [code, ...Object.keys(old).filter((o) => old[o] === code && o !== "generic"), names.game[code]?.toLowerCase() ?? code]);
  // Where the word stands itself it is found anyway.
  return [...new Set(all)].filter((c) => !c.includes(w));
}

/** The words of a file's name, with the hero's name now where the file has a code: "artist buff" is "Violet buff".
 *  `of`: the code of the only hero meant, for a code can be a common word too. */
export function wordsWithHero(text: string, names: HeroNames, old: Record<string, string>, of?: string): string {
  const words = text.split(" ");
  const known = codes(names, old);
  const out: string[] = [];
  for (let i = 0; i < words.length; ) {
    let took = 1;
    let said = words[i];
    for (let n = Math.min(3, words.length - i); n > 0; n--) {
      const part = plain(words.slice(i, i + n).join(""));
      const code = known.get(part);
      // "generic" is anybody.
      if (!code || !names.shown[code] || (of ? code !== of : part === "generic")) continue;
      took = n;
      said = names.shown[code];
      break;
    }
    out.push(said);
    i += took;
  }
  return out.join(" ");
}
