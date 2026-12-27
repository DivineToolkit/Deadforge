// Which moments a small moving picture shows.
import type { Probe } from "./info";

/** Frames the simulation makes a second. */
const RATE = 60;
const PICTURES = 24;
/** Longest part of an effect a small picture shows. */
const LONGEST = 2.4;
const SHORTEST = 0.4;

/** From its start to its end; of a longer one the part round its best moment. */
export function clipTicks({ ends, best }: Pick<Probe, "ends" | "best">): { ticks: number[]; seconds: number } {
  const seconds = Math.min(Math.max(ends ?? LONGEST, SHORTEST), LONGEST);
  const whole = seconds * RATE;
  const last = ends == null ? Infinity : Math.max(ends * RATE, whole);
  const from = best <= whole ? 0 : Math.min(best - whole / 2, last - whole);
  const count = Math.min(PICTURES, Math.floor(whole));
  return { ticks: Array.from({ length: count }, (_, i) => Math.round(from + (i * whole) / count)), seconds };
}
