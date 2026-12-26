/** An ability whose data names the open effect as its preview. `changed`: the game names another one there. */
export type Preview = { ability: string; field: string; changed: boolean };

/** `all`: how many abilities start this effect as their preview. */
export function previewText(p: Preview, name: string, all: number): string {
  if (p.changed) return `${name} plays this file of your mod, not the game's own effect. For that your mod holds the game's whole ability data as it was when you packed it: after a game update, open your saved changes and pack the mod again.`;
  const shared = all > 1 ? "Other abilities start the same file, so a change here shows on them too. " : "";
  return `${name} starts this effect while you aim. ${shared}With a copy of its own, what you change shows only there. Your mod then holds the game's ability data too.`;
}
