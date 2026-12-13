// Pictures of models, for the file grid and the game cache.
import { invoke } from "@tauri-apps/api/core";

let worker: Worker | null = null;
let last = 0;
const waiting = new Map<number, { ok: (url: string) => void; no: (e: Error) => void }>();

function start() {
  const w = new Worker(new URL("./modelThumb.worker.ts", import.meta.url), { type: "module" });
  w.onmessage = (e: MessageEvent<{ id: number; url?: string; error?: string }>) => {
    const p = waiting.get(e.data.id);
    waiting.delete(e.data.id);
    if (e.data.error) p?.no(new Error(e.data.error));
    else p?.ok(e.data.url ?? "");
  };
  w.onerror = (e) => {
    for (const p of waiting.values()) p.no(new Error(e.message || "the model drawer stopped"));
    waiting.clear();
    worker = null; // a new one next time
  };
  return w;
}

/** A picture (data URL, "" when there is nothing to see) of a `.glb`, which is used up. */
export function drawModel(glb: ArrayBuffer, shader = false): Promise<string> {
  return new Promise((ok, no) => {
    const id = ++last;
    waiting.set(id, { ok, no });
    (worker ??= start()).postMessage({ id, glb, shader }, [glb]);
    // A model that never finishes must not hold up the others.
    setTimeout(() => waiting.delete(id) && no(new Error("took too long")), 90_000);
  });
}

/** A picture of a model of the opened mod or the game: the kept one, else a new one. */
export async function modelThumb(path: string, shader: boolean): Promise<string> {
  const kept = shader ? null : await invoke<string | null>("model_thumb_kept", { path }).catch(() => null);
  return kept ?? drawModel(await invoke<ArrayBuffer>("model_thumb_glb", { path }), shader);
}
