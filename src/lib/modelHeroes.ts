// Which hero a model file is, by the folder it lies in.

import type { HeroNames } from "./commands.gen";

type CodeOf = (name: string, names: HeroNames) => string;

const tidy = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).replace(/_/g, " ");

/** Folders of one hero share a key; a folder of no hero the game names keeps its own. */
export function folderHero(folder: string, names: HeroNames, codeOf: CodeOf): { key: string; name: string } {
  const code = codeOf(folder, names);
  return names.shown[code] ? { key: code, name: names.shown[code] } : { key: folder, name: tidy(folder) };
}

/** 0: a hero's own model, 1: another file of a hero, 2: the rest. */
export function heroRank(path: string, names: HeroNames, codeOf: CodeOf): number {
  const m = /^models\/heroes[^/]*\/([^/]+)\/(?:.*\/)?([^/]+)\.vmdl_c$/.exec(path);
  if (!m) return 2;
  const code = codeOf(m[1], names);
  if (!names.shown[code]) return 2;
  return codeOf(m[2], names) === code ? 0 : 1;
}

/** The place in the physics list: what the game's hero data says of its own files, else what the name says. */
export function listRank(m: { path: string; origin: string; not_main?: boolean }, names: HeroNames, codeOf: CodeOf): number {
  return m.origin === "game" ? (m.not_main ? 1 : 0) : heroRank(m.path, names, codeOf);
}

/** The name of each model; those that would read the same get their folder, to tell the files apart. */
export function tellApart(paths: string[], name: (path: string) => string): Map<string, string> {
  const names = paths.map(name);
  const often = new Map<string, number>();
  for (const x of names) often.set(x, (often.get(x) ?? 0) + 1);
  return new Map(paths.map((p, i) => [p, often.get(names[i])! > 1 ? `${names[i]} · ${p.split("/").slice(1, -1).join("/")}` : names[i]]));
}
