// Asks how a picture goes into its place, from anywhere; FrameDialog shows the question.
import { useSyncExternalStore } from "react";
import type { Framing, Size } from "./framing";

/** A picture of the game that is replaced. `old`: what it shows now. `cutout`: its see-through part, 0 to 1. */
export type Place = Size & { path: string; name: string; old: string; cutout: number };
export type Given = Size & { url: string; opaque: boolean; name: string };
export type How = { framing: Framing; fill: [number, number, number] | null; sharpen: boolean; keepShape: boolean };
export type Framed = { given: Given; places: Place[]; answer: (how: How | null) => void };

let open: Framed | null = null;
const subs = new Set<() => void>();
const put = (q: Framed | null) => {
  open = q;
  subs.forEach((f) => f());
};

/** How to put `given` into `places`; null when it was called off. */
export function askFraming(given: Given, places: Place[]): Promise<How | null> {
  open?.answer(null);
  return new Promise((resolve) => {
    const one: Framed = { given, places, answer: (how) => (open === one && put(null), resolve(how)) };
    put(one);
  });
}

export const useFraming = (): Framed | null =>
  useSyncExternalStore(
    (f) => (subs.add(f), () => void subs.delete(f)),
    () => open,
  );
