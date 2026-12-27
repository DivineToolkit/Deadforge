// Opens effects for the Recolor page (`src-tauri/src/effect/recolor.rs`).
import { call } from "../lib/call";
import type { UseArg } from "../lib/commands.gen";
import { indexEffects, listAbilities } from "../effects/api";
import type { JointInfo } from "../effects/info";
import { homesOf, readIndex, type Known } from "../effects/tree";
import { planOf, type Colors, type Plan, type Root } from "./plan";

const readTree = async (path: string) => (await call("effect_recolor_tree", { path })) as Root;

/** Beside the effect of the Effects page; a few can be open. */
export const openColored = async ({ path, part, by, files }: Plan, colors: Colors) =>
  (await call("effect_recolor_open", { path, part, by: by as UseArg | null, colors, paths: files })) as JointInfo;

export const planAlone = async (path: string): Promise<Plan> => planOf(await readTree(path), path)!;

/** Effects looked at to play one inside, as on the Effects page. */
const MOST_HOMES = 8;
type All = { known: Map<string, Known>; named: Set<string> };
let all: { key: string; named: Promise<Set<string>>; ready: Promise<All> | null; done: boolean } | null = null;

function about(key: string) {
  if (all?.key !== key) all = { key, named: listAbilities().then((a) => new Set(a.flatMap((x) => x.effects))), ready: null, done: false };
  return all;
}

/** What only others start plays inside the first of them that does, which gives it its place and size. Null: it plays
 *  alone. `key` changes with the files. The first call reads the whole game: some seconds. */
export async function planInside(path: string, key: string): Promise<Plan | null> {
  const mine = about(key);
  const named = await mine.named;
  if (named.has(path)) return null;
  mine.ready ??= indexEffects().then((i) => ((mine.done = true), { known: readIndex(i), named }));
  const { known } = await mine.ready;
  for (const home of homesOf(path, known, named).slice(0, MOST_HOMES)) {
    const root = await readTree(home).catch(() => null);
    const plan = root && planOf(root, path);
    if (plan) return plan;
  }
  return null;
}

/** Whether `planInside` answers at once. */
export const knowsAll = (key: string) => all?.key === key && all.done;

/** The way the effect plays best, as far as that is known without waiting. */
export const planNow = async (path: string, key: string): Promise<Plan> => (knowsAll(key) && (await planInside(path, key).catch(() => null))) || planAlone(path);
