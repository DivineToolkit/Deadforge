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

/** Puts every page's changes in, then runs `then`. One that fails throws, and `then` does not run. */
export async function afterPending<T>(then: () => Promise<T>): Promise<T> {
  for (const apply of [...held.values()]) await apply();
  return then();
}
