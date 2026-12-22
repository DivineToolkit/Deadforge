// Numbers that change while an effect plays, for the few places that show them.
import { useSyncExternalStore } from "react";

export class Live<T> {
  private listeners = new Set<() => void>();
  constructor(private value: T) {}
  get = () => this.value;
  set(value: T) {
    if (JSON.stringify(value) === JSON.stringify(this.value)) return;
    this.value = value;
    this.listeners.forEach((l) => l());
  }
  listen = (l: () => void) => {
    this.listeners.add(l);
    return () => void this.listeners.delete(l);
  };
}

/** One number out of a live value; only a change of that number draws again. */
export const useLive = <T, R extends string | number | null>(live: Live<T>, pick: (value: T) => R): R => useSyncExternalStore(live.listen, () => pick(live.get()));
