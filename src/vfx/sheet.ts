import type { SheetSequence } from "../types";

export type Frame = SheetSequence["frames"][number];
/** How a layer plays its sheet. `animRate` counts passes a second, or the file's own time with `animFps`. */
export type SheetPlay = { animRate: number; animFps: boolean; animFitLife: boolean };

/** The frame a particle shows now, or null when the texture has none. An unknown sequence number is the first. */
export function frameAt(sheet: SheetSequence[] | null, seq: number, play: SheetPlay, look: { age: number; age01: number }): Frame | null {
  const s = sheet?.[seq] ?? sheet?.[0];
  if (!s?.frames.length) return null;
  const speed = play.animRate * (play.animFps && s.total_time > 0 ? 1 / s.total_time : 1);
  const phase = Math.max(0, (play.animFitLife ? look.age01 : look.age) * speed);
  const at = s.clamp ? Math.min(1, phase) : phase % 1;
  let i = s.starts.length - 1;
  while (i > 0 && !(s.starts[i] <= at)) i--;
  return s.frames[i];
}
