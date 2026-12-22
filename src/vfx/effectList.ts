// What the Recolor page's list holds and says.
type Row = { path: string; size: number; origin: string; hero: string | null; colors: number | null; error: string | null };

/** The list, plus the effects changed before when no hero is chosen: else nothing could open them. */
export function withChanged(files: Row[], heroes: string[], changed: Iterable<string>): Row[] {
  if (heroes.length) return files;
  const listed = new Set(files.map((f) => f.path));
  const more = [...changed].filter((p) => !listed.has(p));
  return [...files, ...more.map((path) => ({ path, size: 0, origin: "game", hero: null, colors: null, error: null }))];
}

/** What to do next while no effect is open. */
export function nextStep(s: { files: number; heroes: number; withGame: boolean }): string {
  if (s.files) return "Pick an effect on the left.";
  if (!s.withGame) return "This mod has no effects of its own. Open \"List options\" on the left and include the hero's effects from the game.";
  return s.heroes ? "No effects were found for this hero. Pick another hero on the left." : "Pick a hero on the left.";
}
