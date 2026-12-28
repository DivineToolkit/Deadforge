// What the pack card and Home say about the changes waiting to go into the game, and about packs that are there already.
import type { Question } from "./ask";
import { grouped } from "./numbers.ts";

/** What `game_addons` answers. */
export type AddonsInfo = {
  dir: string | null;
  enabled: boolean;
  /** `mine`: a pack this app installed. `held`: Deadlock runs and may have it open. */
  paks: { name: string; bytes: number; mine?: boolean; held?: boolean }[];
  /** Pak -> the files kept of what stood there before, the first one first. */
  backups?: Record<string, Backup[]>;
  /** The paks whose file from before Deadforge is in no backup. */
  lost?: string[];
  /** Older packs of yours that are kept only for saved changes. */
  for_saves?: ForSaves;
  /** Saved changes of the open mod that were set aside, oldest first. */
  asides?: Aside[];
  /** The mod you have open, when it is one of `paks`. */
  opened: string | null;
  free: string | null;
  running: boolean;
  /** The file you have open. */
  vpk: string;
  /** That file is the game's own: only the changes are packed. */
  game: boolean;
} & EditCounts;

/** The changes waiting to be packed, by kind. */
export type EditCounts = {
  voice_edits: number;
  vfx_edits: number;
  tex_edits: number;
  anim_edits: number;
  clip_edits: number;
  camera_edits: number;
  model_edits: number;
  phys_edits: number;
  data_edits: number;
};

/**
 * `ours`: a pack this app installed, `at` that time; else `at` is when the file was written, and `from` says "before" when it was
 * there before Deadforge, "earlier" when nobody knows whose it is. `base`: your changes lie on it.
 */
export type Backup = { name: string; bytes: number; ours: boolean; from?: "before" | "earlier"; at: number; base?: boolean };

export const mb = (b: number) => (b < 1024 * 1024 ? Math.ceil(b / 1024) + " KB" : (b / 1024 / 1024).toFixed(1) + " MB");
const when = (ms: number) => new Date(ms).toLocaleString("en-GB", { day: "numeric", month: "long", year: "numeric", hour: "2-digit", minute: "2-digit" });

/** `edits` is missing when the save can't be read. */
export type Aside = { name: string; at: number; edits?: number };
export const asideLine = (a: Aside) => `${a.edits === undefined ? "changes that can't be read" : `${a.edits} change${a.edits === 1 ? "" : "s"}`}, saved ${when(a.at)}`;

const whose = (b: Backup) =>
  b.ours ? "your earlier pack" : b.from === "before" ? "the oldest copy from before Deadforge" : b.from === "earlier" ? "an earlier copy" : "another file";

/** Every backup as a choice, and what it is. */
export const backupChoices = (i: Pick<AddonsInfo, "backups">): (Backup & { pak: string; what: string })[] =>
  Object.entries(i.backups ?? {}).flatMap(([pak, list]) => list.map((b) => ({ ...b, pak, what: `${whose(b)}, ${when(b.at)}` })));

/** "3, 41.2 MB" */
export const backupsSize = (list: Backup[]) => `${list.length}, ${mb(list.reduce((n, b) => n + b.bytes, 0))}`;

export type ForSaves = { packs: number; bytes: number };
const packs = (n: number) => `${n} older pack${n === 1 ? "" : "s"} of yours`;
export const forSavesLine = (s: ForSaves) => `${packs(s.packs)}, ${mb(s.bytes)}, kept only for changes you saved.`;
/** What deleting them costs. */
export const freeQuestion = (s: ForSaves): Question => ({
  title: `Delete ${packs(s.packs)}?`,
  text: `This frees ${mb(s.bytes)}. Your saved changes stay, for every mod, and you can still restore them. But Undo and Revert can't go back to the pack they were made on any more: they go back to the file that is there then, and doing a change again adds to what is in it.`,
  choices: [
    { id: "yes", label: "Delete them" },
    { id: "cancel", label: "Cancel", primary: true },
  ],
});
/** What `backups_free` did. */
export const freedText = (r: { deleted: string[]; left?: string[] }) =>
  (r.deleted.length ? `Deleted ${r.deleted.join(", ")}.` : "Nothing was deleted.") + (r.left ? ` Could not delete ${r.left.join(", ")}.` : "");

