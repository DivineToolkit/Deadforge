// What happens to the picture when the effect that plays is changed.
import type { Changed } from "./api";
import type { Probe } from "./info";
import type { Frame } from "./packet";
import type { Player } from "./player";

/** What was showing: seconds into the effect, frames a second, and whether it ran. */
export type Moment = { shown: number; rate: number; playing: boolean };
export const momentOf = (p: Player): Moment => ({ shown: p.shown, rate: p.rate, playing: p.playing });

/** Goes on with the changed effect where it was; false when that is too far on, so that it starts over. */
export async function follow(p: Player, rate: number | undefined, send: (shown: number) => Promise<Changed>, live: () => boolean): Promise<boolean> {
  const to = await send(p.shown);
  if (!live()) return true;
  if (rate) p.rate = rate;
  p.again(to);
  return to.caught_up;
}

type Stage = { load: () => void; show: (f: Frame | null) => void; aim: (probe: Probe | null) => void };

/** Puts an effect on the stage. After an edit (`was`) the view stays, and so does the old picture until the first new
 *  frame is there. False when it starts over because `was` is too far on. */
export async function enter(s: Stage, p: Player, probe: Probe | null, was: Moment | null, send: (was: Moment) => Promise<Changed>, frame: () => Promise<unknown>, live: () => boolean): Promise<boolean> {
  if (!was) {
    s.load();
    s.aim(probe);
    return true;
  }
  p.rate = was.rate;
  const to = await send(was);
  p.again(to);
  if (to.caught_up) p.playing = was.playing;
  await p.first(frame);
  if (!live()) return true;
  s.load();
  s.show(p.frame);
  return to.caught_up;
}
