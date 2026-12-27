// The emitter a creator picked to put into another effect.
import { useSyncExternalStore } from "react";

/** `above`: the effect that starts it, which says when. */
export type Taken = { path: string; above?: string };

let taken: Taken | null = null;
const subs = new Set<() => void>();
export function take(t: Taken | null) {
  taken = t;
  subs.forEach((f) => f());
}
export const useTaken = () =>
  useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => taken,
  );
