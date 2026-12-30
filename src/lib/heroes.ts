// Hero code names (astro) and their names in game (Holliday), from the game's own text files.
import { call } from "./call";
import { useEffect, useState } from "react";
import { startHero } from "./heroChoice";
import type { HeroNames } from "./commands.gen";
import { codeOf, labelOf, NO_NAMES } from "./heroCode";
import oldHeroes from "./oldHeroes.json";
import { memory, remember } from "./settings";

let cache: Promise<HeroNames> | null = null;
// A hero may have been renamed, or another mod opened.
const CHANGES = ["df-edits", "df-mod"];
for (const e of CHANGES) window.addEventListener(e, () => (cache = null));

export function heroNames(): Promise<HeroNames> {
  if (cache) return cache;
  const forget = () => void (cache === asked && (cache = null));
  const asked: Promise<HeroNames> = call("hero_names")
    .then((m) => {
      if (!Object.keys(m.shown).length) forget(); // game not found yet: try again later
      return m;
    })
    .catch(() => {
      forget();
      return NO_NAMES;
    });
  return (cache = asked);
}

// Images and abilities sometimes use a hero's older code name.
const OLD: Record<string, string> = oldHeroes;
const FACE: Record<string, string> = { atlas: "bull", orion: "archer", forge: "engineer", krill: "digger", dynamo: "sumo", ghost: "spectre", viper: "kali" };

/** A hero's code name from any name their files go by ("bull", "abrams" and "atlas" are all "atlas"). */
export const heroCode = (x: string, names: HeroNames): string => codeOf(x, names.game, OLD);
/** The name a hero's portraits go by. */
export const heroFace = (code: string) => FACE[code] ?? code;
// These have no `_sm_psd`: Hornet's is a PNG, and Frog has only its minimap icon.
const SMALL: Record<string, string> = { hornet: "sm_png", frog: "mm_psd" };
/** A hero's little portrait in the game. */
export const portraitPath = (code: string) => {
  const face = heroFace(code);
  return `panorama/images/heroes/${face}_${SMALL[face] ?? "sm_psd"}.vtex_c`;
};

export function useHeroNames(): HeroNames {
  const [m, setM] = useState(NO_NAMES);
  useEffect(() => {
    let last = 0;
    // The same names keep their object, so nothing is worked out again.
    const read = (mine: number) => void heroNames().then((x) => mine === last && setM((old) => (JSON.stringify(old) === JSON.stringify(x) ? old : x)));
    const load = () => read(++last);
    load();
    for (const e of CHANGES) window.addEventListener(e, load);
    return () => {
      last = -1;
      for (const e of CHANGES) window.removeEventListener(e, load);
    };
  }, []);
  return m;
}

/** "Holliday (astro)", or the code alone when the game has no name for it. */
export const heroLabel = (code: string | null | undefined, names: HeroNames): string => labelOf(code, names, OLD);

/** Keep the picked hero for the other pages and the next start. */
export const rememberHero = (id: string, names: HeroNames) => remember({ hero: heroCode(id, names) });
/** The remembered hero as this page's list calls it; none when the mod has heroes of its own. */
export const rememberedHero = (ids: string[], own: string[], names: HeroNames) => startHero(ids, own, memory().hero, (x) => heroCode(x, names));
