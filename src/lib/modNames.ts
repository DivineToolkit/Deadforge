// What the Mod Library knows about each mod: the name and picture you gave it, kept on this computer
// by the mod's file, and what can be told from the files in it.
import type { HeroNames, ModLooks } from "./commands.gen";
import { fileKind, KIND_ORDER } from "../components/fileTypes.ts";
import { grouped } from "./numbers.ts";

export type ModMeta = { title: string; author: string; license: string; thumb?: string; added: number };
export type Metas = Record<string, ModMeta>;
const KEY = "dl.library";

export function loadMeta(): Metas {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}
/** False when there is no room for it: then it is only known until the app is closed. */
export function saveMeta(m: Metas): boolean {
  try {
    localStorage.setItem(KEY, JSON.stringify(m));
    globalThis.window?.dispatchEvent?.(new Event("df-names"));
    return true;
  } catch {
    return false;
  }
}

/** What Deadlock Mod Manager puts before the file of a mod that was added by hand. It tells a person nothing. */
const LOCAL = /^local-[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}_/i;
/** `pak05_dir.vpk` is "pak05", also as `local-<its id>_pak05_dir.vpk`. */
export const stem = (name: string) => name.replace(/^.*[\\/]/, "").replace(LOCAL, "").replace(/(_dir)?\.(vpk|zip)$/i, "");
/** What a mod was called before anyone named it. */
const unnamed = (name: string) => "Mod " + stem(name);
export const blank = (name: string): ModMeta => ({ title: unnamed(name), author: "", license: "", added: Date.now() });
export const isNamed = (id: string, m: ModMeta | undefined) => !!m?.title.trim() && !/^Mod (local-[0-9a-f-]{36}_)?pak\d\d$/i.test(m.title) && m.title !== unnamed(id);

/** The name a mod has in the library (by its file in addons, e.g. `pak05_dir.vpk`). */
export function modTitle(id: string): string | undefined {
  return loadMeta()[id]?.title;
}
/** Name a mod in the library (used when packing). */
export function setModTitle(id: string, title: string) {
  const m = loadMeta();
  m[id] = { ...blank(id), ...m[id], title };
  saveMeta(m);
}

/** A name from a downloaded file: "haze_red-skin_v2_dir.vpk" is "Haze red-skin v2". A plain pak number is no name. */
export function nameOfFile(file: string): string | null {
  const s = stem(file).replace(/[_\s]+/g, " ").trim();
  return !s || /^pak\d\d$/i.test(s) ? null : s.charAt(0).toUpperCase() + s.slice(1);
}

/** How many files of each kind, the ones people look for first. */
export function kindsOf(looks: Pick<ModLooks, "kinds">): { id: string; label: string; n: number }[] {
  const n = new Map<string, number>();
  for (const [ext, k] of Object.entries(looks.kinds)) n.set(fileKind(ext).id, (n.get(fileKind(ext).id) ?? 0) + k);
  return KIND_ORDER.flatMap((k) => (n.get(k.id) ? [{ id: k.id, label: k.label, n: n.get(k.id)! }] : []));
}

const FILES: Record<string, string> = { ui: "interface file", text: "data file", other: "other file" };
/** "40 textures" */
export const kindText = (k: { id: string; label: string; n: number }) => `${grouped(k.n)} ${FILES[k.id] ?? k.label.toLowerCase()}${k.n === 1 ? "" : "s"}`;

const ABOUT: [kind: string, word: string, alone: string][] = [["model", "model", "Model"], ["sound", "sounds", "Sound"], ["effect", "effects", "Effect"], ["anim", "animations", "Animation"], ["ui", "interface", "Interface"], ["texture", "pictures", "Picture"]];
/** What to call a mod that nobody named: by its file where that has a name, else by what is in it: "Haze model",
 * "Haze and Seven sounds", "Sound mod pak05". */
export function guessName(id: string, looks: ModLooks | undefined, names: HeroNames): string {
  const own = nameOfFile(id);
  if (own || !looks) return own ?? unnamed(id);
  const has = new Set(kindsOf(looks).map((k) => k.id));
  const what = ABOUT.find(([k]) => has.has(k));
  const all = looks.heroes.map((h) => names.shown[h] ?? names.game[h] ?? h);
  // The game's own stand-in comes along with many a mod and says nothing about it.
  const real = all.filter((h) => !/^test hero$/i.test(h));
  const heroes = real.length ? real : all;
  if (!heroes.length) return what ? `${what[2]} mod ${stem(id)}` : unnamed(id);
  const who = heroes.length > 2 ? `${heroes[0]} and ${heroes.length - 1} more` : heroes.join(" and ");
  return what ? `${who} ${what[1]}` : who;
}

/** The names of `ids`; where two would read the same, each gets its number. */
export function namesApart(ids: string[], name: (id: string) => string): Map<string, string> {
  const often = new Map<string, number>();
  for (const id of ids) often.set(name(id), (often.get(name(id)) ?? 0) + 1);
  return new Map(ids.map((id) => [id, often.get(name(id))! > 1 && !name(id).includes(stem(id)) ? `${name(id)} (${stem(id)})` : name(id)]));
}

/** "3 of its files are in Hat too, but different": what the game can take from only one of them. */
export function clashText(looks: ModLooks | undefined, title: (id: string) => string): string | null {
  if (!looks?.clashes.length) return null;
  return looks.clashes.map((c) => `${grouped(c.files)} of its files ${c.files === 1 ? "is" : "are"} in ${title(c.id)} too, but different`).join(", and ") + ". The game uses only one of them.";
}

/** What is wrong with a mod's own file. */
export const cutText = (looks: ModLooks | undefined): string | null =>
  looks?.gone.length
    ? `This mod comes in several files, and ${looks.gone.length === 1 ? "one of them is" : "some of them are"} missing or damaged: ${looks.gone.join(", ")}. What is in ${looks.gone.length === 1 ? "it" : "them"} does not work in the game. Add the mod again: the new one takes its place.`
    : looks?.cut ? "The end of this mod's file is missing, as when a download breaks off, so parts of it don't work in the game. Download it again and add it: the new one takes its place." : null;

export function ago(t: number, now = Date.now()) {
  const m = Math.round((now - t) / 60000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  return d === 1 ? "yesterday" : `${d} days ago`;
}
