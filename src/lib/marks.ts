// The effects the user starred or opened last, the same on every page that lists effects.
import { useSyncExternalStore } from "react";
import { withRecent } from "./grouped";
import { memory, remember } from "./settings";

type Marks = { stars: string[]; recent: string[] };
let marks: Marks = { stars: memory().effectStars ?? [], recent: memory().effectRecent ?? [] };
const askers = new Set<() => void>();
function set(next: Partial<Marks>) {
  marks = { ...marks, ...next };
  remember({ effectStars: marks.stars, effectRecent: marks.recent });
  askers.forEach((ask) => ask());
}
export const toggleStar = (path: string) => set({ stars: marks.stars.includes(path) ? marks.stars.filter((p) => p !== path) : [path, ...marks.stars] });
export const openedEffect = (path: string) => marks.recent[0] !== path && set({ recent: withRecent(marks.recent, path) });
export const useMarks = () => useSyncExternalStore((ask) => (askers.add(ask), () => void askers.delete(ask)), () => marks);
