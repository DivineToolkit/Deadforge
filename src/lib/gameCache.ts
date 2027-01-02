// The game cache: pictures and ready-made models of the whole game on disk (see cache.rs).
import { call, showError } from "./call";
import type { CacheInfo, CacheMode } from "./commands.gen";
import { listen } from "./listen";
import { useSyncExternalStore } from "react";
import { drawModel } from "../components/modelThumb";
import { toast } from "./toast";
import type { Doing } from "./cacheText";

export type { CacheInfo, CacheMode };

/** The bytes each choice takes for the whole game, measured in December 2026. */
export const NEEDS: Record<"pictures" | "all", number> = { pictures: 0.21e9, all: 2.2e9 };
export const size = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.round(b / 1e6)} MB`);

let info: CacheInfo | null = null;
let worked = false;
const subs = new Set<() => void>();
const set = (i: CacheInfo) => {
  if (i.error && i.error !== info?.error) toast(/^The preload /.test(i.error) ? i.error : `Preloading the game stopped: ${i.error}`);
  // Only after it really made something, not at every start.
  if (i.running && i.done < i.total) worked = true;
  else if (!i.running && worked) {
    worked = false;
    if (!i.error && i.total > 0 && i.done >= i.total) toast("The game is preloaded. Everything opens right away now.");
  }
  info = i;
  subs.forEach((f) => f());
};

const subscribe = (f: () => void) => {
  subs.add(f);
  return () => subs.delete(f);
};
export const useCache = () => useSyncExternalStore(subscribe, () => info);

let doing: Doing = null;
let asked = 0;
export const useDoing = () => useSyncExternalStore(subscribe, () => doing);
const during = async (what: Doing, answer: Promise<void>) => {
  const say = (d: Doing) => {
    doing = d;
    subs.forEach((f) => f());
  };
  const mine = ++asked;
  say(what);
  try {
    await answer;
  } finally {
    // Something else may have been asked for meanwhile.
    if (mine === asked) say(null);
  }
};

let drawing = false;
/** Draw the models the backend hands out, until there are none left. */
async function draw() {
  if (drawing) return;
  drawing = true;
  const one = async () => {
    for (;;) {
      const b = await call("cache_model_next");
      if (b.byteLength < 4) return;
      const n = new DataView(b).getUint32(0, true);
      const path = new TextDecoder().decode(new Uint8Array(b, 4, n));
      const picture = await drawModel(b.slice(4 + n)).catch(() => "");
      await call("cache_model_put", { path, picture });
    }
  };
  try {
    await Promise.all([one(), one(), one(), one()]);
  } catch (e) {
    console.error(e);
  } finally {
    drawing = false;
  }
}

const later = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

/** Read how it stands, and go on with what is missing (after a game update, say), unless it was paused. */
export async function beginCache() {
  await listen<CacheInfo>("game-cache", (e) => {
    const first = e.payload.running && e.payload.total > 0;
    set(e.payload);
    if (first && e.payload.done < e.payload.total) void draw();
  });
  set(await call("cache_info"));
  // Not while the app is still starting.
  if (info?.mode && info.mode !== "off" && info.game) await during("checking", later(4000).then(() => (doing === "checking" ? run(call("cache_start", { mode: null, launch: true })) : undefined)));
}

const run = async (answer: Promise<CacheInfo>) => {
  try {
    set(await answer);
  } catch (e) {
    showError(e);
    const now = await call("cache_info").catch(() => null);
    if (now) set(now);
  }
};
export const startCache = (mode?: CacheMode) => run(call("cache_start", { mode: mode ?? null, launch: false }));
export const stopCache = () => during("pausing", run(call("cache_stop")));
/** What is made stays, and is still used. */
export const turnOffCache = () => during("turning off", startCache("off"));
export const deleteCache = () => during("deleting", run(call("cache_delete")));
export const moveCache = (folder: string | null) => during("moving", run(call("cache_folder", { folder })));
