// The creator's changes as lines to read.
import { fieldName, plainName } from "../effects/classes.ts";
import type { At, Change, Doc, Dropped, On } from "./model";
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
    case "replace":
      return `“${fileName(c.name)}” put here instead`;
    case "renumber":
      return `Control points ${c.points.map(([a, b]) => `${a} → ${b}`).join(", ")}`;
  }
}

/** What to do when the file below the changes is not the newest; null when it is. Without changes only the old file is left to drop. */
export function newerFile(doc: Pick<Doc, "other_start" | "unlisted" | "changes">): { said: string; button: string; way: "replay" | "revert" } | null {
  if (!doc.other_start) return null;
  if (doc.unlisted) return { said: "An older version of Deadforge changed this effect and kept no list of what it did. You can go on from there, or drop it.", button: "Go back to the original", way: "revert" };
  const said = "The game or your mod has a newer version of this file.";
  return doc.changes.length
    ? { said: `${said} Your changes are on the one they were made on, so what is new is missing.`, button: "Make my changes on the new version", way: "replay" }
    : { said: `${said} You changed nothing here that is still on the list, but your mod holds the old version.`, button: "Use the new version", way: "revert" };
}

/** "2 changes and what the Recolor page did" */
const lostIn = (d: Dropped) => [d.changes > 0 && `${d.changes} change${d.changes === 1 ? "" : "s"}`, d.look && "what the Recolor page did"].filter(Boolean).join(" and ");
const lostWith = (d: Dropped) => `“${fileName(d.path)}”${lostIn(d) && ` with ${lostIn(d)}`}`;
/** What the deletion of an effect takes with it. */
export function deleteText(drops: Dropped[]): string {
  const [here, copies] = [drops.find((d) => d.here), drops.filter((d) => !d.here)];
  return [
    `The effect is deleted${here ? `, with ${lostIn(here)}` : ""}.`,
    copies.length > 0 && `${copies.length === 1 ? "A copy that only this effect starts goes" : "Copies that only this effect starts go"} too: ${copies.map(lostWith).join(", ")}.`,
    "Undo brings everything back.",
  ]
    .filter(Boolean)
    .join(" ");
}
export const deleteTitle = (path: string): string => `Delete “${fileName(path)}”?`;

/** What goes with a change besides what it says. */
export function dropText(drops: Dropped[]): string {
  const [here, copies] = [drops.filter((d) => d.here), drops.filter((d) => !d.here)];
  return [
    here.length > 0 && `What you did here is lost: ${here.map(lostWith).join(", ")}.`,
    copies.length > 0 && `Your mod has ${copies.length === 1 ? "a copy" : "copies"} only for this effect: ${copies.map(lostWith).join(", ")}. ${copies.length === 1 ? "It is" : "They are"} deleted too.`,
    "Undo brings everything back.",
  ]
    .filter(Boolean)
    .join(" ");
}
export const dropTitle = (drops: Dropped[]): string => (drops.some((d) => d.here) ? "Lose your changes?" : drops.length === 1 ? "Delete the copy too?" : "Delete the copies too?");
