// Where the systems of an effect come from.
import { rowsOf, wayTo, type Node } from "../effects/tree.ts";

/** How often `root` starts the file of the system at `place`. */
export function timesIn(root: Node, place: number[]): number {
  const [node] = wayTo(root, place).slice(-1);
  return rowsOf(root).filter((r) => r.node.path === node.path).length;
}

/** The note on every one of them; null when there is only one. */
export function sharedText(times: number): string | null {
  if (times < 2) return null;
  return times === 2 ? "This effect starts this emitter twice. What you change here changes the other one as well." : `This effect starts this emitter ${times} times. What you change here changes all of them.`;
}
