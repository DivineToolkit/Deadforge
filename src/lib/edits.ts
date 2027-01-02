// Edits, undo and save.
//
// Pages reach this `invoke` through `editCall` (lib/editCall.ts). Commands that change the mod's
// edits first ask the backend to remember the edits as they are (one undo step), and tell the
// rest of the app that something changed. Packing is checked here too.
import type { InvokeArgs, InvokeOptions } from "@tauri-apps/api/core";
import { call as coreInvoke } from "./call.ts";
import { useEffect, useRef, useState } from "react";
import { ask } from "./ask";
import { toast } from "./toast";
import { decideLeave, type Leave } from "./leave";
import { afterPending, hasPending, onPending, setPending } from "./pending";
import { LEFT, asOneStep, askNow, editsRunning, forgetSteps, leftBehind, noteEdit, onMod, openingMod, redoStep, settled, stepsOver, undoStep } from "./undo";
import { savedQuestion, saveOverQuestion, unplayedQuestion, type EditCounts, type OwnPack } from "./pack";

export { askNow };

const EDIT_LABELS: Record<string, string> = {
  voice_replace: "replace voiceline",
  voice_revert: "restore voicelines",
  voice_mute_clips: "delete voicelines",
  voice_mute_matching: "delete voicelines",
  voice_revert_matching: "restore voicelines",
  voice_replace_spread: "replace voicelines",
  vfx_apply: "recolor",
  vfx_revert: "undo recolor",
  vfx_hide: "hide effect",
  vfx_heat: "recolor",
  effect_edit_apply: "change effect",
  effect_edit_revert: "undo effect changes",
  effect_edit_own: "make an emitter this effect's own",
  effect_edit_duplicate: "duplicate an emitter",
  effect_edit_borrow: "add an emitter",
  effect_edit_replay: "bring changes to the new version",
  effect_new: "new effect",
  effect_delete: "delete an effect",
  effect_put: "put an effect in the place of another",
  effect_put_alone: "put an effect in an ability",
  ability_effect_own: "give an ability its own effect",
  ability_effect_set: "change an ability's effect",
  texture_alpha: "add transparency",
  texture_image: "replace image",
  texture_revert: "undo texture",
  hero_title_set: "change title",
  hero_name_set: "rename hero",
  anim_swap: "swap animation",
  anim_revert: "undo animations",
  anim_soften: "soften neck",
  anim_loop: "change looping",
  model_replace: "replace model",
  model_revert: "undo model",
  phys_apply: "tune physics",
  phys_revert: "undo physics",
};

export type EditState = { edits: number; /** By kind; missing with none. */ counts?: EditCounts; dirty: boolean; undo: string | null; redo?: string | null; saved: boolean; unloaded_save?: boolean; other_mod?: boolean; own_pack?: OwnPack; start_here?: boolean; set_aside?: string };

/** The app's edits changed (an edit, undo, save, restore). `external` = not by the page itself. */
export function notifyEdits(external = false) {
  window.dispatchEvent(new CustomEvent("df-edits", { detail: { external } }));
}

/** Another VPK was opened. */
export const notifyMod = () => void window.dispatchEvent(new Event("df-mod"));

export async function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  const label = EDIT_LABELS[cmd];
  if (cmd === "backup_restore") await finished("Put it back");
  const pack = cmd === "pack_vpk" || cmd === "test_in_game";
  if (pack || cmd === "aside_bring_back") {
    // Only a change that a save left out can be left out here too.
    await allSaved();
    await finished(pack ? "Pack" : "Bring them back");
    await allSaved();
  }
  if (pack || cmd === "export_dmm") {
    const more = args as { onlyEdits?: boolean };
    const never = await coreInvoke("pack_unplayed", { onlyEdits: !!more.onlyEdits });
    if (never) {
      if ((await ask(unplayedQuestion(never))) !== "leave") throw "Nothing was packed.";
      args = { ...more, leaveUnplayed: true };
    }
  }
  if (cmd === "open_vpk") {
    const r = await openingMod(() => coreInvoke<T>(cmd, args, options));
    forgetSteps();
    return r;
  }
  if (!label) return coreInvoke<T>(cmd, args, options);
  return edit(label, async (call) => {
    const r = await call<T>(cmd, args, options);
    if (cmd === "model_replace" || cmd === "model_revert") {
      const a = args as { target?: string; targets?: string[] | null };
      window.dispatchEvent(new CustomEvent("df-models", { detail: a.target ? [a.target] : (a.targets ?? null) }));
    }
    return r;
  });
}

async function allSaved() {
  await stepsOver();
  const s = await coreInvoke("edit_state").catch(() => null);
  if (s?.dirty || hasPending()) throw "Save your changes first (the Save button at the top, or Ctrl+S).";
}

