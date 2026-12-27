// The game cache: pictures and ready-made models of the whole game on disk (see cache.rs).
import { call, showError, type Reply } from "./call";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { drawModel } from "../components/modelThumb";
import { toast } from "./toast";

export type CacheMode = "off" | "pictures" | "all";
export type CacheInfo = Omit<Reply<"cache_info">, "mode"> & { mode: CacheMode | null };

/** What each choice takes for the whole game, measured in December 2026. */
export const NEEDS: Record<"pictures" | "all", { bytes: number; minutes: string }> = {
  pictures: { bytes: 0.21e9, minutes: "15 minutes" },
  all: { bytes: 2.2e9, minutes: "20 minutes" },
};
export const size = (b: number) => (b >= 1e9 ? `${(b / 1e9).toFixed(1)} GB` : `${Math.round(b / 1e6)} MB`);

let info: CacheInfo | null = null;
let worked = false;
const subs = new Set<() => void>();
const set = (i: CacheInfo) => {
  if (i.error && i.error !== info?.error) toast(`Preloading the game stopped: ${i.error}`);
  // Only after it really made something, not at every start.
  if (i.running && i.done < i.total) worked = true;
  else if (!i.running && worked) {
    worked = false;
    if (!i.error && i.total > 0 && i.done >= i.total) toast("The game is preloaded. Everything opens right away now.");
  }
  info = i;
  subs.forEach((f) => f());
};

export const useCache = () =>
  useSyncExternalStore(
    (f) => {
      subs.add(f);
      return () => subs.delete(f);
    },
    () => info,
  );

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

const read = async () => (await call("cache_info")) as CacheInfo;

/** Read how it stands, and go on with what is missing (after a game update, say). */
export async function beginCache() {
  await listen<CacheInfo>("game-cache", (e) => {
    const first = e.payload.running && e.payload.total > 0;
    set(e.payload);
    if (first && e.payload.done < e.payload.total) void draw();
  });
  set(await read());
  // Not while the app is still starting.
  if (info?.mode && info.mode !== "off" && info.game) setTimeout(() => void startCache(), 4000);
}

const run = async (answer: Promise<Reply<"cache_info">>) => {
  try {
    set((await answer) as CacheInfo);
  } catch (e) {
    showError(e);
    set(await read());
  }
};
export const startCache = (mode?: CacheMode) => run(call("cache_start", { mode: mode ?? null }));
export const stopCache = () => run(call("cache_stop"));
export const deleteCache = () => run(call("cache_delete"));
export const moveCache = (folder: string | null) => run(call("cache_folder", { folder }));
