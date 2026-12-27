/** A place in an ability whose data names the open effect. `class`: of the part of the ability it stands in. `changed`: the game names another one there. `quick`: the casting mode it asks of the player, if any. `refused`: why it can get no copy there. */
export type Preview = { ability: string; field: string; class: string; changed: boolean; quick?: "on" | "off" | "not_instant" | "not_confirm"; refused?: string };

const id = (p: Preview) => `${p.ability} ${p.field}`;
const last = (p: Preview) => p.field.split("/").pop() ?? "";
const words = (s: string) =>
  s
    .replace(/^m_(str|sz)?|^(citadel_)?modifier_(citadel_)?/, "")
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_\s]+/g, " ")
    .trim()
    .toLowerCase();

/** Every place with a label, by name. What tells places of one name apart is added until no two are alike, a number last. */
export function placeLabels(all: Preview[], name: (ability: string) => string): { id: string; place: Preview; label: string }[] {
  let labelled = all.map((place) => ({ id: id(place), place, label: name(place.ability), more: [] as string[] }));
  const full = (x: { label: string; more: string[] }) => (x.more.length ? `${x.label} (${x.more.join(", ")})` : x.label);
  for (const part of [(p: Preview) => p.ability, (p: Preview) => words(p.class), (p: Preview) => words(last(p)), null]) {
    const was = labelled;
    labelled = was.map((x) => {
      const alike = was.filter((y) => full(y) === full(x));
      const says = part ? part(x.place) : `place ${alike.indexOf(x) + 1}`;
      const tells = part ? new Set(alike.map((y) => part(y.place))).size > 1 : alike.length > 1;
      return tells && says ? { ...x, more: [...x.more, says] } : x;
    });
  }
  return labelled.map((x) => ({ id: x.id, place: x.place, label: full(x) })).sort((a, b) => a.label.localeCompare(b.label));
}

const WHEN: Record<string, string> = {
  m_skillshotMissParticle: " when a cast is refused, for example without a target or out of range",
};

// The names are those of the game's settings.
const QUICK = {
  on: " It plays only for a player whose casting mode for this ability is Instant Cast or Quick Cast.",
  off: " It shows only for a player whose casting mode for this ability is Confirm Cast or Quick Cast.",
  not_instant: " It does not show for a player whose casting mode for this ability is Instant Cast.",
  not_confirm: " It does not play for a player whose casting mode for this ability is Confirm Cast.",
};

// The server starts these too, by the game's own name.
const BOTH = ["m_previewParticle", "m_TargetPreviewParticle"];

/** Why an effect gets no copy, if no place that names it takes one. */
export function refusedText(all: Preview[]): string | null {
  const why = all.every((p) => p.refused) && all[0]?.refused;
  if (!why) return null;
  return all.length > 1 ? `${why} None of the ${all.length} places in the ability data that name it can take a copy.` : why;
}

/** `all`: how many places in the ability data start this effect. */
export function previewText(p: Preview, name: string, all: number): string {
  const quick = p.quick ? QUICK[p.quick] : "";
  const others = quick + (BOTH.includes(last(p)) ? " Other players may still see the game's own effect." : "");
  if (p.changed) return `${name} plays this file of your mod, not the game's own effect.${others} For that your mod holds the game's whole ability data as it was when you packed it: after a game update, open your saved changes and pack the mod again.`;
  const shared = all > 1 ? "The same file is started in other places too, so a change here shows there as well. " : "";
  const when = WHEN[last(p)] ?? (/preview/i.test(p.field) ? " while you aim" : "");
  return `${name} starts this effect${when}. ${shared}With a copy of its own, what you change shows only there.${others} Your mod then holds the game's ability data too.`;
}