/** What putting `b` back does to the changes you have made; "" when nothing. */
export function putBackMoves(i: AddonsInfo, b: Backup & { pak: string }): string {
  if (b.pak !== i.opened || b.base || !editTotal(i)) return "";
  return movedText(b.ours);
}
export const movedText = (ours?: boolean) =>
  " Your changes stay, but they lie on this file then: Undo and Revert go back to what is in it." + (ours ? " It has earlier changes of yours in it, so doing one of them again adds to it." : "");

/** The opened file is a pack this app installed: it has changes in it already. `emptied`: you saved without them since, so they are set aside. */
export type OwnPack = { at?: number; from?: string; has_saved: boolean; emptied?: boolean; base: boolean; parts?: boolean; newer: boolean };

/** What `test_in_game` answers. `put_back`: files that were not in your pack any more, because something had changed it. */
export type TestResult = { path: string; files: number; edited: number; bytes: number; left_out?: number; unplayed?: number; other_data?: boolean; backup: string | null; late?: string; left?: string; put_back?: string[]; dropped?: string[]; unrecorded?: string; launched: boolean; running?: boolean };

/** Effects of the mod's own that nothing starts: copies nothing needs any more, and new ones not put anywhere. */
export const leftOutText = (r: { left_out?: number }) => (r.left_out ? ` ${r.left_out === 1 ? "One effect of your mod" : `${r.left_out} effects of your mod`} that nothing starts ${r.left_out === 1 ? "was" : "were"} left out.` : "");

/** Effects under a new name that the game most likely never plays. */
export const unplayedText = (r: { unplayed?: number }) => (r.unplayed ? ` ${r.unplayed === 1 ? "One effect that most likely never plays was" : `${r.unplayed} effects that most likely never play were`} left out.` : "");

const OTHER_DATA =
  " The ability data in your mod is not the game's of today. If you did not change it yourself, it is from before a game update, and your mod brings the old values back: put your saved changes on the mod they were made on and pack that again, or start from a newer version of the mod.";

/** What a pack goes without, and what is old in it. */
export const packNotes = (r: { left_out?: number; unplayed?: number; other_data?: boolean }) => leftOutText(r) + unplayedText(r) + (r.other_data ? OTHER_DATA : "");

/** What `pack_unplayed` answers; null when the game plays all of them. `paths`: what a pack can go without. */
export type Unplayed = { paths: string[]; said: string } | null;
export const unplayedQuestion = (u: NonNullable<Unplayed>): Question => ({
  title: u.paths.length === 1 ? "One effect most likely never plays" : u.paths.length ? `${u.paths.length} effects most likely never play` : "Some effects most likely never play as named",
  text: `${u.said}\n\n${u.paths.length ? "You can pack without them: everything else of your mod goes into the pack." : "You can pack all the same."}`,
  choices: [
    { id: "cancel", label: "Cancel", primary: true },
    { id: "leave", label: u.paths.length ? "Pack without them" : "Pack anyway" },
  ],
});

/** The replaced file, when it could not be deleted. */
export const leftText = (r: { left?: string }) =>
  r.left ? ` The file that was there could not be deleted, most likely because another program has it open. It is ${r.left} now. You do not need it: delete it once it is free.` : "";

/** What the pack to `name` did. */
export function installedText(r: TestResult, name: string): string {
  const back = r.put_back ?? [];
  const more = back.length - 3;
  return (
    `Installed ${r.path} (${grouped(r.files)} file${r.files === 1 ? "" : "s"}, ${grouped(r.edited)} edited, ${mb(r.bytes)}).` +
    packNotes(r) +
    (r.backup ? ` The old file is kept as ${r.backup}.` : "") +
    (back.length ? ` ${name} was changed after Deadforge installed it. These files were not in it any more, and are again: ${back.slice(0, 3).join(", ")}${more > 0 ? ` and ${more} more` : ""}.` : "") +
    (r.late ? ` Another program wrote ${name} while Deadforge was packing. What it wrote is not in your pack: it is kept as ${r.late}.` : "") +
    leftText(r) +
    (r.dropped ? ` Deleted from your older packs: ${r.dropped.join(", ")}.` : "") +
    (r.unrecorded ? ` Deadforge could not note that this pack is yours, so it will be listed as another file (${r.unrecorded}).` : "")
  );
}

