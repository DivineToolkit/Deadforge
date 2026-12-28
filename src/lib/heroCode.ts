// From any name a hero's files go by to the hero, and to the name shown.

import type { HeroNames } from "./commands.gen";

export const NO_NAMES: HeroNames = { game: {}, shown: {} };

const plain = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");

/** A hero's code name, by the `game`'s names. `old`: older code names, with those of today. */
export function codeOf(x: string, game: Record<string, string>, old: Record<string, string>): string {
  const c = x.toLowerCase().replace(/_v\d+$/, "");
  if (old[c]) return old[c];
  if (game[c]) return c;
  return Object.entries(game).find(([, v]) => plain(v) === plain(c))?.[0] ?? c;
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
