// The effect editor's calls to the backend (`src-tauri/src/effect_edit.rs`).
import { invoke } from "@tauri-apps/api/core";
import { invoke as edit, invokeGroup } from "../lib/edits";
import type { At, Doc, Lost, NewPart, On, Op, PartData, Setting } from "./model";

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

/** Every kind of part the game takes in a list of this effect. */
export const newParts = (path: string, list: string) => invoke<NewPart[]>("effect_edit_new_parts", { path, list });
/** The settings a part would have in a list of this effect. */
export const partFields = (path: string, list: string, part: PartData) => invoke<Setting[]>("effect_edit_part_fields", { path, list, part });
/** A part of the effect `path` as it is, to put into another one. */
export const partOf = (path: string, target: On) => invoke<PartData>("effect_edit_part", { path, target });

/** `path`: the copy. */
export type Made = { path: string; notes: string[] };
/** Copies the emitter at `place` below `root`, so that only this effect starts it. */
export const makeOwn = (root: string, place: number[]) => edit<Made>("effect_edit_own", { root, place });
/** Duplicates an emitter that `path` starts, with a file of its own; the answer's `path` is empty where both must share one. */
export const duplicateEmitter = (path: string, target: On) => edit<Made>("effect_edit_duplicate", { path, target });
/** Copies the effect `from` into the mod, started by the emitter `path`. */
export const borrow = (path: string, from: string) => edit<Made>("effect_edit_borrow", { path, from });
/** Makes the changes again on the file as the mod or the game has it now. */
export const replayEdit = (path: string) => edit<{ effect: Doc; lost: Lost[] }>("effect_edit_replay", { path });
