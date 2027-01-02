// Putting downloaded mods into the game's addons folder: picked in a dialog, or dropped anywhere on the window.
import { useSyncExternalStore } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { call } from "./call.ts";
import { savedGame } from "./gamePath.ts";
import { addonsOf } from "./library.ts";
import { sayFailed, wasCancelled } from "./jobs.ts";
import { blank, loadMeta, nameOfFile, saveMeta } from "./modNames.ts";
import { toast } from "./toast.ts";

export const scanMods = () => call("library_scan", { gameVpk: savedGame() });

/** The file being read before it can be added, 0 to 1. */
export type Reading = { name: string; part: number };
/** `at` counts up with every time mods were added. */
export type Added = { at: number; ids: string[]; refused: string[] };
let reading: Reading | null = null;
let last: Added = { at: 0, ids: [], refused: [] };
const subs = new Set<() => void>();
const tell = () => subs.forEach((f) => f());
const on = (f: () => void) => (subs.add(f), () => void subs.delete(f));
export const useReading = () => useSyncExternalStore(on, () => reading);
export const useAdded = () => useSyncExternalStore(on, () => last);

const PART = 16 * 1024 * 1024;
/** The page sees what is in a dropped file but not where it lies: it goes to the backend in parts. */
async function handOver(f: File): Promise<string> {
  const ext = f.name.split(".").pop()!.toLowerCase();
  let path = "";
  for (let at = 0; !path || at < f.size; at += PART) {
    reading = { name: f.name, part: at / Math.max(1, f.size) };
    tell();
    path = await call("voice_stage_file", await f.slice(at, at + PART).arrayBuffer(), { headers: path ? { "x-to": path.split(/[\\/]/).pop()! } : { "x-ext": ext } });
  }
  return path;
}

const isMod = (name: string) => /\.(vpk|zip)$/i.test(name);
const isPart = (name: string) => /_\d{3}\.vpk$/i.test(name);

/** What to do with a drop that holds a mod Deadforge can't take as it is; null for anything else. */
export const noMod = (folder: boolean, names: string[]): string | null =>
  names.some((n) => /\.(rar|7z)$/i.test(n))
    ? "Deadforge can't open .rar or .7z files. Unpack it first, then drop the .vpk that is in it."
    : folder
      ? "Open that folder and drop the .vpk that is in it."
      : null;

/** Files dropped on the window. */
export async function addDropped(files: File[]) {
  const mods = files.filter((f) => isMod(f.name));
  if (!mods.length) return toast("That is no mod. Drop a .vpk or a .zip with one in it.");
  // Its parts are only found beside it, and a dropped file has no place.
  if (mods.some((f) => isPart(f.name))) return toast("This mod comes in several files. Use Add mods… in the Mod Library and pick the one that ends in _dir.vpk.");
  const names = new Map<string, string>();
  try {
    for (const f of mods) names.set(await handOver(f), f.name);
  } catch (e) {
    return toast(`Could not read the dropped file: ${e}`);
  } finally {
    reading = null;
    tell();
  }
  await add([...names.keys()], (path) => names.get(path)!);
}

export async function pickMods() {
  const picked = await open({ title: "Add mods to the game", multiple: true, filters: [{ name: "Mods", extensions: ["vpk", "zip"] }] });
  if (picked?.length) await add([picked].flat().filter((f) => !isPart(f)), (path) => path);
}

const leaf = (p: string) => p.split(/[\\/]/).pop()!;
async function add(paths: string[], nameOf: (path: string) => string) {
  if (!paths.length) return toast("Pick the file that ends in _dir.vpk: the numbered ones are its parts and come with it.");
  try {
    const dir = addonsOf(await scanMods());
    const r = await call("library_add", { dir, files: paths });
    const from = new Map(paths.map((p) => [leaf(p), leaf(nameOf(p))]));
    const meta = loadMeta();
    for (const a of r.added) meta[a.id] = { ...blank(a.id), title: nameOfFile(from.get(a.from) ?? a.from) ?? blank(a.id).title };
    saveMeta(meta);
    // What the backend says goes by the name of the copy it was given.
    const refused = r.refused.map((x) => [...from].reduce((s, [was, is]) => s.replaceAll(was, is), x));
    last = { at: last.at + 1, ids: r.added.map((a) => a.id), refused };
    tell();
    const n = r.added.length;
    const notes = r.added.flatMap((a) => (a.note ? [n === 1 ? a.note : `${meta[a.id].title}: ${a.note}`] : []));
    if (n) toast([n === 1 ? `Added ${meta[r.added[0].id].title}. It is on.` : `Added ${n} mods. They are on.`, ...notes].join(" "));
    else if (refused.length === 1) toast(refused[0]);
  } catch (e) {
    if (wasCancelled(e)) toast("Adding was cancelled.");
    else sayFailed("library", e, "Could not add the mod");
  }
}
