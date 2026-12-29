// How the game's code plays an effect, from `crates/dl-effect/src/driving.rs`.
import { codeName, effectName } from "./list.ts";
import type { DrivingSet } from "../lib/commands.gen";
import type { Ability } from "./tree";

export type UseKind =
  | "modifier" | "screen" | "muzzle" | "cast_event" | "carried" | "cast" | "shot" | "melee" | "projectile" | "tracer"
  | "bullet_impact" | "hit" | "impact" | "explosion" | "ground" | "beam" | "tether" | "preview" | "clip" | "model" | "map" | "panel" | "code" | "other";
/** How the game ends it: nobody does, with its ending, or gone at once. */
export type Ends = "alone" | "full" | "gone" | "unknown";
/** A control point that code writes, always with three numbers; null: that number is not known, and the file's stays. `on`: an attachment of the hero that it follows. */
export type PointSet = DrivingSet;
/** `whole`: its code sets no other point. `like`: the effect that starts this one, or that the game takes it for: all of it is that one's. */
export type Use = { by: string; field: string; kind: UseKind; ends: Ends; configuration: string | null; sets: PointSet[]; whole: boolean; like: string | null };

export const KIND: Record<UseKind, string> = {
  modifier: "on somebody, as its data says",
  screen: "on the screen",
  muzzle: "at a muzzle",
  cast_event: "at the cast",
  carried: "on somebody",
  cast: "at the cast",
  shot: "at a shot",
  melee: "at a melee strike",
  projectile: "a projectile",
  tracer: "a bullet's trail",
  bullet_impact: "where a bullet hits",
  hit: "on who is hit",
  impact: "where it hits",
  explosion: "an explosion",
  ground: "an area on the ground",
  beam: "a beam",
  tether: "a tether",
  preview: "a preview of the target",
  clip: "at a moment of an animation",
  model: "on a model",
  map: "at a place of the map",
  panel: "on a panel of the screen",
  code: "by the game's own code",
  other: "when it plays is not known",
};

/** One name for each use: who plays it, and as what. The field tells apart those that would read the same. */
export function useNames(uses: Use[], abilities: Pick<Ability, "code" | "name">[]): string[] {
  const names = new Map(abilities.map((a) => [a.code, a.name]));
  const short = uses.map((u) => `${names.get(u.by) || codeName(u.by)}: ${KIND[u.kind]}`);
  return short.map((s, i) => (short.indexOf(s) === short.lastIndexOf(s) ? s : `${s} (${uses[i].field.replace(/^m_/, "")})`));
}

/** The use that is played; none for the file alone (-1). */
export const useOf = (uses: Use[], chosen: number | undefined): Use | null => uses[chosen ?? 0] ?? null;

/** The use of what the creator came from, one of the codes `from`; none when that is the first anyway. */
export function useFrom(uses: Use[], from: string[] | undefined): number | undefined {
  const at = uses.findIndex((u) => from?.includes(u.by));
  return at > 0 ? at : undefined;
}

const ENDS: Record<Ends, string> = {
  alone: "The game lets it end by itself.",
  full: "The game ends it with its ending: End it now.",
  gone: "The game takes it away at once: Destroy at once.",
  unknown: "How the game ends it is not known.",
};
/** What is said below the choice. */
export function useText(use: Use | null, named: boolean): string {
  if (!use) return named ? "The file alone: its own control points, none of an ability." : "No ability, unit or modifier in the game's data names this effect, so what the game sets for it is not known here. It plays as its file says.";
  if (use.like) return `The game starts it through ${effectName(use.like)}, or in its place. It gets what that one gets here, which is likely, not read. ${ENDS[use.ends]}`;
  const read = use.sets.some((s) => s.sure || s.chosen);
  const guessed = use.sets.some((s) => !s.sure && !s.chosen);
  const map = use.kind === "map" && "Where it stands and what the map sets for it were read in an earlier version of the map. The map changed since, and this was not compared again.";
  const how = map ? map : use.whole && guessed ? "Which points its code sets was read from the game, but not all that it puts there." : read && guessed ? "Some of what the game sets for it was read from the game. The rest is worked out and can be wrong." : read || use.whole ? "What the game sets for it was read from the game." : use.sets.length ? "What its code sets goes by what the game does for this kind of use, not by this ability's own code." : "";
  return [how, use.sets.some((s) => s.at.some((v) => v)) && "Sizes and times are those without upgrades.", ENDS[use.ends]].filter(Boolean).join(" ");
}
