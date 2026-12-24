// The creator's changes as lines to read.
import { fieldName, plainName } from "../effects/classes.ts";
import type { At, Change, On } from "./model";
import { brief } from "./words.ts";

const fileName = (name: string) => (name.split("/").pop() ?? name).replace(/\.vpcf(_c)?$/, "").replace(/_/g, " ");
export const targetName = (on: On): string => (on.on === "system" ? "this emitter" : on.on === "part" ? plainName(on.class) || "a part" : fileName(on.name) || "an emitter");
/** "Value" or "Textures 1, Texture" */
export const pathName = (path: At["path"]): string =>
  path
    .map((p) => (typeof p === "number" ? String(p + 1) : fieldName(p)))
    .join(", ")
    .replace(/, (\d+)/g, " $1");
export const settingLabel = (at: At): string => `change ${pathName(at.path).toLowerCase()} of ${targetName(at)}`;

/** One line for a change: what, and from what to what. */
export function changeText(c: Change): string {
  switch (c.op) {
    case "set": {
      if (c.at.on === "child" && c.value.kind === "file") return c.value.name.startsWith("particles/deadforge/") ? `${targetName(c.at)} made this effect's own` : `${targetName(c.at)} replaced by ${fileName(c.value.name)}`;
      const was = c.was?.state === "stored" ? `${brief(c.was.value)} → ` : "";
      return `${targetName(c.at)}: ${pathName(c.at.path).toLowerCase()} ${was}${brief(c.value)}`;
    }
    case "reset":
      return `${targetName(c.at)}: ${pathName(c.at.path).toLowerCase()} as the game has it`;
    case "turn":
      return `${targetName(c.target)} turned ${c.enabled ? "on" : "off"}`;
    case "remove":
      return `${targetName(c.target)} removed`;
    case "duplicate":
      return `${targetName(c.target)} copied`;
    case "move":
      return `${targetName(c.target)} moved to place ${c.to + 1}`;
    case "insert":
      return `${(c.part_class && plainName(c.part_class)) || "A part"} added at place ${c.index + 1}`;
    case "insert_child":
      return `An emitter added at place ${c.index + 1}`;
    case "add_child":
      return `${fileName(c.name)} added`;
    case "add_item":
      return `${targetName(c.at)}: one more in ${pathName(c.at.path).toLowerCase()}`;
    case "remove_item":
      return `${targetName(c.at)}: one less in ${pathName(c.at.path).toLowerCase()}`;
    case "move_item":
      return `${targetName(c.at)}: another order in ${pathName(c.at.path).toLowerCase()}`;
    case "renumber":
      return `Control points ${c.points.map(([a, b]) => `${a} → ${b}`).join(", ")}`;
  }
}
