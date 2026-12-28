// The effect editor's calls to the backend (`src-tauri/src/effect_edit.rs`).
import { call } from "../lib/call";
import { ask } from "../lib/ask";
import { editCall } from "../lib/editCall";
import { invokeGroup } from "../lib/edits";
import { deleteText, deleteTitle, dropText, dropTitle } from "./changes.ts";
import type { CopyPlan, End, PointFix } from "./copying.ts";
import type { Slot, StandIn } from "./slots.ts";
import { above, type Piece, type Taken } from "./taken.ts";
import { refusalOf, type At, type Doc, type Dropped, type Lost, type NewPart, type On, type Op, type PartData, type Places, type PlainTexture, type Setting, type Shape } from "./model.ts";

type Question = { title: string; text: string; go: string };
const losing = (drops: Dropped[]): Question => ({ title: dropTitle(drops), text: dropText(drops), go: drops.some((d) => d.here) ? "Put it here" : "Delete" });

/** Asks before anything a creator changed is lost. */
async function asking<T>(run: (drop: boolean) => Promise<T>, question = losing): Promise<T> {
  try {
    return await run(false);
  } catch (e) {
    const { drops } = refusalOf(e);
    if (!drops?.length) throw e;
    const { title, text, go } = question(drops);
    const answer = await ask({
      title,
      text,
      choices: [
        { id: "drop", label: go, primary: true },
        { id: "keep", label: "Cancel" },
      ],
    });
    if (answer !== "drop") throw "Nothing was changed.";
    return run(true);
  }
}

/** The effect as it is now, with what was changed. Ask again after an undo or any other edit. */
export const openEdit = (path: string) => call<Doc>("effect_edit_open", { path });
/** Every setting of what `at` leads to; with an empty path of the part, child or emitter itself. */
export const readSettings = (path: string, at: At) => call<Setting[]>("effect_edit_fields", { path, at });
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
export const revertEdit = (path: string) => asking((drop) => editCall<void>("effect_edit_revert", { path, drop }));

/** Every kind of part the game takes in a list of this effect. */
export const newParts = (path: string, list: string) => call<NewPart[]>("effect_edit_new_parts", { path, list });
/** The settings a part would have in a list of this effect. */
export const partFields = (path: string, list: string, part: PartData) => call<Setting[]>("effect_edit_part_fields", { path, list, part });
/** A part of the effect `path` as it is, to put into another one. */
export const partOf = (path: string, target: On) => call<PartData>("effect_edit_part", { path, target });

/** The changes that put new particles on these places, or with null on none. */
export const placeOps = (path: string, places: Places | null) => call<Op[]>("effect_edit_place_ops", { path, places });
/** The changes that put a first emitter into an effect without parts. */
export const firstOps = (path: string) => call<Op[]>("effect_edit_first_ops", { path });
/** The snapshots that are there. */
export const shapes = () => call<Shape[]>("effect_edit_shapes");
/** The plain textures that are there. */
export const plainTextures = () => call<PlainTexture[]>("effect_edit_plain_textures");

/** `path`: the copy. */
export type Made = { path: string; notes: string[] };
/** Copies the emitter at `place` below `root`, so that only this effect starts it. */
export const makeOwn = (root: string, place: number[]) => editCall<Made>("effect_edit_own", { root, place });
/** Duplicates an emitter that `path` starts, with a file of its own; the answer's `path` is empty where both must share one. */
export const duplicateEmitter = (path: string, target: On) => editCall<Made>("effect_edit_duplicate", { path, target });
/** What copying `from` below `path` brings and needs. `root`: the effect `path` plays in; `above`: what starts `from` now. */
export const planBorrow = (path: string, from: Taken, root: string) => call<CopyPlan>("effect_edit_borrow_plan", { path, from: from.path, root, above: above(from), ways: from.ways, piece: from.piece?.id });
/** Copies the emitter `from` with all below it into the mod, started by the emitter `path`. */
export const borrow = (path: string, from: Taken, points: PointFix[], atEnd: boolean, end: End | null) => editCall<Made>("effect_edit_borrow", { path, from: from.path, above: above(from), points, atEnd, end, piece: from.piece?.id });

/** Makes an effect of the mod that draws nothing yet. */
export const newEffect = (name: string) => editCall<Made>("effect_new", { name });
export const deleteEffect = (path: string) => asking((drop) => editCall<void>("effect_delete", { path, drop }), (drops) => ({ title: deleteTitle(path), text: deleteText(drops), go: "Delete" }));
/** The effects an ability plays, and how. */
export const readSlots = (ability: string) => call<Slot[]>("effect_slots", { ability });
/** How `from` does in the place of `to`, where code writes the points `sets`. */
export const checkPut = (from: string, to: string, sets: number[]) => call<StandIn>("effect_put_check", { from, to, sets });
/** Puts `from` in the place of the file `to`, for everything that plays that. */
export const putEffect = (from: string, to: string, end: End | null) => asking((drop) => editCall<Made>("effect_put", { from, to, end, drop }));
/** Lets only `ability` play `from` in these places of its data. */
export const putAlone = (from: string, ability: string, fields: string[], end: End | null) => editCall<Made>("effect_put_alone", { from, ability, fields, end });
/** Gives an ability the game's own effect back where its data names one. */
export const giveBack = (ability: string, field: string) => editCall<Made>("ability_effect_set", { ability, field });

/** Pieces: emitters kept on this computer, for any mod. */
export const listPieces = () => call<Piece[]>("piece_list");
export const savePiece = (path: string, name: string, picture: string | null) => call<Made>("piece_save", { path, name, picture });
export const deletePiece = (id: string) => call<void>("piece_delete", { id });
/** Makes the changes again on the file as the mod or the game has it now. */
export const replayEdit = (path: string) => asking((drop) => editCall<{ effect: Doc; lost: Lost[] }>("effect_edit_replay", { path, drop }));
