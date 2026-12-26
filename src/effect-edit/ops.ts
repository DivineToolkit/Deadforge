// The changes behind the editor's buttons.
import type { At, Change, On, Op, PartData, PartList, PlainTexture, Value } from "./model";

/** Turns off what is on, and on what is off. */
export const switched = (target: On, now: { enabled: boolean }): Op => ({ op: "turn", target, enabled: !now.enabled });

/** Moves the part at `i` past its neighbour: up with -1, down with 1. Null at the ends. */
export function stepped(target: On, parts: { index: number }[], i: number, step: -1 | 1): Op | null {
  const to = parts[i + step];
  return to ? { op: "move", target, to: to.index } : null;
}

/** Puts a part after the last one. */
export const appended = (list: PartList, part: PartData): Op => ({ op: "insert", list: list.list, index: (list.parts[list.parts.length - 1]?.index ?? -1) + 1, part });

/** Gives a setting what was stored before the changes. */
export const backTo = (at: At, was: NonNullable<Change["was"]>): Op => (was.state === "stored" ? { op: "set", at, value: was.value } : { op: "reset", at });

/** Changes one item of a list. */
export const withItem = (at: At, items: Value[], i: number, value: Value): Op => ({ op: "set", at, value: { kind: "list", items: items.map((v, n) => (n === i ? value : v)) } });

/** Gives a setting a plain texture, and its layer the use that goes with it. */
export function plainPicked(at: At, t: PlainTexture): Op[] {
  const ops: Op[] = [{ op: "set", at, value: { kind: "file", name: t.file } }];
  if (t.layer && at.path[0] === "m_vecTexturesInput") ops.push({ op: "set", at: { ...at, path: [...at.path.slice(0, -1), "m_nTextureType"] }, value: { kind: "choice", choice: t.layer } });
  return ops;
}
