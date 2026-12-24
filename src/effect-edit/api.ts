// The effect editor's calls to the backend (`src-tauri/src/effect_edit.rs`).
import { invoke } from "@tauri-apps/api/core";
import { invoke as edit, invokeGroup } from "../lib/edits";
import type { At, Doc, Op, Setting } from "./model";

/** The effect as it is now, with what was changed. Ask again after an undo or any other edit. */
export const openEdit = (path: string) => invoke<Doc>("effect_edit_open", { path });
/** Every setting of what `at` leads to; with an empty path of the part, child or emitter itself. */
export const readSettings = (path: string, at: At) => invoke<Setting[]>("effect_edit_fields", { path, at });
export type Applied = { effect: Doc; changed: boolean; notes: string[] };
/** Makes one undo step of changes, all or none. `notes`: what the creator should know about it. */
export async function applyEdit(path: string, label: string, ops: Op[]): Promise<Applied> {
  let r: Applied | undefined;
  await invokeGroup(label, async (call) => {
    r = await call<Applied>("effect_edit_apply", { path, label, ops });
  });
  return r!;
}
/** Takes back everything the editor changed. A recolor stays. */
export const revertEdit = (path: string) => edit<void>("effect_edit_revert", { path });
