// Which hero a model file is, by the folder it lies in.

type CodeOf = (name: string, names: Record<string, string>) => string;

const tidy = (s: string) => s.charAt(0).toUpperCase() + s.slice(1).replace(/_/g, " ");

/** Folders of one hero share a key; a folder of no hero the game names keeps its own. */
export function folderHero(folder: string, names: Record<string, string>, codeOf: CodeOf): { key: string; name: string } {
  const code = codeOf(folder, names);
  return names[code] ? { key: code, name: names[code] } : { key: folder, name: tidy(folder) };
}

/** 0: a hero's own model, 1: another file of a hero, 2: the rest. */
export function heroRank(path: string, names: Record<string, string>, codeOf: CodeOf): number {
  const m = /^models\/heroes[^/]*\/([^/]+)\/(?:.*\/)?([^/]+)\.vmdl_c$/.exec(path);
  if (!m) return 2;
  const code = codeOf(m[1], names);
  if (!names[code]) return 2;
  return codeOf(m[2], names) === code ? 0 : 1;
}
