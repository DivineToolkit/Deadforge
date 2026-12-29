// "Extract to VPK": put files of the opened mod (your changes included) in a VPK of their own.
import { call, CallError } from "./call";
import { open, save } from "@tauri-apps/plugin-dialog";
import { fmtSize } from "../components/fileTypes";
import { savedFirst } from "./edits";
import { noted, sayFailed, wasCancelled } from "./jobs";
import { packNotes } from "./pack";
import { toast } from "./toast";
import { grouped } from "./numbers.ts";

export type VpkOut = { path: string; files: number; bytes: number; left_out?: number; unplayed?: number; other_data?: boolean };
export const safeName = (s: string) => s.replace(/[\\/:*?"<>|]+/g, "_").trim() || "files";
const said = (r: VpkOut) => {
  const notes = packNotes(r);
  return `${grouped(r.files)} file${r.files === 1 ? "" : "s"} (${fmtSize(r.bytes)}) in ${r.path}${notes && "."}${notes}`;
};

/** The backend's answer to a pack that would hold nothing: here that is no failure. */
const empty = (e: unknown) => e instanceof CallError && e.kind === "empty";

/** Ask for a name and write a VPK with `run`, a job of `kind`. */
export async function toVpk(name: string, run: (output: string) => Promise<VpkOut>, kind: "extract" | "pack" = "extract"): Promise<string | null> {
  // Only a pack holds the changes themselves.
  if (kind === "pack") {
    try {
      if (!(await savedFirst())) return null;
    } catch (e) {
      toast(String(e));
      return null;
    }
  }
  const output = await save({ title: "Extract to VPK", defaultPath: `${safeName(name)}_dir.vpk`, filters: [{ name: "VPK", extensions: ["vpk"] }] });
  if (!output) return null;
  try {
    const text = "Extracted " + said(await run(output));
    toast(text);
    return text;
  } catch (e) {
    if (kind === "pack" && empty(e)) {
      noted(kind, "failed", e);
      toast("Nothing to extract: the mod has no changes");
    }
    // The job strip says it was cancelled.
    else if (!wasCancelled(e)) sayFailed(kind, e, "Could not extract");
    return null;
  }
}
/** Files and whole folders of the opened mod. */
export const filesToVpk = (name: string, what: { paths?: string[]; folders?: string[]; game?: boolean }) =>
  toVpk(name, (output) => call("extract_vpk", { paths: what.paths ?? [], folders: what.folders ?? [], game: what.game ?? false, output }));
/** Game models and everything they use. */
export const modelsToVpk = (name: string, paths: string[]) => toVpk(name, (output) => call("extractor_vpk", { paths, output }));

/** Ask for a folder and put things in it with `run`, which returns what to say. */
export async function toFolder(run: (dir: string) => Promise<string>): Promise<string | null> {
  const dir = await open({ directory: true, multiple: false, title: "Where to extract to" });
  if (typeof dir !== "string") return null;
  try {
    const text = await run(dir);
    toast(text);
    return text;
  } catch (e) {
    if (!wasCancelled(e)) sayFailed("extract", e, "Could not extract");
    return null;
  }
}
