// The Effects page's list: which files a search finds, and which rows are on screen.
import { isKind, namesClass, type Ability, type Kind, type Known, type Plays } from "./tree.ts";

export type EffectFile = { path: string; /** The mod has it, or changes the one of the game. */ mod: boolean; /** Who the effect belongs to, by the name players know. */ hero?: string; /** What else that hero is found by: the game's name and code name. */ also?: string };

/** The opened mod's own files first, then the game's, each by path. */
export function effectFiles(list: { mod_files: string[]; changed: string[]; game_files: string[] }, heroOf: (folder: string) => string | undefined = () => undefined, ownerOf: (path: string) => string | undefined = () => undefined, others: Map<string, string> = new Map()): EffectFile[] {
  const known = new Map<string, string | undefined>();
  const changed = new Set(list.changed);
  const file = (mod: boolean) => (path: string) => {
    const folder = effectFolder(path);
    if (!known.has(folder)) known.set(folder, heroOf(folder));
    const hero = known.get(folder) ?? ownerOf(path);
    const also = hero && others.get(hero);
    return { path, mod: mod || changed.has(path), hero, ...(also && { also }) };
  };
  return [...list.mod_files.map(file(true)), ...list.game_files.map(file(false))];
}

/** The game's names and the code names of the heroes, by the names in `shown`, which a mod may change. */
export function otherNames(game: Record<string, string>, shown: Record<string, string>): Map<string, string> {
  const all = new Map<string, string>();
  for (const [code, name] of Object.entries(game)) {
    const now = shown[code] ?? name;
    all.set(now, [all.get(now), name, code].filter(Boolean).join(" "));
  }
  return all;
}

/** Folders heroes share, where a file starts with the name of its hero. */
const LOOSE = ["abilities", "generic", "hideout", "status_fx", "weapon_fx/tracers"];
/** Effects of others that start with a hero's code name. */
const OTHERS = /^ghost_(of_|soldier_|box_|fire)/;

/** Who the effects belong to: which hero a folder is called after, and whose abilities alone name an effect. Found by the names the `game`
 *  has, as its folders keep them, and said by those in `shown`, which a mod may change.
 *  Recolor tells it the same way (crates/dl-vfx/src/owner.rs). */
export function effectHeroes(game: Record<string, string>, shown: Record<string, string>, abilities: Pick<Ability, "heroes" | "effects">[], codeOf: (name: string, names: Record<string, string>) => string) {
  const owners = new Map<string, string | null>();
  for (const a of abilities)
    for (const h of a.heroes)
      for (const p of a.effects) {
        const other = owners.get(p);
        owners.set(p, game[h] && other !== null && (other === undefined || game[other] === game[h]) ? h : null);
      }
  const nameOf = (code: string | null | undefined) => (code && game[code] ? (shown[code] ?? game[code]) : undefined);
  const called = (part: string) => nameOf(codeOf(part, game));
  const heroOf = (folder: string) => {
    const last = folder.split("/").pop()!;
    // A copy has the name of its effect as a folder.
    for (const part of !folder.startsWith("deadforge/") ? folder.split("/") : OTHERS.test(last) ? [] : [last.split("_")[0]]) {
      // Shared effects, not the hero of that code name.
      if (part === "generic") continue;
      const name = called(part);
      if (name) return name;
    }
  };
  const ownerOf = (path: string) => {
    if (owners.has(path)) return nameOf(owners.get(path));
    const start = LOOSE.includes(effectFolder(path)) ? path.split("/").pop()!.match(/^([^_]+)_/)?.[1] : undefined;
    return start && start !== "generic" ? called(start) : undefined;
  };
  return { heroOf, ownerOf };
}

/** Whether a code name or a path is of the developers' own tries. */
export const isTest = (code: string) => /(^|[/_])(tests?|debug|dev|template|dummy|targetdummy|genericperson)(?=[/_.\d]|$)/.test(code.toLowerCase());

/** The heroes a player can know. */
export const realHeroes = (names: Record<string, string>) => Object.fromEntries(Object.entries(names).filter(([code]) => !isTest(code)));

/** Without the tries that no ability names; what lies outside the folder of effects comes last. The mod's own all stay. */
export function withoutTests(files: EffectFile[], named: Set<string>): EffectFile[] {
  const real = files.filter((f) => f.mod || named.has(f.path) || !isTest(f.path));
  const apart = (f: EffectFile) => !f.mod && !f.path.startsWith("particles/");
  return [...real.filter((f) => !apart(f)), ...real.filter(apart)];
}

/** Abilities or items of one name as one, with the effects of all. */
export function joinNamed(all: Ability[]): Ability[] {
  const of = new Map<string, Ability>();
  for (const a of all) {
    const [key, old] = [a.name || `/${a.code}`, of.get(a.name || `/${a.code}`)];
    of.set(key, old ? { ...old, heroes: [...new Set([...old.heroes, ...a.heroes])], effects: [...new Set([...old.effects, ...a.effects])] } : a);
  }
  return [...of.values()];
}

/** What the list is narrowed to, the search aside. */
export type Narrow = {
  hero?: string;
  /** Effects an ability names. */
  paths?: Set<string>;
  kind?: Kind;
  plays?: Plays;
  /** Only what nothing in the game's files names. */
  unnamed?: boolean;
};

