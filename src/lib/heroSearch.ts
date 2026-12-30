// A search that names a hero as the game shows them also looks for the code name their files go by.
import type { HeroNames } from "./commands.gen";

const plain = (s: string) => s.toLowerCase().replace(/[\s_]/g, "");
const literal = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * `query` with every hero name that stands as a whole part of it written as the code, or the same text when
 * there is none. A part ends at a space or a slash, so "abrams_v2" is not "Abrams", and a code stays as typed.
 */
export function heroQuery(query: string, names: HeroNames): string {
  // The game's own names too: a mod that renames a hero takes theirs out of `shown`. The mod's win a clash.
  const all = [...Object.entries(names.game), ...Object.entries(names.shown)].filter(([, name]) => plain(name));
  const codes = new Map(all.map(([code, name]) => [plain(name), code]));
  // The longest first: a name may begin with another.
  const known = all.map(([, name]) => name).sort((a, b) => b.length - a.length);
  if (!known.length) return query;
  const any = known.map((n) => n.trim().split(/\s+/).map(literal).join("[\\s_]*")).join("|");
  const out = query.replace(new RegExp(`(?<![^\\s/])(?:${any})(?![^\\s/])`, "gi"), (name) => codes.get(plain(name)) ?? name);
  return out.toLowerCase() === query.toLowerCase() ? query : out;
}
