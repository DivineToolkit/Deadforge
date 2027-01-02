// Picking rows as in a file explorer: a click takes one, Ctrl adds or removes one, Shift takes the
// range from the last click. The same everywhere a list lets several rows be changed at once.

export type How = { shift?: boolean; ctrl?: boolean };
/** `at` is the row the next range starts from. */
export type Picks = { set: ReadonlySet<string>; at: string | null };
export const NOTHING: Picks = { set: new Set(), at: null };

export const howOf = (e: { shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }): How => ({ shift: e.shiftKey, ctrl: e.ctrlKey || e.metaKey });

/** The picks after a click on `key`; `order` holds the rows as they stand on screen. */
export function pick(p: Picks, order: readonly string[], key: string, how: How = {}): Picks {
  const from = how.shift && p.at != null ? order.indexOf(p.at) : -1;
  const to = order.indexOf(key);
  if (from >= 0 && to >= 0) {
    const range = order.slice(Math.min(from, to), Math.max(from, to) + 1);
    return { set: new Set(how.ctrl ? [...p.set, ...range] : range), at: p.at };
  }
  if (!how.ctrl) return { set: new Set([key]), at: key };
  const set = new Set(p.set);
  if (!set.delete(key)) set.add(key);
  return { set, at: key };
}

/** A click on a row's own box: only that row changes, or with Shift the range takes the box's new state. */
export function tick(p: Picks, order: readonly string[], key: string, how: How = {}): Picks {
  const from = how.shift && p.at != null ? order.indexOf(p.at) : -1;
  const to = order.indexOf(key);
  if (from < 0 || to < 0) return pick(p, order, key, { ctrl: true });
  const on = !p.set.has(key);
  const set = new Set(p.set);
  for (const k of order.slice(Math.min(from, to), Math.max(from, to) + 1)) on ? set.add(k) : set.delete(k);
  return { set, at: key };
}

/** The row an arrow key goes to from `at`. */
export function step(order: readonly string[], at: string | null, by: number): string | null {
  if (!order.length) return null;
  const i = at == null ? -1 : order.indexOf(at);
  return order[i < 0 ? (by > 0 ? 0 : order.length - 1) : Math.max(0, Math.min(order.length - 1, i + by))];
}

/** Where an arrow key goes on from: with Shift the end of the range that moves, else the row that was picked last. */
export function reached(p: Picks, order: readonly string[], shift: boolean): string | null {
  const at = p.at == null ? -1 : order.indexOf(p.at);
  if (!shift || at < 0) return p.at;
  const run = (by: 1 | -1) => {
    let i = at;
    while (p.set.has(order[i + by])) i += by;
    return i;
  };
  const down = run(1);
  return order[down > at ? down : run(-1)];
}
