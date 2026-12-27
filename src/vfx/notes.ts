// Why the preview of the Recolor page shows nothing, or little, in a line.
import { drawnIn } from "../effects/packet.ts";
import type { Frame } from "../effects/packet";
import { farText, nothingTogether, tinyText, type JointInfo } from "../effects/info.ts";

const ELSEWHERE = "The Effects page has the controls for that.";

/** The same reason without advice about what only the Effects page has. */
export function here(reason: string): string {
  const said = reason.replace(/, or drag the time slider there/, "").split(/(?<=\.) (?=[A-Z])/);
  const kept = said.filter((s) => !/on the right|Press |see the right/.test(s));
  return [...kept, ...(kept.length < said.length ? [ELSEWHERE] : [])].join(" ");
}

/** `none`: why nothing of it is drawn; `hard`: why it is hard to see. */
export type Note = { none: string | null; hard: string | null };
export function noteOf(info: JointInfo): Note {
  const [none, hard] = [nothingTogether(info), farText(info) ?? tinyText(info)];
  return { none: none && here(none), hard: hard && here(hard) };
}

/** The line for a picture that is `empty` now, or not. */
export const lineOf = (note: Note, empty: boolean) => (note.none ? (empty ? note.none : null) : empty ? PAUSED : note.hard);

/** Seconds without a sprite before a word is said about it. */
const QUIET = 1;
/** Tells since when a picture is empty. */
export class Watch {
  private empty = 0;
  /** Whether nothing was drawn for a moment. */
  see(frame: Frame | null, seconds: number): boolean {
    this.empty = frame && !drawnIn(frame) ? this.empty + seconds : 0;
    return this.empty >= QUIET;
  }
}
/** What the pack does with a hidden effect that the picture shows in new colours. */
export const HIDDEN = { all: "Hidden in game: the pack draws nothing of it, whatever its colors.", some: "Part of it is hidden in game, whatever its colors." };
/** The line for the picture after the change; `recolored`: it is shown as if nothing were hidden. */
export const afterLine = (hidden: "all" | "some" | null, recolored: boolean, line: string | null) =>
  hidden === "all" ? (recolored ? HIDDEN.all : "Hidden in game") : hidden && (recolored || !line) ? HIDDEN.some : line;
export const PAUSED = "Nothing is drawn at this moment of the effect. Restart plays it again.";
