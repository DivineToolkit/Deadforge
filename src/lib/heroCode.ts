// A hero's code name, from any name their files go by.

const plain = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");

/** `old`: older code names, with those of today. */
export function codeOf(x: string, names: Record<string, string>, old: Record<string, string>): string {
  const c = x.toLowerCase().replace(/_v\d+$/, "");
  if (old[c]) return old[c];
  if (names[c]) return c;
  return Object.entries(names).find(([, v]) => plain(v) === plain(c))?.[0] ?? c;
}
