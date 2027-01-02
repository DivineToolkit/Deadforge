// The names players know an ability by, for what the game's files call by a code.
import { useEffect, useState } from "react";
import type { Ability, Hero } from "./commands.gen";
import { call } from "./call.ts";

/** Path of an ability's picture -> the ability's name. */
export function pictureNames(heroes: Pick<Hero, "pictures">[], abilities: Pick<Ability, "code" | "name">[]): Map<string, string> {
  const names = new Map(abilities.map((a) => [a.code, a.name]));
  const out = new Map<string, string>();
  for (const { path, ability } of heroes.flatMap((h) => h.pictures)) {
    const name = ability && names.get(ability);
    if (name) out.set(path, name);
  }
  return out;
}

const NONE: ReadonlyMap<string, string> = new Map();
/** Empty until the game's files are read, and when they can't be. `key`: another one reads them anew. */
export function useAbilityPictures(active: boolean, key: unknown): ReadonlyMap<string, string> {
  const [names, setNames] = useState(NONE);
  useEffect(() => {
    if (!active) return;
    let live = true;
    Promise.all([call("select_heroes"), call("effect_abilities")]).then(
      ([heroes, abilities]) => live && setNames(pictureNames(heroes, abilities)),
      () => {},
    );
    return () => void (live = false);
  }, [active, key]);
  return names;
}
