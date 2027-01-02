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

/** What a model is called in a list: "Lady Geist" for the hero's own, "Lady Geist: staff" for another file of
 * the hero, else what its file is called. The file itself belongs under the name. */
export function modelTitle(path: string, names: HeroNames, codeOf: CodeOf): string {
  const file = path.slice(path.lastIndexOf("/") + 1).replace(/\.vmdl_c$/, "");
  const folder = /^models\/heroes[^/]*\/([^/]+)\//.exec(path)?.[1];
  const code = folder && codeOf(folder, names);
  const hero = code && names.shown[code];
  if (!hero) return file;
  const parts = file.split("_");
  // "mo_krill_gun": the longest start that is the hero.
  for (let n = parts.length; n > 0; n--) {
    const start = parts.slice(0, n).join("_");
    // A number of a version tells two files of a hero apart.
    if (/_v\d+$/i.test(start) || codeOf(start, names) !== code) continue;
    const rest = parts.slice(n).join(" ");
    return rest ? `${hero}: ${rest}` : hero;
  }
  return `${hero}: ${file.replace(/_/g, " ")}`;
}

/** The place in the physics list: what the game's hero data says of its own files, else what the name says. */
export function listRank(m: { path: string; origin: string; not_main?: boolean }, names: HeroNames, codeOf: CodeOf): number {
  return m.origin === "game" ? (m.not_main ? 1 : 0) : heroRank(m.path, names, codeOf);
}

/** The name of each model; those that would read the same get their folder, and their file where that is the same too. */
export function tellApart(paths: string[], name: (path: string) => string): Map<string, string> {
  const twice = (all: string[]) => {
    const often = new Map<string, number>();
    for (const x of all) often.set(x, (often.get(x) ?? 0) + 1);
    return (x: string) => often.get(x)! > 1;
  };
  const names = paths.map(name);
  const same = twice(names);
  const longer = names.map((x, i) => (same(x) ? `${x} · ${paths[i].split("/").slice(1, -1).join("/")}` : x));
  const still = twice(longer);
  return new Map(paths.map((p, i) => [p, still(longer[i]) ? `${longer[i]}/${p.slice(p.lastIndexOf("/") + 1).replace(/\.vmdl_c$/, "")}` : longer[i]]));
}
