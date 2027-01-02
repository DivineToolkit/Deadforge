// What the Recolor page's list holds and says.
type Row = { path: string; size: number; origin: string; hero: string | null; colors: number | null; error: string | null; /** Neither the game nor the mod has it. */ only_edit?: boolean };

/** The list, plus the effects changed before when no hero is chosen: else nothing could open them. One that only an edit holds goes with it. */
export function withChanged(files: Row[], heroes: string[], changed: Iterable<string>): Row[] {
  const now = new Set(changed);
  const here = files.filter((f) => !f.only_edit || now.has(f.path));
  const listed = new Set(here.map((f) => f.path));
  const more = [...now].filter((p) => !listed.has(p) && (!heroes.length || p.startsWith("particles/deadforge/")));
  return [...here, ...more.map((path) => ({ path, size: 0, origin: "game", hero: null, colors: null, error: null }))];
}

/** The hero choice that stands for every effect the game has. */
export const EVERY = "*";

/** The hero to show first when the opened VPK is the game itself: picking all of them would list everything. */
export const firstHero = (s: { whole_game?: boolean; heroes: string[]; all_heroes: string[] }, last: string | null) => (s.whole_game && !s.heroes.length ? (last ?? s.all_heroes[0] ?? null) : last);

/** Another text with every change of the effect editor, and the same one after a recolor. */
export const madeText = (changed: Iterable<{ path: string; own?: number }>) => [...changed].flatMap((x) => (x.own == null ? [] : `${x.path} ${x.own}`)).join();

/** What the preview of an effect found; `key`: the effect and the state of the mod it was asked for. */
export type Found = { key: string; paths: string[]; drawn: string[]; ends: number; unread: number };
/** The files that "this effect" means. Null until they are known for the effect that is open: those of another must not be changed. */
export const filesHere = (file: string | null, key: string, found: Found | null): string[] | null =>
  !file ? [] : found?.key !== key ? null : found.paths.length ? found.paths : [file];

/** How much of what these files draw is hidden in the game. */
export function hiddenOf(drawn: string[], edits: ReadonlyMap<string, { hidden?: boolean }>): "all" | "some" | null {
  const n = drawn.filter((p) => edits.get(p)?.hidden).length;
  return !n ? null : n === drawn.length ? "all" : "some";
}

/** What is said where colours are applied about files that play only when the effect ends. */
export const endsLine = (n: number): string | null =>
  n ? `${n === 1 ? "1 file of it plays" : `${n} files of it play`} only when the effect ends. Apply, Hide and Undo change ${n === 1 ? "it" : "them"} too, but the preview may not show it. To see the ending, press "End it now" on the Effects page.` : null;

/** What is said when no effect of the mod has a color; `bad`: some could not be read. */
export function noColors(mine: Pick<Row, "colors" | "error">[]): { bad: boolean; text: string } | null {
  if (!mine.length || mine.some((f) => (f.colors ?? 0) > 0)) return null;
  const unread = mine.filter((f) => f.error);
  if (unread.length) return { bad: true, text: `${unread.length} of ${mine.length} could not be read: ${unread[0].error}` };
  return { bad: false, text: `${mine.length === 1 ? "The effect of your mod stores no color of its own, so there is nothing in it" : "The effects of your mod store no colors of their own, so there is nothing in them"} to recolor. The Effects page can give a part a color: open the effect there and press "Edit this effect".` };
}

/** An effect of the mod that has no color. One that could not be read is none: its mark has to be seen. */
export const isColorless = (f: Pick<Row, "origin" | "colors" | "error">): boolean => f.origin === "mod" && !f.error && !f.colors;

/** How many effects are the mod's, and how many of them the list leaves out for having no colors. */
export const fromMod = (mine: number, left: number): string => (mine ? ` · ${mine} from your mod${left ? ` (${left} without colors not shown)` : ""}` : "");

/** What to do next while no effect is open. */
export function nextStep(s: { files: number; heroes: number; withGame: boolean }): string {
  if (s.files) return "Pick an effect on the left.";
  if (!s.withGame) return "This mod has no effects of its own. Open \"List options\" on the left and include the hero's effects from the game.";
  return s.heroes ? "No effects were found for this hero. Pick another hero on the left." : "Pick a hero on the left.";
}
