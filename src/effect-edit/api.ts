// The effect editor's calls to the backend (`src-tauri/src/effect_edit.rs`).
import { invoke } from "@tauri-apps/api/core";
import { ask } from "../lib/ask";
import { invoke as edit, invokeGroup } from "../lib/edits";
import { dropText } from "./changes.ts";
import type { CopyPlan, PointFix } from "./copying.ts";
import { refusalOf, type At, type Doc, type Lost, type NewPart, type On, type Op, type PartData, type Places, type PlainTexture, type Setting } from "./model.ts";

/** Asks before copies with changes in them are deleted too. */
async function asking<T>(run: (drop: boolean) => Promise<T>): Promise<T> {
  try {
    return await run(false);
  } catch (e) {
    const { drops } = refusalOf(e);
    if (!drops?.length) throw e;
    const answer = await ask({
      title: drops.length === 1 ? "Delete the copy too?" : "Delete the copies too?",
      text: dropText(drops),
      choices: [
        { id: "drop", label: "Delete", primary: true },
        { id: "keep", label: "Cancel" },
      ],
    });
    if (answer !== "drop") throw "Nothing was changed.";
    return run(true);
  }
}

/** The effect as it is now, with what was changed. Ask again after an undo or any other edit. */
export const openEdit = (path: string) => invoke<Doc>("effect_edit_open", { path });
/** Every setting of what `at` leads to; with an empty path of the part, child or emitter itself. */
export const readSettings = (path: string, at: At) => invoke<Setting[]>("effect_edit_fields", { path, at });
export type Applied = { effect: Doc; changed: boolean; notes: string[] };
/** Makes one undo step of changes, all or none. `notes`: what the creator should know about it. */
export const applyEdit = (path: string, label: string, ops: Op[]): Promise<Applied> =>
  asking(async (drop) => {
    let r: Applied | undefined;
    await invokeGroup(label, async (call) => {
      r = await call<Applied>("effect_edit_apply", { path, label, ops, drop });
    });
    return r!;
  });
/** Takes back everything the editor changed. A recolor stays. */
export const revertEdit = (path: string) => asking((drop) => edit<void>("effect_edit_revert", { path, drop }));

/** Every kind of part the game takes in a list of this effect. */
export const newParts = (path: string, list: string) => invoke<NewPart[]>("effect_edit_new_parts", { path, list });
/** The settings a part would have in a list of this effect. */
export const partFields = (path: string, list: string, part: PartData) => invoke<Setting[]>("effect_edit_part_fields", { path, list, part });
/** A part of the effect `path` as it is, to put into another one. */
export const partOf = (path: string, target: On) => invoke<PartData>("effect_edit_part", { path, target });

/** The changes that put new particles on these places, or with null on none. */
export const placeOps = (path: string, places: Places | null) => invoke<Op[]>("effect_edit_place_ops", { path, places });
/** The plain textures that are there. */
export const plainTextures = () => invoke<PlainTexture[]>("effect_edit_plain_textures");

/** `path`: the copy. */
export type Made = { path: string; notes: string[] };
/** Copies the emitter at `place` below `root`, so that only this effect starts it. */
export const makeOwn = (root: string, place: number[]) => edit<Made>("effect_edit_own", { root, place });
/** Duplicates an emitter that `path` starts, with a file of its own; the answer's `path` is empty where both must share one. */
export const duplicateEmitter = (path: string, target: On) => edit<Made>("effect_edit_duplicate", { path, target });
/** What copying `from` below `path` brings and needs. `root`: the effect `path` plays in; `above`: what starts `from` now. */
export const planBorrow = (path: string, from: string, root: string, above?: string) => invoke<CopyPlan>("effect_edit_borrow_plan", { path, from, root, above });
/** Copies the emitter `from` with all below it into the mod, started by the emitter `path`. */
export const borrow = (path: string, from: string, above?: string, points: PointFix[] = []) => edit<Made>("effect_edit_borrow", { path, from, above, points });
/** Makes the changes again on the file as the mod or the game has it now. */
export const replayEdit = (path: string) => asking((drop) => edit<{ effect: Doc; lost: Lost[] }>("effect_edit_replay", { path, drop }));
