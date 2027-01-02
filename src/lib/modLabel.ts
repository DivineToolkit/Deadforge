// What the open mod and those opened before are called on every page: the name from the Mod Library, else
// one that says what is in it. Their files often have names only a program can tell apart.
import { useEffect, useState } from "react";
import { call } from "./call";
import type { HeroNames, ModLooks } from "./commands.gen";
import { useHeroNames } from "./heroes";
import { guessName, isNamed, loadMeta, namesApart } from "./modNames";
import { isGamePak } from "./recent";

const looks = new Map<string, ModLooks>();
const asked = new Set<string>();

/** The folder, and the file in it. */
const split = (path: string): [string, string] => {
  const at = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return [path.slice(0, at), path.slice(at + 1)];
};
/** What the Mod Library calls the file, when it is in the addons folder. */
const idOf = (path: string) => /[\\/]citadel[\\/]addons[\\/](.+)$/i.exec(path)?.[1].replaceAll("\\", "/");

export function modLabel(path: string, names: HeroNames): string {
  if (isGamePak(path)) return "The game's own files";
  const id = idOf(path);
  const meta = id ? loadMeta()[id] : undefined;
  return id && meta && isNamed(id, meta) ? meta.title : guessName(split(path)[1], looks.get(path), names);
}

/** The heroes a mod is about, once it was read for its name. */
export const modHeroes = (path: string): string[] => looks.get(path)?.heroes ?? [];

/** Names for these mods. What is in them is read once; until then a mod without a name has its number. */
export function useModLabels(paths: string[]): (path: string) => string {
  const names = useHeroNames();
  const [, draw] = useState(0);
  const [turn, setTurn] = useState(0);
  const key = paths.join("|");
  const known = Object.keys(names.game);
  useEffect(() => {
    const again = () => draw((n) => n + 1);
    // Another mod may lie at a place by now.
    const anew = () => {
      looks.clear();
      asked.clear();
      setTurn((n) => n + 1);
    };
    window.addEventListener("df-mod", anew);
    window.addEventListener("df-names", again);
    return () => {
      window.removeEventListener("df-mod", anew);
      window.removeEventListener("df-names", again);
    };
  }, []);
  useEffect(() => {
    for (const path of paths) {
      if (!known.length || asked.has(path) || isGamePak(path)) continue;
      asked.add(path);
      const [dir, file] = split(path);
      call("library_looks", { dir, ids: [file], known }).then(
        ([l]) => {
          if (!l) return;
          looks.set(path, l);
          window.dispatchEvent(new Event("df-names"));
        },
        // It is asked for again when another list wants it.
        () => void asked.delete(path),
      );
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, known.length, turn]);
  const said = namesApart(paths, (path) => modLabel(path, names));
  return (path) => said.get(path) ?? modLabel(path, names);
}
