// Changes a page shows but has not put into the mod yet (sliders). Saving puts them in first.
type Apply = () => Promise<unknown>;

const held = new Map<object, Apply>();
const heard = new Set<() => void>();

export const hasPending = () => held.size > 0;

/** `apply` puts the owner's changes into the mod; null = it has none left. */
export function setPending(owner: object, apply: Apply | null) {
  const had = hasPending();
  if (apply) held.set(owner, apply);
  else held.delete(owner);
  if (had !== hasPending()) for (const f of heard) f();
}

/** Tells when there are pending changes, or none any more. */
export function onPending(f: () => void): () => void {
  heard.add(f);
  return () => void heard.delete(f);
}

/** What to say when a page's changes would not go in, so nothing was saved. */
export const notPut = (page: string, what: string, why: string) =>
  `Nothing was saved. ${what} could not be put into the mod: ${why.replace(/\.\s*$/, "")}. Open the ${page} page and undo that change (Ctrl+Z), or pick something else there and discard it.`;

/** Puts every page's changes in with `run`, then runs `then`. One that fails throws, and `then` does not run. */
export async function afterPending<T>(then: () => Promise<T>, run: (apply: Apply) => Promise<unknown> = (apply) => apply()): Promise<T> {
  for (const apply of [...held.values()]) await run(apply);
  return then();
}
