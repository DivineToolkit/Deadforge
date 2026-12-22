// Hero code names (astro) and their names in game (Holliday), from the game's own text files.
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { startHero } from "./heroChoice";
import { memory, remember } from "./settings";

let cache: Promise<Record<string, string>> | null = null;
// A hero may have been renamed.
window.addEventListener("df-edits", () => (cache = null));

export function heroNames(): Promise<Record<string, string>> {
  if (!cache)
    cache = invoke<Record<string, string>>("hero_names")
      .then((m) => {
        if (!Object.keys(m).length) cache = null; // game not found yet: try again later
        return m;
      })
      .catch(() => {
        cache = null;
        return {};
      });
  return cache;
}

// Images and abilities sometimes use a hero's older code name.
const OLD: Record<string, string> = { bull: "atlas", archer: "orion", talon: "orion", engineer: "forge", digger: "krill", sumo: "dynamo", spectre: "ghost", geist: "ghost", kali: "viper", chess: "chessmaster", theboss: "yakuza", generic: "genericperson" };
const FACE: Record<string, string> = { atlas: "bull", orion: "archer", forge: "engineer", krill: "digger", dynamo: "sumo", ghost: "spectre", viper: "kali" };
const plain = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");

/** A hero's code name from any name their files go by ("bull", "abrams" and "atlas" are all "atlas"). */
export function heroCode(x: string, names: Record<string, string>): string {
  const c = x.toLowerCase().replace(/_v\d+$/, "");
  if (OLD[c]) return OLD[c];
  if (names[c]) return c;
  return Object.entries(names).find(([, v]) => plain(v) === plain(c))?.[0] ?? c;
}
/** The name a hero's portraits go by. */
export const heroFace = (code: string) => FACE[code] ?? code;

export function useHeroNames(): Record<string, string> {
  const [m, setM] = useState<Record<string, string>>({});
  useEffect(() => {
    let live = true;
    // The same names keep their object, so nothing is worked out again.
    const load = () => void heroNames().then((x) => live && setM((old) => (JSON.stringify(old) === JSON.stringify(x) ? old : x)));
    load();
    window.addEventListener("df-edits", load);
    return () => {
      live = false;
      window.removeEventListener("df-edits", load);
    };
  }, []);
  return m;
}

const words = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).replace(/_/g, " ");

/** "Holliday (astro)", or the code alone when the game has no name for it. */
export function heroLabel(code: string | null | undefined, names: Record<string, string>): string {
  if (!code) return "–";
  const c = code.toLowerCase();
  if (c === "(none)") return "No hero";
  if (c.startsWith("npc_")) return words(c.slice(4));
  const n = names[c];
  if (n) return n.toLowerCase() !== c ? `${n} (${code})` : n;
  // Given a name (a graph variation such as "holliday"): add its code.
  const back = Object.entries(names).find(([, v]) => v.toLowerCase().replace(/[^a-z0-9]/g, "") === c.replace(/[^a-z0-9]/g, ""));
  return back && back[0] !== c ? `${back[1]} (${back[0]})` : code;
}

/** Keep the picked hero for the other pages and the next start. */
export const rememberHero = (id: string, names: Record<string, string>) => remember({ hero: heroCode(id, names) });
/** The remembered hero as this page's list calls it; none when the mod has heroes of its own. */
export const rememberedHero = (ids: string[], own: string[], names: Record<string, string>) => startHero(ids, own, memory().hero, (x) => heroCode(x, names));
