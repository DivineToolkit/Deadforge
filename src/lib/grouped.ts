// Long lists in groups that open and close: which rows there are, and where the arrow keys go.

export type Group<T> = { name: string; items: T[] };
export type GroupRow<T> = { group: string; count: number; open: boolean } | { item: T; group: string };
export const isHead = <T>(r: GroupRow<T>): r is { group: string; count: number; open: boolean } => !("item" in r);

/** Groups by name, `first` and `last` at the ends, the items in the order they came. */
export function grouped<T>(items: readonly T[], groupOf: (item: T) => string, first: readonly string[] = [], last: readonly string[] = []): Group<T>[] {
  const of = new Map<string, T[]>();
  for (const item of items) {
    const name = groupOf(item);
    const all = of.get(name);
    if (all) all.push(item);
    else of.set(name, [item]);
  }
  const rank = (name: string) => (first.includes(name) ? first.indexOf(name) - first.length : last.includes(name) ? 1 + last.indexOf(name) : 0);
  return [...of].map(([name, all]) => ({ name, items: all })).sort((a, b) => rank(a.name) - rank(b.name) || a.name.localeCompare(b.name));
}

/** The rows of the groups; a single group needs no head. */
export function rowsOfGroups<T>(groups: readonly Group<T>[], isOpen: (name: string) => boolean): GroupRow<T>[] {
  if (groups.length === 1) return groups[0].items.map((item) => ({ item, group: groups[0].name }));
  return groups.flatMap((g): GroupRow<T>[] => {
    const open = isOpen(g.name);
    return [{ group: g.name, count: g.items.length, open }, ...(open ? g.items.map((item) => ({ item, group: g.name })) : [])];
  });
}

/** What a key does on the row `at` (-1: none): the row to go to, or a group to open or close. */
export function treeKey<T>(rows: readonly GroupRow<T>[], at: number, key: string, page: number): { to: number } | { toggle: string } | null {
  if (!rows.length) return null;
  const end = rows.length - 1;
  const step = ({ ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page } as Record<string, number>)[key];
  if (step) return { to: at < 0 ? 0 : Math.max(0, Math.min(end, at + step)) };
  if (key === "Home") return { to: 0 };
  if (key === "End") return { to: end };
  const row = rows[at];
  if (!row) return null;
  if (isHead(row)) {
    if (key === "Enter" || key === " " || (key === "ArrowRight" && !row.open) || (key === "ArrowLeft" && row.open)) return { toggle: row.group };
    return key === "ArrowRight" && at < end ? { to: at + 1 } : null;
  }
  if (key !== "ArrowLeft") return null;
  const head = rows.findIndex((r) => isHead(r) && r.group === row.group);
  return head < 0 ? null : { to: head };
}

/** `list` with `one` first and once, no longer than `most`. */
export const withRecent = (list: readonly string[], one: string, most = 30) => [one, ...list.filter((x) => x !== one)].slice(0, most);

/** `on` with these ticked, or with none of them. */
export function withTicks(on: ReadonlySet<string>, ids: Iterable<string>, to: boolean): Set<string> {
  const next = new Set(on);
  for (const id of ids) to ? next.add(id) : next.delete(id);
  return next;
}

/** Everything from `a` to `b` in `order`, whichever comes first; only `b` when `a` is not there. */
export function between(order: readonly string[], a: string | null, b: string): string[] {
  const [i, j] = [a == null ? -1 : order.indexOf(a), order.indexOf(b)];
  return i < 0 || j < 0 ? [b] : order.slice(Math.min(i, j), Math.max(i, j) + 1);
}