/** Before a place is asked for: offers to save what is not saved. False = the creator does not go on. */
export async function savedFirst(): Promise<boolean> {
  const s = await coreInvoke("edit_state").catch(() => null);
  if (!s?.dirty && !hasPending() && !editsRunning()) return true;
  const answer = await ask({
    title: "Save your changes first?",
    text: "A VPK is made from what is saved.",
    choices: [
      { id: "save", label: "Save and go on", primary: true },
      { id: "cancel", label: "Cancel" },
    ],
  });
  if (answer !== "save") return false;
  await saveEdits();
  return true;
}

/** One undo step on the mod that is open now; dropped, with a note, once another one is open. */
function edit<T>(label: string, run: (call: typeof coreInvoke) => Promise<T>, /** It is a change whatever its commands are called. */ sure = false): Promise<T> {
  const still = onMod();
  return asOneStep(async () => {
    let done = false;
    try {
      await stepsOver();
      await still();
      await coreInvoke("undo_checkpoint", { label }).catch(() => {});
      const all = await run((async (cmd: string, args?: InvokeArgs, options?: InvokeOptions) => {
        await still();
        const r = await coreInvoke(cmd, args, options);
        // One that found nothing to change is no step.
        if (cmd in EDIT_LABELS && (r as { changed?: unknown } | null)?.changed !== false) done = true;
        return r;
      }) as typeof coreInvoke);
      if (sure) done = true;
      return all;
    } catch (e) {
      if (e !== LEFT) throw e;
      toast(leftBehind(label));
      throw leftBehind(label);
    } finally {
      // The steps of a mod that was left are gone already.
      const here = await still().then(
        () => true,
        () => false,
      );
      if (here && done) {
        noteEdit();
        notifyEdits();
      } else if (here) await coreInvoke("undo_discard").catch(() => {});
    }
  }, label);
}

/** Waits for the changes being made; one that takes very long can be left out. `then` names what comes next. */
async function finished(then: string, lost = "It stays unsaved until you save again."): Promise<boolean> {
  let said = false;
  await stepsOver();
  const over = await settled({
    say: (what) => {
      said = true;
      toast(`Waiting for "${what}" to finish…`);
    },
    ask: async (what, done) => {
      const answer = await ask(
        {
          title: `"${what}" is not finished`,
          text: `Deadforge is still working on it. You can wait, or go on without it. ${lost}`,
          choices: [
            { id: "wait", label: "Keep waiting", primary: true },
            { id: "without", label: `${then} without it` },
            { id: "cancel", label: "Cancel" },
          ],
        },
        done,
      );
      if (answer === "cancel") throw `Stopped: "${what}" is still being made.`;
      return answer === "without";
    },
  });
  // The other message would stay for a minute.
  if (said) toast(over ? "The change is finished." : "Going on without the change that is not finished.");
  return over;
}

const backend = (cmd: "undo" | "redo") => async () => {
  const r = await coreInvoke(cmd);
  if (r) notifyEdits(true);
  return r;
};
const history = { undo: backend("undo"), redo: backend("redo") };
/** Take back the last change, on any page. Returns what it was. */
export const undoLast = () => undoStep(history);
export const redoLast = () => redoStep(history);

// Closing the window asks about them too.
const tellPending = () => void coreInvoke("page_pending", { on: hasPending() }).catch(() => {});
tellPending();
onPending(tellPending);

/** While `on`, the page has changes that `apply` puts into the mod; `apply` throws when it can't. */
export function usePending(on: boolean, apply: () => Promise<unknown>) {
  const now = useRef(apply);
  now.current = apply;
  const me = useRef({}).current;
  useEffect(() => {
    if (!on) return;
    setPending(me, () => now.current());
    return () => setPending(me, null);
  }, [on, me]);
}

/** Saves the mod's changes, with those a page has not put in yet and those being made. */
export async function saveEdits(lost?: string): Promise<EditState> {
  await finished("Save", lost);
  return afterPending(saveNow, async (apply) => {
    const put = asOneStep(apply, "");
    put.catch(() => {});
    if (await finished("Save", lost)) await put;
  });
}

async function saveNow(): Promise<EditState> {
  const now = await coreInvoke("edit_state");
  let replace = false;
  if (now.unloaded_save && !now.start_here) {
    const answer = await ask(saveOverQuestion(now.own_pack));
    if (answer === "keep") await coreInvoke("edits_start_here");
    else if (answer !== "replace") throw "Not saved. The changes you saved before are still there.";
    replace = answer === "replace";
  }
  const r = await coreInvoke("edits_save", { replace });
  notifyEdits();
  if (r.set_aside) toast("Saved. The changes you saved before are set aside: bring them back under Backups, where you pack.");
  return r;
}