const AFTER_RESTART = "Deadlock is running: it will see this after you restart it.";

/** What a pack to `name` means while Deadlock runs; "" when it does not. */
export const runningText = (i: Pick<AddonsInfo, "running" | "paks">, name: string) =>
  !i.running
    ? ""
    : i.paks.some((p) => p.name === name && p.held)
      ? `Deadlock is running and may have ${name} open. To replace it, close Deadlock first. Or save as a new name: Deadlock will see that after you restart it.`
      : AFTER_RESTART;

/** What becomes of the pack now. `launch`: the game was to be started. */
export const startText = (r: Pick<TestResult, "launched" | "running">, launch: boolean) =>
  r.running ? ` ${AFTER_RESTART}` : !launch ? "" : r.launched ? " Starting Deadlock through Steam…" : " Could not start Steam: start Deadlock yourself.";

const ADDS = "Start from this file as it is: further changes add to what is in it.";

/** What to ask after a mod was opened; null = nothing. `restore` brings the saved changes back. */
export function savedQuestion(s: { unloaded_save?: boolean; other_mod?: boolean; own_pack?: OwnPack; dirty?: boolean }): Question | null {
  const q = questionOf(s);
  if (!s.dirty || !q?.choices.some((c) => c.id === "restore")) return q;
  const goes = s.own_pack?.emptied ? "The file from before them has none of the changes made since you opened the mod" : "Your saved changes take the place of the changes made since you opened the mod";
  const back = s.own_pack?.base ? "Undo brings those back, but they lie on that other file then, not on this pack." : "Undo brings those back.";
  return { ...q, text: `${q.text}\n\n${goes}, which are not saved. ${back}` };
}

function questionOf(s: { unloaded_save?: boolean; other_mod?: boolean; own_pack?: OwnPack }): Question | null {
  const own = s.own_pack;
  const on = own?.at ? ` on ${when(own.at)}` : "";
  // Without the time there is no note of this very file.
  const itIs = on ? `It is the pack Deadforge made${on}.` : "It is a pack with your changes in it, but Deadforge has no note of making exactly this file: another program may have changed it.";
  const start = { id: "start", label: "Start from this file as it is" };
  const notNow = { id: "later", label: "Not now" };
  if (own?.has_saved) {
    const text = [`${itIs}${own.newer ? " What you saved after that is not in it." : ""}`];
    if (own.base) text.push("Keep editing them: your changes go on the file as it was before them. Nothing is applied twice, and you can undo them.");
    else if (own.parts) text.push("The file from before them comes in several files. To keep editing your changes, choose Not now, put that file back (Backups, where you pack), then press Restore.");
    else text.push("There is no whole copy of the file from before your changes, so they can't be taken out of it again.");
    if (own.newer && !own.base && !own.parts) text.push("Restore them on this file: what you saved later comes back too. Undo goes back to what is in the file now.");
    text.push(`${ADDS} Your saved changes are set aside and stay on disk.`);
    const restore = own.base ? "Keep editing them" : own.newer && !own.parts ? "Restore them on this file" : null;
    const choices = restore ? [{ id: "restore", label: restore, primary: true }, start, notNow] : own.parts ? [{ ...notNow, primary: true }, start] : [{ ...start, primary: true }, notNow];
    return { title: "This file already contains your saved changes", text: text.join("\n\n"), choices };
  }
  if (own?.emptied) {
    const text = [`${itIs} After that you saved with no changes left, so the changes in it were set aside. You can bring them back under Backups, where you pack.`];
    if (own.base) text.push("Go on without them: you go on from the file as it was before your changes.");
    text.push(ADDS);
    const without = own.base ? [{ id: "restore", label: "Go on without them" }] : [];
    return { title: "This file already contains your changes", text: text.join("\n\n"), choices: [{ ...notNow, primary: true }, ...without, start] };
  }
  const from = own?.from ? ` from ${own.from}` : "";
  const later = [
    { id: "restore", label: "Restore", primary: true },
    notNow,
  ];
  if (own && s.unloaded_save) {
    const text = `You saved changes for the file that was here before. This one is the pack Deadforge made${on}${from}, and they were not made on it. ${own.base ? "That file is still in your backups: restored, they lie on it, and what this pack has besides is left out. Restore them?" : "Restore them anyway?"}`;
    return { title: "Restore your saved changes?", text, choices: later };
  }
  if (own) {
    const text = [`It is the pack Deadforge made${on}${from}.`, ADDS];
    if (own.from) text.push(`To go on with the changes you made, open ${own.from} instead.`);
    return { title: "This file already contains your changes", text: text.join("\n\n"), choices: [{ ...start, primary: true }, notNow] };
  }
  if (!s.unloaded_save) return null;
  const text = s.other_mod
    ? "You saved changes for a file of this name, but this is not that file: it is another mod, or it was updated. Restore them anyway?"
    : "You saved changes for this mod. Restore them?";
  return { title: "Restore your saved changes?", text, choices: later };
}

