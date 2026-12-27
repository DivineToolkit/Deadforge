// The Effects page's calls to the backend (`src-tauri/src/effect.rs`).
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { EffectInfo, JointInfo, Vec3 } from "./info";
import { readFrames, readModel, readMotion, readTexture } from "./packet";
import type { Ability, EffectIndex, Node } from "./tree";
import type { Use } from "./uses";

export const listEffects = () => invoke<{ mod_files: string[]; game_files: string[] }>("effect_list");
/** What every effect is made of. The first call reads the whole game: some seconds. */
export const indexEffects = () => invoke<EffectIndex>("effect_index");
/** Calls `tell` with how many files it has read, and of how many. Answers how to stop that. */
export const indexReads = (tell: (read: [number, number]) => void) => listen<[number, number]>("effect-index", (e) => tell(e.payload));
/** Each file the edits hold, with a number of what is in it. */
export const editedFiles = () => invoke<Record<string, number>>("effect_edited_files");
export const listAbilities = () => invoke<Ability[]>("effect_abilities");
/** With every way the game's code plays the effect, or why that is not known. */
export const readTree = (path: string) => invoke<Node & { uses: Use[]; uses_fault: string | null }>("effect_tree", { path });
/** `inexact` plays with stand-in random numbers when the game's are not found; `by`: as this use of it; `hero`: on this
 *  one, "" for nobody, null for the one whose ability that is. */
export const openEffect = (path: string, inexact: boolean, by: Use | null, hero: string | null) => invoke<EffectInfo>("effect_open", { path, inexact, by, hero });
/** The effect with everything it starts. `part`: only the system at that place is shown, with what it starts. */
export const openTogether = (path: string, inexact: boolean, by: Use | null, hero: string | null, part: number[] = []) => invoke<JointInfo>("effect_open_together", { path, inexact, by, hero, part });
/** A model of the open mod or the game, with small textures. */
export const fetchModel = (path: string) => invoke<ArrayBuffer>("model_thumb_glb", { path });
/** Beside the effect that plays, for a small picture; it lasts until the next one. */
export const openStill = (path: string) => invoke<EffectInfo>("effect_open_still", { path });
export const closeEffect = (session: number) => invoke<void>("effect_close", { session });
export const fetchFrames = async (session: number, from: number, count: number) => readFrames(await invoke<ArrayBuffer>("effect_frames", { session, from, count }));
/** `most`: no side longer than this. */
export const fetchTexture = async (session: number, index: number, most?: number) => readTexture(await invoke<ArrayBuffer>("effect_texture", { session, index, most }));
/** A model that particles are drawn as. */
export const fetchParts = async (session: number, model: number) => readModel(await invoke<ArrayBuffer>("effect_model", { session, model }));
/** How the hero stands, over and over. */
export const fetchMotion = async (session: number) => readMotion(await invoke<ArrayBuffer>("effect_hero", { session }));

/** A part to play without: the system, the member of the file with its list, and its position there. */
export type Off = { system: number; list: string; index: number };
export type Placed = { point: number; at: Vec3 };
export type Change = { rate?: number; cast?: number; seeded: boolean; points?: Placed[]; off?: Off[]; shown?: number };
/** `tick`: the frame it goes on from. `caught_up`: false when the moment shown costs too much, so that it starts over. */
export type Changed = { generation: number; tick: number; caught_up: boolean };
/** Plays the effect with other settings from now on. `seeded` says how `cast` is meant, `shown` the seconds to go on from. */
export const changeEffect = (session: number, change: Change) => invoke<Changed>("effect_change", { session, change });
/** `full`: what lives plays out and the ending begins. `gone`: all of it vanishes. */
export type Ending = "full" | "gone";
/** Tells the effect to end at frame `at`, or not at all; returns the number its frames carry from now on. */
export const stopEffect = (session: number, at: number | null, how: Ending) => invoke<number>("effect_stop", { session, at, how });
