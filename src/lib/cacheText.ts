// What the card and the sidebar say about preloading the game.
import type { CacheInfo } from "./commands.gen";

/** What was asked for and is not over yet. */
export type Doing = "pausing" | "deleting" | null;

export const percent = (i: CacheInfo) => (i.total ? Math.min(100, Math.floor((i.done / i.total) * 100)) : 0);
export const isOn = (i: CacheInfo) => i.mode === "all" || i.mode === "pictures";
/** Some of it is still to be made. */
export const isLeft = (i: CacheInfo) => i.total > 0 && i.done < i.total;

/** "about 25 to 35 minutes left"; empty when it is not known. */
export function timeLeft(i: CacheInfo): string {
  if (!i.running || !i.minutes) return "";
  const [least, most] = i.minutes;
  if (most <= 1) return "about a minute left";
  const low = Math.max(1, least);
  return `about ${low < most ? `${low} to ${most}` : most} minutes left`;
}

export function cardTitle(i: CacheInfo, doing: Doing): string {
  if (doing === "deleting") return "Deleting the preloaded files…";
  if (doing === "pausing") return "Pausing…";
  if (i.running) return `Preloading the game: ${percent(i)}%`;
  if (i.error) return "Stopped";
  if (isLeft(i)) return "Paused";
  return i.mode === "all" ? "Everything is preloaded" : "Pictures are preloaded";
}

/** The line in the sidebar; null when there is nothing to tell. `percent` is missing while files are deleted. */
export function sidebarLine(i: CacheInfo | null, doing: Doing): { label: string; percent?: number; title: string } | null {
  if (doing === "deleting") return { label: "Deleting preload…", title: "Deleting the preloaded files. Click for settings." };
  if (!i || !isOn(i) || !isLeft(i)) return null;
  const label = i.running ? "Preloading game" : i.error ? "Preload stopped" : "Preload paused";
  const next = i.running ? "Click for settings." : "Click to continue it in Settings.";
  const time = doing ? "" : timeLeft(i);
  return { label, percent: percent(i), title: `${label}: ${i.done.toLocaleString()} of ${i.total.toLocaleString()} done${time && `, ${time}`}. ${next}` };
}
