/** A place in an ability whose data names the open effect. `changed`: the game names another one there. */
export type Preview = { ability: string; field: string; changed: boolean };

const id = (p: Preview) => `${p.ability} ${p.field}`;

/** Every place with a label, by name. An ability that starts the effect in several places gets a number for each. */
export function placeLabels(all: Preview[], name: (ability: string) => string): { id: string; place: Preview; label: string }[] {
  const seen = new Map<string, number>();
  const count = (a: string) => all.filter((p) => p.ability === a).length;
  const labelled = all.map((place) => {
    const n = (seen.get(place.ability) ?? 0) + 1;
    seen.set(place.ability, n);
    return { id: id(place), place, label: n > 1 || count(place.ability) > 1 ? `${name(place.ability)} (place ${n})` : name(place.ability) };
  });
  return labelled.sort((a, b) => a.label.localeCompare(b.label));
}

/** `all`: how many places in the ability data start this effect. */
export function previewText(p: Preview, name: string, all: number): string {
  if (p.changed) return `${name} plays this file of your mod, not the game's own effect. For that your mod holds the game's whole ability data as it was when you packed it: after a game update, open your saved changes and pack the mod again.`;
  const shared = all > 1 ? "The same file is started in other places too, so a change here shows there as well. " : "";
  const when = /preview/i.test(p.field) ? " while you aim" : "";
  return `${name} starts this effect${when}. ${shared}With a copy of its own, what you change shows only there. Your mod then holds the game's ability data too.`;
}
