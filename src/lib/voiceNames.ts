// Matching sounds to voicelines by name, as when lines were saved as MP3, changed, and brought back.
import type { VoiceLine } from "../types.ts";

/** `vo/haze/Haze_ally_01.vsnd_c` and `C:\\x\\haze_ally_01 (2).mp3` are both "haze_ally_01". */
export const bare = (path: string) =>
  (path.split(/[\\/]/).pop() ?? path)
    .replace(/\.[a-z0-9_]{1,6}$/i, "")
    .replace(/ \(\d+\)$/, "")
    .trim()
    .toLowerCase();

/** The takes that have a sound of their name, or of their line's when it has one take; `left` are the sounds without one. */
export function byName(paths: string[], rows: Pick<VoiceLine, "label" | "clips">[]) {
  const at = new Map<string, string>();
  const put = (name: string, clip: string) => name && !at.has(name) && at.set(name, clip);
  for (const r of rows) for (const c of r.clips) put(bare(c), c);
  for (const r of rows) if (r.clips.length === 1) put(r.label.trim().toLowerCase(), r.clips[0]);
  const found: { clip: string; path: string }[] = [];
  const left: string[] = [];
  const used = new Set<string>();
  for (const path of paths) {
    const clip = at.get(bare(path));
    if (clip && !used.has(clip)) (used.add(clip), found.push({ clip, path }));
    else left.push(path);
  }
  return { found, left };
}
