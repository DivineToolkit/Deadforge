// The Effects page's calls to the backend (`src-tauri/src/effect.rs`).
import { invoke } from "@tauri-apps/api/core";
import type { EffectInfo } from "./info";
import { readFrames, readTexture } from "./packet";

export const listEffects = () => invoke<{ mod_files: string[]; game_files: string[] }>("effect_list");
/** `inexact` plays with stand-in random numbers when the game's are not found. */
export const openEffect = (path: string, inexact: boolean) => invoke<EffectInfo>("effect_open", { path, inexact });
export const closeEffect = (session: number) => invoke<void>("effect_close", { session });
export const fetchFrames = async (session: number, from: number, count: number) => readFrames(await invoke<ArrayBuffer>("effect_frames", { session, from, count }));
export const fetchTexture = async (session: number, index: number) => readTexture(await invoke<ArrayBuffer>("effect_texture", { session, index }));
/** Starts the effect over; returns the number its frames carry from now on. `seeded` says how `cast` is meant. */
export const changeEffect = (session: number, change: { rate?: number; cast?: number; seeded: boolean }) => invoke<number>("effect_change", { session, ...change });
