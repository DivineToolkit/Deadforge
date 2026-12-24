// Which places of the effect the creator changed, as they are numbered now.
import type { At, Change, On, Value } from "./model";

/** `was`: what was there before, when one step can bring it back. `whole`: the part or child itself is new, moved or turned. */
export type Mark = { on: On; path: At["path"]; was?: { state: "unset" } | { state: "stored"; value: Value }; whole: boolean };

const sameList = (a: On, b: On) => (a.on === "part" && b.on === "part" ? a.list === b.list : a.on === b.on);
const place = (on: On) => (on.on === "system" ? -1 : on.index);
const key = (path: At["path"]) => path.join("/");

/** The numbers in a change are those of its moment, so later ones that insert, move or remove shift the marks before them. */
export function marksOf(changes: Change[]): Mark[] {
  let marks: Mark[] = [];
  const shift = (of: On, to: (i: number) => number | null) => {
    marks = marks.flatMap((m) => {
      if (m.on.on === "system" || !sameList(m.on, of)) return [m];
      const index = to(m.on.index);
      return index == null ? [] : [{ ...m, on: { ...m.on, index } }];
    });
  };
  const whole = (on: On) => marks.push({ on, path: [], whole: true });
  for (const c of changes) {
    switch (c.op) {
      case "set":
      case "reset": {
        const { path, ...on } = c.at;
        const first = marks.find((m) => !m.whole && sameList(m.on, on) && place(m.on) === place(on) && key(m.path) === key(path));
        // Numbers of list items are not followed.
        const back = c.was && c.was.state !== "unreadable" && !path.some((p) => typeof p === "number") ? { was: c.was } : {};
        if (!first) marks.push({ on, path, whole: false, ...back });
        break;
      }
      case "add_item":
      case "remove_item":
      case "move_item": {
        const { path, ...on } = c.at;
        marks.push({ on, path, whole: false });
        break;
      }
      case "turn":
        whole(c.target);
        break;
      case "remove": {
        const at = place(c.target);
        shift(c.target, (i) => (i === at ? null : i > at ? i - 1 : i));
        break;
      }
      case "duplicate": {
        const at = place(c.target);
        shift(c.target, (i) => (i > at ? i + 1 : i));
        if (c.target.on !== "system") whole({ ...c.target, index: at + 1 });
        break;
      }
      case "move": {
        const [from, to] = [place(c.target), c.to];
        shift(c.target, (i) => (i === from ? to : i > from && i <= to ? i - 1 : i < from && i >= to ? i + 1 : i));
        if (c.target.on !== "system") whole({ ...c.target, index: to });
        break;
      }
      case "insert":
      case "insert_child":
      case "add_child": {
        const on: On = c.op === "insert" ? { on: "part", list: c.list, index: c.index, class: "" } : { on: "child", index: c.index, name: c.op === "add_child" ? c.name : "" };
        shift(on, (i) => (i >= c.index ? i + 1 : i));
        whole(on);
        break;
      }
    }
  }
  return marks;
}

/** The marks on a part, a child or the emitter itself. */
export const marksOn = (marks: Mark[], on: On) => marks.filter((m) => sameList(m.on, on) && place(m.on) === place(on));
/** The mark on a setting, or on something inside it. */
export const markAt = (marks: Mark[], path: At["path"]): Mark | undefined =>
  marks.find((m) => !m.whole && key(m.path) === key(path)) ?? marks.find((m) => !m.whole && m.path.length > path.length && path.every((p, i) => m.path[i] === p));
