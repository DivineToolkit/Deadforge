// Which effect is being opened, and what an edit or the index of all effects changes about that.
import { isMade } from "../effect-edit/slots.ts";
import { placeKey } from "./shown.ts";
import { homesOf, onlyStarts, placeIn, type Known, type Node } from "./tree.ts";

/** What is open: an effect, the way down to one of its systems, whether that plays with what it starts, and as which use
 *  of the game: the first when none is chosen, the file alone for -1. `hero`: on whom, "" for nobody; when none is
 *  chosen, on the one whose ability it is. */
export type At = { path: string; place: number[]; together: boolean; use?: number; hero?: string; /** All of the effect plays, and only the system at `place` is seen. */ inside?: boolean; /** The effect that was picked, when it plays inside another. */ picked?: string };

/** The same effect, played the same way. */
export const sameAt = (a: At, b: At) => a.path === b.path && placeKey(a.place) === placeKey(b.place) && a.together === b.together && a.use === b.use && a.hero === b.hero && !a.inside === !b.inside;

/** Effects looked at to play one inside. */
const MOST_HOMES = 8;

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
  /** `found`: the way `find` looked for, not one that was chosen by hand. */
  play(found = false): () => boolean {
    this.path = null;
    if (!found) this.blind = null;
    return this.next();
  }
  stop() {
    this.play();
  }

  /** What to open again after an edit. */
  edited(picked: At | null): { find: string } | { play: At } | null {
    return this.path ? { find: this.path } : picked && { play: picked };
  }
  /** What to open again now that it is known what starts each effect. `differs`: whether it plays another way then. */
  known(isTouched: boolean, differs: (path: string) => boolean): string | null {
    const path = this.blind;
    this.blind = null;
    return path && (this.path === path || (!isTouched && differs(path))) ? path : null;
  }
  /** Whether what a slow action was asked for is still what is open. */
  isAt(now: At | null, path: string, place?: number[]): now is At {
    return !this.path && now?.path === path && (!place || placeKey(now.place) === placeKey(place));
  }
}

/** The effects that `path` can play inside: what only others start has its control points from them. */
export const homesFor = (path: string, known: Map<string, Known> | null, named: Set<string>) => (known && !named.has(path) ? homesOf(path, known, named) : []);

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
