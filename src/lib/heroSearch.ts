// A search that names a hero also looks for every way their files spell them.
import type { HeroNames } from "./commands.gen";

const plain = (s: string) => s.toLowerCase().replace(/[\s_]/g, "");
const literal = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** A name as a path would write it. */
const written = (name: string) => {
  const words = name.trim().toLowerCase().split(/[\s_]+/);
  return [words.join("_"), words.join("")].filter(Boolean);
};
const MOST = 32;

/**
 * The texts to search for besides `query`: each hero name in it, the game's or the mod's, written as the code, as the
 * game's name and as the mod's. A name stands as a whole part, which ends at a space or a slash: "abrams_v2" is not
 * "Abrams". A code stays as typed.
 */
export function heroTexts(query: string, names: HeroNames): string[] {
  // The mod's names come last, so they win a clash.
  const all = [...Object.entries(names.game), ...Object.entries(names.shown)].filter(([, name]) => plain(name));
  if (!all.length) return [];
  const codes = new Map(all.map(([code, name]) => [plain(name), code]));
  // The longest first: a name may begin with another.
  const known = all.map(([, name]) => name).sort((a, b) => b.length - a.length);
  const any = known.map((n) => n.trim().split(/\s+/).map(literal).join("[\\s_]*")).join("|");
  const spellings = (code: string) => new Set([code, ...[names.game[code], names.shown[code]].filter((n) => n && plain(n)).flatMap(written)]);
  let texts = [""];
  // The names are at the odd places.
  query.split(new RegExp(`(?<![^\\s/])(${any})(?![^\\s/])`, "i")).forEach((part, i) => {
    const code = i % 2 ? codes.get(plain(part)) : undefined;
    const options = code ? [...spellings(code)] : [part];
    texts = texts.flatMap((t) => options.map((o) => t + o)).slice(0, MOST);
  });
  return texts.filter((t) => t.toLowerCase() !== query.toLowerCase());
}