/** Files whose path, hero or classes hold every word of the search, in any order. `known` is what the index says. */
export function filterEffects(files: EffectFile[], search: string, onlyMod = false, narrow: Narrow = {}, known: Map<string, Known> | null = null): EffectFile[] {
  // A pasted name may end in `.vpcf`, `.vpcf_c` or use spaces for underscores.
  const words = search.toLowerCase().replace(/\\/g, "/").split(/\s+/).filter(Boolean);
  const { hero, paths, kind, plays, unnamed } = narrow;
  if (!words.length && !onlyMod && !hero && !paths && !kind && !plays && !unnamed) return files;
  return files.filter((f) => {
    if (onlyMod && !f.mod) return false;
    if ((hero && f.hero !== hero) || (paths && !paths.has(f.path))) return false;
    const about = known?.get(f.path);
    if ((kind && !(about && isKind(about.classes, kind))) || (plays && about?.plays !== plays) || (unnamed && !about?.unnamed)) return false;
    const text = `${f.path} ${f.hero ?? ""} ${f.also ?? ""}`.toLowerCase();
    return words.every((w) => text.includes(w) || (about != null && namesClass(w, about.classes)));
  });
}

export const [MY_MOD, SHARED, OUTSIDE] = ["My mod", " (shared)", "Outside the effects folder"];
/** The group of the list an effect is in: the mod's own, else `within` when that is given, its hero, or its folder. */
export function effectGroup(f: EffectFile, within?: string): string {
  if (f.mod) return MY_MOD;
  if (within) return within;
  if (f.hero) return f.hero;
  if (!f.path.startsWith("particles/")) return OUTSIDE;
  const top = effectFolder(f.path).split("/")[0].replace(/_/g, " ");
  return `${top[0].toUpperCase()}${top.slice(1)}${SHARED}`;
}

/** How many of `paths` nothing in the game's files names. Each has its grade all the same. Null while one of
 *  them is not in the index: what is `known` may be from before the game was read. */
export const countUnnamed = (paths: string[], known: Map<string, Pick<Known, "unnamed">> | null) => (known && paths.every((p) => known.has(p)) ? paths.filter((p) => known.get(p)!.unnamed).length : null);

/** The name of a file in words; one that would read as an opinion stays as the file has it. */
export const inWords = (name: string) => (/_(bad|wrong|broken)$/.test(name) ? name : name.replace(/_/g, " "));
export const effectName = (path: string) => inWords((path.split("/").pop() ?? path).replace(/\.vpcf(_c)?$/, ""));
export const effectFolder = (path: string) => path.split("/").slice(0, -1).join("/").replace(/^particles\/?/, "") || "particles";

/** The folder as the list says it: the app's own names say nothing. */
export const shownFolder = (path: string) => (path.startsWith("particles/deadforge/") ? "made for your mod" : effectFolder(path));

/** The same in two parts: the first gives way where both do not fit, so the last folder stays readable. */
export function folderParts(path: string): [start: string, last: string] {
  const folder = shownFolder(path);
  const cut = folder.lastIndexOf("/");
  return cut < 0 ? ["", folder] : [folder.slice(0, cut), folder.slice(cut)];
}

/** An ability or item without a name for players: "sprint" from "citadel_ability_sprint", "weapon" from "citadel_weapon_bull_set" */
export const codeWords = (code: string) => (code.replace(/^citadel_(weapon)_\w+_set$/, "$1").replace(/^(citadel_)?(ability_|upgrade_)|^citadel_/, "") || code).replace(/_/g, " ");

/** The same where a name stands: "Sprint" */
export const codeName = (code: string) => codeWords(code).replace(/^./, (c) => c.toUpperCase());

/** What an ability or item is called in a choice, by name; those the game gives no name come apart. */
export function abilityLabels(all: { code: string; name?: string | null }[]): { named: [code: string, label: string][]; unnamed: [code: string, label: string][] } {
  const short = all.map((a) => codeWords(a.code));
  const plain = (code: string) => (short.filter((s) => s === codeWords(code)).length > 1 ? code.replace(/^citadel_(?=weapon_)/, "").replace(/_/g, " ") : codeWords(code));
  const count = new Map<string, number>();
  for (const { name } of all) if (name) count.set(name, (count.get(name) ?? 0) + 1);
  const label = (a: { code: string; name?: string | null }): [string, string] => [a.code, !a.name ? plain(a.code).replace(/^./, (c) => c.toUpperCase()) : count.get(a.name)! > 1 ? `${a.name} · ${plain(a.code)}` : a.name];
  const sorted = (some: typeof all) => some.map(label).sort((a, b) => a[1].localeCompare(b[1]));
  return { named: sorted(all.filter((a) => a.name)), unnamed: sorted(all.filter((a) => !a.name)) };
}

/** The rows to draw of a list with rows of one height, a few more than are seen. */
export function visibleRows(count: number, row: number, scrollTop: number, height: number, extra = 6): { from: number; to: number } {
  const from = Math.max(0, Math.min(count, Math.floor(scrollTop / row) - extra));
  return { from, to: Math.min(count, Math.max(from, Math.ceil((scrollTop + height) / row) + extra)) };
}
