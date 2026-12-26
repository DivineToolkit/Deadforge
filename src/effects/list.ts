// The Effects page's list: which files a search finds, and which rows are on screen.
import { isKind, namesClass, type Kind, type Known, type Plays } from "./tree.ts";

export type EffectFile = { path: string; mod: boolean; /** Who the effect belongs to, by the name players know. */ hero?: string };

/** The opened mod's own files first, then the game's, each by path. */
export function effectFiles(list: { mod_files: string[]; game_files: string[] }, heroOf: (folder: string) => string | undefined = () => undefined, ownerOf: (path: string) => string | undefined = () => undefined): EffectFile[] {
  const known = new Map<string, string | undefined>();
  const file = (mod: boolean) => (path: string) => {
    const folder = effectFolder(path);
    if (!known.has(folder)) known.set(folder, heroOf(folder));
    return { path, mod, hero: known.get(folder) ?? ownerOf(path) };
  };
  return [...list.mod_files.map(file(true)), ...list.game_files.map(file(false))];
}

/** What the list is narrowed to, the search aside. */
export type Narrow = {
  hero?: string;
  /** Effects an ability names. */
  paths?: Set<string>;
  kind?: Kind;
  plays?: Plays;
};

/** Files whose path, hero or classes hold every word of the search, in any order. `known` is what the index says. */
export function filterEffects(files: EffectFile[], search: string, onlyMod = false, narrow: Narrow = {}, known: Map<string, Known> | null = null): EffectFile[] {
  // A pasted name may end in `.vpcf`, `.vpcf_c` or use spaces for underscores.
  const words = search.toLowerCase().replace(/\\/g, "/").split(/\s+/).filter(Boolean);
  const { hero, paths, kind, plays } = narrow;
  if (!words.length && !onlyMod && !hero && !paths && !kind && !plays) return files;
  return files.filter((f) => {
    if (onlyMod && !f.mod) return false;
    if ((hero && f.hero !== hero) || (paths && !paths.has(f.path))) return false;
    const about = known?.get(f.path);
    if ((kind && !(about && isKind(about.classes, kind))) || (plays && about?.plays !== plays)) return false;
    const text = `${f.path} ${f.hero ?? ""}`.toLowerCase();
    return words.every((w) => text.includes(w) || (about != null && namesClass(w, about.classes)));
  });
}

export const effectName = (path: string) => (path.split("/").pop() ?? path).replace(/\.vpcf(_c)?$/, "").replace(/_/g, " ");
export const effectFolder = (path: string) => path.split("/").slice(0, -1).join("/").replace(/^particles\/?/, "") || "particles";

/** What an ability or item is called in a choice, by name; those the game gives no name come apart. */
export function abilityLabels(all: { code: string; name?: string | null }[]): { named: [code: string, label: string][]; unnamed: [code: string, label: string][] } {
  const plain = (code: string) => code.replace(/_/g, " ");
  const count = new Map<string, number>();
  for (const { name } of all) if (name) count.set(name, (count.get(name) ?? 0) + 1);
  const label = (a: { code: string; name?: string | null }): [string, string] => [a.code, !a.name ? plain(a.code) : count.get(a.name)! > 1 ? `${a.name} · ${plain(a.code)}` : a.name];
  const sorted = (some: typeof all) => some.map(label).sort((a, b) => a[1].localeCompare(b[1]));
  return { named: sorted(all.filter((a) => a.name)), unnamed: sorted(all.filter((a) => !a.name)) };
}

/** The rows to draw of a list with rows of one height, a few more than are seen. */
export function visibleRows(count: number, row: number, scrollTop: number, height: number, extra = 6): { from: number; to: number } {
  const from = Math.max(0, Math.min(count, Math.floor(scrollTop / row) - extra));
  return { from, to: Math.min(count, Math.max(from, Math.ceil((scrollTop + height) / row) + extra)) };
}
