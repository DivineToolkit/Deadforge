// What happens to the picture when the effect that plays is changed.
import type { Changed } from "./api";
import type { Probe } from "./info";
import type { Frame } from "./packet";
import type { Player } from "./player";

/** What was showing: seconds into the effect, frames a second, and whether it ran. `empty`: nothing was drawn since it was opened. */
export type Moment = { shown: number; rate: number; playing: boolean; empty: boolean };
/** `was`: the moment before the last edit. An effect that drew before has a view somebody may have chosen. One that has ended plays anew. */
export const momentOf = (p: Player, probe: Probe | null, was?: Pick<Moment, "empty"> | null): Moment => ({ shown: p.ended ? 0 : p.shown, rate: p.rate, playing: p.playing || p.ended, empty: (was?.empty ?? true) && !probe?.most_drawn });

/** Goes on with the changed effect where it was, or from the start if it had ended; false when that is too far on, so that it starts over. */
export async function follow(p: Player, rate: number | undefined, send: (shown: number) => Promise<Changed>, live: () => boolean): Promise<boolean> {
  const to = await send(p.ended ? 0 : p.shown);
  if (!live()) return true;
  if (p.ended) p.playing = true;
  if (rate) p.rate = rate;
  p.again(to);
  return to.caught_up;
}

type Stage = { load: () => void; show: (f: Frame | null) => void; aim: (probe: Probe | null) => void };

/** Puts an effect on the stage. After an edit (`was`) the view stays, and so does the old picture until the first new
 *  frame is there. After one that drew nothing the view is set anew. False when it starts over because `was` is too far on. */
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
  if (was.empty && probe?.most_drawn) s.aim(probe);
  s.show(p.frame);
  return to.caught_up;
}
