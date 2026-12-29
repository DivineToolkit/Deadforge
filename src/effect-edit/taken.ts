// The emitter a creator picked to put into another effect.
import { useSyncExternalStore } from "react";
import { effectName } from "../effects/list.ts";

/** `ways`: the ways up from it, the likeliest first, each from what starts it to the top. The first tells when it starts. */
export type Taken = { path: string; ways?: string[][]; /** It is one of a saved piece. */ piece?: Piece };
/** Shape of `Piece` in `src-tauri/src/effect_pieces.rs`; the first of `files` starts the others. */
export type Piece = { id: string; name: string; at: number; picture: string | null; files: string[]; /** Why it cannot be read; it then has no files. */ fault: string | null };
/** The effect that starts it. */
export const above = (t: Taken) => t.ways?.[0]?.[0];
/** What a creator calls it. */
export const takenName = (t: Taken) => t.piece?.name ?? effectName(t.path);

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
