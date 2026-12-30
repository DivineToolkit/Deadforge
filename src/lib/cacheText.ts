// What the card and the sidebar say about preloading the game.
import type { CacheInfo, Rate } from "./commands.gen";
import { grouped } from "./numbers.ts";

/** What was asked for and is not over yet. */
export type Doing = "checking" | "pausing" | "turning off" | "moving" | "deleting" | null;

export const percent = (i: CacheInfo) => (i.total ? Math.min(100, Math.floor((i.done / i.total) * 100)) : 0);
export const isOn = (i: CacheInfo) => i.mode === "all" || i.mode === "pictures";
/** Some of it is still to be made. */
export const isLeft = (i: CacheInfo) => i.total > 0 && i.done < i.total;
/** Nobody has looked yet what is there. */
const isUncounted = (i: CacheInfo) => !i.running && i.total === 0;
/** What is there is being looked at: before a filling starts, or as its first step. */
export const isChecking = (i: CacheInfo, doing: Doing) => (i.running ? i.total === 0 : isUncounted(i) && !i.error && doing === "checking");
/** Whether there is a Continue: not only when nothing is known to be left. */
export const canContinue = (i: CacheInfo, doing: Doing) => !i.running && !isChecking(i, doing) && (isLeft(i) || isUncounted(i) || !!i.error);

/** Less than half a megabyte would read as "Frees 0 MB". */
export const canDelete = (i: CacheInfo, doing: Doing) => i.bytes >= 5e5 || doing === "deleting";

/** Asked before the folder is changed, as that deletes what is there; null when nothing is lost. */
export const moveQuestion = (i: CacheInfo, size: (bytes: number) => string) =>
  canDelete(i, null)
    ? {
        title: "Keep the preloaded files in another folder?",
        text: `The ${size(i.bytes)} in the folder used now are deleted, not moved. Deadforge makes them again in the new folder once you ${isOn(i) ? "press Continue" : "preload the game again"}.`,
        choices: [
          { id: "yes", label: "Choose a folder…", primary: true },
          { id: "cancel", label: "Cancel" },
        ],
      }
    : null;

const hours = (n: number) => (n === 1 ? "an hour" : `${n} hours`);
/** Never more than it is. */
const span = (minutes: number) => (minutes >= 60 ? hours(Math.floor(minutes / 60)) : minutes === 1 ? "a minute" : `${minutes} minutes`);

/** "about 25 to 35 minutes left", of a range in minutes. */
export function rangeLeft({ least, most }: { least: number; most: number }): string {
  // Too far apart to name both ends.
  if (least > 0 && most > 3 * Math.max(least, 2)) return `more than ${span(least)} left at this speed`;
  if (most <= 1) return "about a minute left";
  if (least === 0) return `less than ${most >= 60 ? hours(Math.ceil(most / 60)) : `${most} minutes`} left`;
  if (least >= 120) {
    const [a, b] = [Math.floor(least / 60), Math.ceil(most / 60)];
    return `about ${a < b ? `${a} to ${b}` : b} hours left`;
  }
  if (most >= 120) return `about ${span(least)} to ${Math.ceil(most / 60)} hours left`;
  return `about ${least < most ? `${least} to ${most}` : most} minutes left`;
}

/** "about 25 minutes left"; empty when it is not known. */
export function timeLeft(i: CacheInfo): string {
  if (!i.running || !i.time) return "";
  const { minutes, more } = i.time;
  return more ? `more than ${span(minutes)} left at this speed` : rangeLeft({ least: minutes, most: minutes });
}

/** "2,850 models left to draw, 258 a minute.", or "3 in the last 9 minutes" when it is slow. */
function rateText({ n, minutes, of, left }: Rate): string {
  const what = of === "pictures" ? "picture" : "model";
  const how = of === "drawings" ? "draw" : "prepare";
  const last = `in the last ${minutes === 1 ? "minute" : `${minutes} minutes`}`;
  const speed = n === 0 ? `none done ${last}` : minutes === 1 ? `${grouped(n)} a minute` : `${grouped(n)} ${last}`;
  return `${grouped(left)} ${what}${left === 1 ? "" : "s"} left to ${how}, ${speed}.`;
}

const unknownTime = (i: CacheInfo) => ((i.a_minute?.minutes ?? 1) > 1 ? "too slow to tell how long it takes" : "working out how long it takes");

/** What the card says of the time for as long as it runs. */
export function speedText(i: CacheInfo): string {
  if (!i.running || i.total === 0) return "";
  const left = timeLeft(i) || unknownTime(i);
  const rate = i.a_minute ? rateText(i.a_minute) : "";
  const busy = i.busy ? "Other programs are using most of the processor, so it is slower." : "";
  return [`${left[0].toUpperCase()}${left.slice(1)}${left.startsWith("working") ? "…" : "."}`, rate, busy].filter(Boolean).join(" ");
}

export function cardTitle(i: CacheInfo, doing: Doing): string {
  if (doing === "deleting") return "Deleting the preloaded files…";
  if (doing === "pausing") return "Pausing…";
  if (doing === "turning off") return "Turning off…";
  if (doing === "moving") return "Changing the folder…";
  if (isChecking(i, doing)) return "Checking what is preloaded…";
  if (i.running) return `Preloading the game: ${percent(i)}%`;
  if (i.error) return "Stopped";
  if (isLeft(i)) return "Paused";
  if (isUncounted(i)) return "Not checked yet";
  return i.mode === "all" ? "Everything is preloaded" : "Pictures are preloaded";
}

/** The line in the sidebar; null when there is nothing to tell. `percent` is missing while files are deleted. */
export function sidebarLine(i: CacheInfo | null, doing: Doing): { label: string; percent?: number; title: string } | null {
  if (doing === "deleting") return { label: "Deleting preload…", title: "Deleting the preloaded files. Click for settings." };
  if (!i || !isOn(i) || !isLeft(i)) return null;
  const label = i.running ? "Preloading game" : i.error ? "Preload stopped" : "Preload paused";
  const next = i.running ? "Click for settings." : "Click to continue it in Settings.";
  const time = doing || !i.running ? "" : timeLeft(i) || unknownTime(i);
  return { label, percent: percent(i), title: `${label}: ${grouped(i.done)} of ${grouped(i.total)} done${time && `, ${time}`}. ${next}` };
}
