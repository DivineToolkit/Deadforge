// What the Library page has done to a mod: turned on or off, put together, taken out of its pack.
import { call, CallError } from "./call.ts";

export const NO_ADDONS = "Deadforge couldn't find the game's addons folder. Open a mod in the VPK Browser once and link the game VPK there.";

/** The addons folder of the last look; fails with what to do when there is none. */
export function addonsOf(info: { dir: string | null } | null): string {
  if (!info?.dir) throw new CallError(NO_ADDONS);
  return info.dir;
}

type Seen = Parameters<typeof addonsOf>[0];
export const turnMod = async (info: Seen, id: string, enable: boolean) => call("library_toggle", { dir: addonsOf(info), id, enable });
export const putModTogether = async (info: Seen, id: string) => call("library_put_together", { dir: addonsOf(info), id });
export const extractMod = async (info: Seen, id: string, outDir: string, name: string) => call("library_extract", { dir: addonsOf(info), id, outDir, name });
export const exportMod = async (info: Seen, id: string, output: string) => call("library_export", { dir: addonsOf(info), id, output });

/** What the page says while its switch or its repair runs. */
export const busyText = (what: "on" | "off" | "together" | "export" | "gone") =>
  ({
    on: "Turning it on: moving its files. This can take a while on a busy computer.",
    off: "Turning it off: first checking that Deadlock does not have it open, then moving its files. This can take a while on a busy computer.",
    together: "Putting it together: checking that Deadlock is not running, then moving its files.",
    export: "Writing the zip…",
    gone: "Moving its files to the Recycle Bin…",
  })[what];

/** Why a torn mod can't be extracted, and what to do; `null` for a whole one. */
export function tornNote(torn: { text: string; ready: boolean } | undefined): string | null {
  if (!torn) return null;
  return torn.ready ? "Put it together first: this mod's files do not lie together, so it can't be extracted yet." : `It can't be extracted yet. ${torn.text}`;
}
