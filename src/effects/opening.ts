// Which effect is being opened, and what an edit or the index of all effects changes about that.
import { isMade } from "../effect-edit/slots.ts";
import type { Memory } from "../lib/settings";
import { effectName } from "./list.ts";
import { placeKey } from "./shown.ts";
import { homesOf, onlyStarts, placeIn, wayTo, type Known, type Node } from "./tree.ts";

/** What is open: an effect, the way down to one of its systems, whether that plays with what it starts, and as which use
 *  of the game: the first when none is chosen, the file alone for -1. `hero`: on whom, "" for nobody; when none is
 *  chosen, on the one whose ability it is. */
export type At = { path: string; place: number[]; together: boolean; use?: number; hero?: string; /** All of the effect plays, and only the system at `place` is seen. */ inside?: boolean; /** The effect that was picked, when it plays inside another. */ picked?: string };

/** The same effect, played the same way. */
export const sameAt = (a: At, b: At) => a.path === b.path && placeKey(a.place) === placeKey(b.place) && a.together === b.together && a.use === b.use && a.hero === b.hero && !a.inside === !b.inside;

/** Why the effect at `path` does not open when no file is there. `another`: the mod is not the one it was opened in. */
export function goneText(path: string, another = false): string {
  const name = `“${effectName(path)}”`;
  if (another) return `${name} is not in the mod that is open now.`;
  return path.startsWith("particles/deadforge/") ? `${name} is not in your mod any more. Undo or Redo can bring it back.` : `Neither the game nor your mod has ${name} now.`;
}

/** Whether the backend found no file at `path`, and not that it could not be read. */
export const isGone = (error: unknown, path: string): boolean => String(error).includes(`Neither the game nor your mod has ${path}.`);

/** Effects looked at to play one inside. */
export const MOST_HOMES = 8;

/** Only the newest opening may show what it read. */
export class Opening {
  /** The effect whose tree is still read, so how it plays is not known. */
  path: string | null = null;
  /** The effect opened before it was known what starts it. */
  private blind: string | null = null;
  private turn = 0;

  private next(): () => boolean {
    const mine = ++this.turn;
    return () => mine === this.turn;
  }
  /** Begins to look how `path` plays. What it gives tells whether this is still the newest. */
  find(path: string, isKnown: boolean): () => boolean {
    this.path = path;
    this.blind = isKnown ? null : path;
    return this.next();
  }
  /** `byHand`: this way was chosen, so the index does not change it. */
  play(byHand = true): () => boolean {
    this.path = null;
    if (byHand) this.blind = null;
    return this.next();
  }
  stop() {
    this.play();
  }

  /** What to open again after an edit. */
  edited(picked: At | null): { find: string } | { play: At } | null {
    return this.path ? { find: this.path } : picked && { play: picked };
  }
  /** What to open again now that it is known what starts each effect. `differs`: whether it plays another way then.
   *  `isTyping`: a value is not sent yet, so this is to be asked again once it is. */
  known(isTouched: boolean, differs: (path: string) => boolean, isTyping = false): string | null {
    if (isTyping) return null;
    const path = this.blind;
    this.blind = null;
    return path && (this.path === path || (!isTouched && differs(path))) ? path : null;
  }
  /** Whether what a slow action was asked for is still what is open. */
  isAt(now: At | null, path: string): now is At {
    return !this.path && now?.path === path;
  }
}

/** Where the system at `place` is once the one at `gone` is removed: what went with it leaves its starter, and those
 *  after it move up. */
export function placeWithout(place: number[], gone: number[]): number[] {
  const at = gone.length - 1;
  const isBeside = at >= 0 && place.length > at && gone.slice(0, at).every((n, i) => n === place[i]);
  if (!isBeside || place[at] < gone[at]) return place;
  return place[at] === gone[at] ? gone.slice(0, at) : [...place.slice(0, at), place[at] - 1, ...place.slice(at + 1)];
}

/** What to open once the system at `gone` is removed; null when what is open stays where it is. */
export function without(now: At, gone: number[]): At | null {
  const place = placeWithout(now.place, gone);
  if (placeKey(place) === placeKey(now.place)) return null;
  // Of one that played inside its effect, the effect is left.
  return place.length === now.place.length ? { ...now, place } : { ...now, place, together: now.together || !!now.inside, picked: undefined };
}

/** The effects that `path` can play inside: what only others start has its control points from them. */
export const homesFor = (path: string, known: Map<string, Known> | null, named: Set<string>) => (known && !named.has(path) ? homesOf(path, known, named) : []);

/** The system `last` of the effect at `path`, as it was open the last time; null when the effect does not start it any more. */
export async function wayBack<T extends Node>(path: string, last: NonNullable<Memory["system"]>, read: (path: string) => Promise<T>): Promise<{ at: At; tree: T } | null> {
  const tree = await read(path).catch(() => null);
  if (!tree) return null;
  const way = wayTo(tree, last.place);
  const isThere = way.length > last.place.length && way[way.length - 1].path === last.path;
  const place = isThere ? last.place : placeIn(tree, last.path);
  return place && { at: { path, place, together: last.together, inside: last.inside }, tree };
}

/** How an effect plays when it is picked; null when a newer one was. */
export async function wayIn<T extends Node>(path: string, homes: string[], read: (path: string) => Promise<T>, isNewest: () => boolean): Promise<{ at: At; tree?: T } | null> {
  for (const home of homes.slice(0, MOST_HOMES)) {
    const tree = await read(home).catch(() => null);
    if (!isNewest()) return null;
    const place = tree && placeIn(tree, path);
    if (place) return { at: { path: home, place, together: false, inside: true, picked: path }, tree };
  }
  const tree = await read(path).catch(() => undefined);
  // One begun from nothing only starts others.
  return isNewest() ? { at: { path, place: [], together: isMade(path) || (!!tree && onlyStarts(tree)) }, tree } : null;
}
