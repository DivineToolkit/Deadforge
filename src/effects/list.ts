// The Effects page's list: which files a search finds, and which rows are on screen.
export type EffectFile = { path: string; mod: boolean; /** Who the effect belongs to, by the name players know. */ hero?: string };

/** The opened mod's own files first, then the game's, each by path. */
export function effectFiles(list: { mod_files: string[]; game_files: string[] }, heroOf: (folder: string) => string | undefined = () => undefined): EffectFile[] {
  const known = new Map<string, string | undefined>();
  const file = (mod: boolean) => (path: string) => {
    const folder = effectFolder(path);
    if (!known.has(folder)) known.set(folder, heroOf(folder));
    return { path, mod, hero: known.get(folder) };
  };
  return [...list.mod_files.map(file(true)), ...list.game_files.map(file(false))];
}

/** Files whose path or hero holds every word of the search, in any order. */
export function filterEffects(files: EffectFile[], search: string, onlyMod = false): EffectFile[] {
  // A pasted name may end in `.vpcf`, `.vpcf_c` or use spaces for underscores.
  const words = search.toLowerCase().replace(/\\/g, "/").split(/\s+/).filter(Boolean);
  if (!words.length && !onlyMod) return files;
  return files.filter((f) => {
    if (onlyMod && !f.mod) return false;
    const text = `${f.path} ${f.hero ?? ""}`.toLowerCase();
    return words.every((w) => text.includes(w));
  });
}

export const effectName = (path: string) => (path.split("/").pop() ?? path).replace(/\.vpcf(_c)?$/, "").replace(/_/g, " ");
export const effectFolder = (path: string) => path.split("/").slice(0, -1).join("/").replace(/^particles\/?/, "") || "particles";

/** The rows to draw of a list with rows of one height, a few more than are seen. */
export function visibleRows(count: number, row: number, scrollTop: number, height: number, extra = 6): { from: number; to: number } {
  const from = Math.max(0, Math.min(count, Math.floor(scrollTop / row) - extra));
  return { from, to: Math.min(count, Math.max(from, Math.ceil((scrollTop + height) / row) + extra)) };
}