/** What to ask before a save over saved changes that were not restored. */
export const saveOverQuestion = (own?: OwnPack): Question => ({
  title: "You saved changes for this mod before",
  text: [
    `You did not restore them.${own?.has_saved ? " The file you have open has them in it already, and what you changed now adds to that." : ""}`,
    "Keep both: the earlier changes are set aside, and you can bring them back under Backups, where you pack.",
    "Replace them: only what you changed now is saved, and the earlier changes are deleted.",
  ].join("\n\n"),
  choices: [
    { id: "keep", label: "Keep both", primary: true },
    { id: "replace", label: "Replace them" },
    { id: "cancel", label: "Cancel" },
  ],
});

export type Choice = { vpk: string; name: string };

/** Where to pack to: your choice stays while the same mod is open, else the mod's own file or a free name. */
export function packChoice(cur: Choice | null, i: Pick<AddonsInfo, "vpk" | "opened" | "free" | "paks">): Choice {
  const there = !!cur && (i.paks.some((p) => p.name === cur.name) || cur.name === i.free);
  if (cur && cur.vpk === i.vpk && there) return cur;
  return { vpk: i.vpk, name: i.opened ?? i.free ?? "" };
}

const KINDS: [keyof EditCounts, string, string][] = [
  ["voice_edits", "voiceline", "voicelines"],
  ["vfx_edits", "effect", "effects"],
  ["tex_edits", "image or title", "images or titles"],
  ["anim_edits", "animation set", "animation sets"],
  ["clip_edits", "animation clip", "animation clips"],
  ["camera_edits", "camera fix", "camera fixes"],
  ["model_edits", "replaced model", "replaced models"],
  ["phys_edits", "physics change", "physics changes"],
  ["data_edits", "ability preview", "ability previews"],
];

export const editTotal = (i: EditCounts) => KINDS.reduce((n, [k]) => n + i[k], 0);

/** "2 voicelines, 1 effect" */
export const editList = (i: EditCounts) =>
  KINDS.filter(([k]) => i[k])
    .map(([k, one, many]) => `${i[k]} ${i[k] === 1 ? one : many}`)
    .join(", ");

/** Home's card of the changes, from the same answer the bar at the top counts. */
export function editsCard(open: boolean, s: { edits: number; counts?: EditCounts } | null, failed?: string | null): { edits: number; title: string; text: string } {
  if (open && failed) return { edits: 0, title: "Not counted", text: `Your changes could not be counted: ${failed}` };
  const edits = open ? (s?.edits ?? 0) : 0;
  const title = open && !s ? "Counting…" : `${edits} edit${edits === 1 ? "" : "s"}`;
  const text = !open ? "Open a mod to see your edits." : !s ? "" : !edits ? "Nothing changed yet." : s.counts ? editList(s.counts) : "";
  return { edits, title, text };
}

export function packLine(i: AddonsInfo): string {
  const n = editTotal(i);
  if (n) return `Your changes: ${editList(i)}.${i.game ? " Only these go into the pack, not the game's own files." : ""}`;
  return i.game ? "No changes yet. Change something first, then pack it." : "No new changes. Installs the mod as it is.";
}