/** Before the opened mod is closed: asks what to do with changes that are not saved. */
export function leaveMod(why: "open" | "close"): Promise<Leave> {
  return decideLeave({
    unsaved: async () => hasPending() || editsRunning() || (await stepsOver(), (await coreInvoke("edit_state")).dirty),
    ask: () =>
      ask({
        title: "Save your changes first?",
        text: `You have changes that are not saved. ${why === "open" ? "Opening another mod" : "Closing Deadforge"} without saving loses them.`,
        choices: [
          { id: "save", label: "Save", primary: true },
          { id: "discard", label: "Discard changes" },
          { id: "cancel", label: "Cancel" },
        ],
      }),
    save: () => saveEdits(why === "open" ? "It is lost when the other mod opens." : "It is lost when Deadforge closes."),
  });
}

/** After a mod was opened: offers the changes saved for it before, and says when the file has them already. Without an answer nothing happens. */
export async function offerSaved(): Promise<void> {
  const now = await coreInvoke("edit_state");
  const q = savedQuestion(now);
  if (!q) return;
  const answer = await ask(q);
  if (answer === "restore") {
    await restoreEdits();
    toast(now.own_pack?.emptied ? "You go on from the file as it was before your changes." : "Saved changes restored");
  } else if (answer === "start") {
    if (now.own_pack?.has_saved) await coreInvoke("edits_start_here");
    toast("You start from this file as it is. Further changes add to what is in it.");
  }
}

/** The Restore button: asks first when the file has the saved changes in it already, or there are newer ones that are not saved. */
export async function restoreSaved(): Promise<void> {
  const now = await coreInvoke("edit_state");
  if (now.own_pack || now.dirty) return offerSaved();
  await restoreEdits();
  toast("Saved changes restored");
}

/** Makes a save that was set aside the one of the open mod again, and loads it. */
export async function bringBack(name: string): Promise<void> {
  await invoke("aside_bring_back", { name });
  notifyEdits();
  await restoreEdits();
}

export async function restoreEdits(): Promise<EditState> {
  const r = await asOneStep(() => stepsOver().then(() => coreInvoke("edits_load")), "restore saved changes");
  noteEdit();
  notifyEdits(true);
  if (r.notes?.length) {
    const shown = r.notes.slice(0, 8);
    const more = r.notes.length - shown.length;
    await ask({
      title: "Your changes are back, but some need a look",
      text: [...shown, ...(more ? [`And ${more} more.`] : [])].join("\n"),
      choices: [{ id: "ok", label: "OK", primary: true }],
    });
  }
  return r;
}

/** Run `f` when an undo or a restore changed the edits behind the page's back. */
export function useExternalEdits(f: () => void) {
  useEffect(() => {
    const h = (e: Event) => {
      if ((e as CustomEvent).detail?.external) f();
    };
    window.addEventListener("df-edits", h);
    return () => window.removeEventListener("df-edits", h);
  });
}

/** Run `f` when models were swapped or put back; `null` = all of them. */
export function useModelSwaps(f: (targets: string[] | null) => void) {
  useEffect(() => {
    const h = (e: Event) => f((e as CustomEvent).detail);
    window.addEventListener("df-models", h);
    return () => window.removeEventListener("df-models", h);
  });
}

/** Edit count, unsaved flag and undo label, kept current. `epoch` = the opened VPK changed. */
export function useEditState(epoch = 0): EditState | null {
  return useEditAnswer(epoch).state;
}

/** The same, with why there is no answer. */
export function useEditAnswer(epoch = 0): { state: EditState | null; failed: string | null } {
  const [s, setS] = useState<EditState | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    let asked = 0;
    const load = () => {
      // An answer overtaken by a newer question is old.
      const n = ++asked;
      const now = () => live && n === asked;
      return coreInvoke("edit_state")
        .then((x) => now() && (setS(x), setFailed(null)))
        .catch((e) => now() && (setS(null), setFailed(String(e))));
    };
    void load();
    window.addEventListener("df-edits", load);
    return () => {
      live = false;
      window.removeEventListener("df-edits", load);
    };
  }, [epoch]);
  const [pending, setPendingNow] = useState(hasPending);
  useEffect(() => onPending(() => setPendingNow(hasPending())), []);
  return { state: s && pending ? { ...s, dirty: true } : s, failed };
}

/** Several edits that count as one step for Ctrl+Z. */
export const invokeGroup = (label: string, run: (call: typeof coreInvoke) => Promise<void>): Promise<void> => edit(label, run);
/** One command as a step for Ctrl+Z that is an edit only the way it is asked here. */
export const invokeAsEdit: <T>(label: string, run: (call: typeof coreInvoke) => Promise<T>) => Promise<T> = (label, run) => edit(label, run, true);
