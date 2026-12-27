// Whether a pack starts Deadlock: one answer for every pack card, kept for the next time.
const KEY = "df.launch";
const CHANGED = "df-launch";

export const startsGame = () => localStorage.getItem(KEY) !== "0";

export function setStartsGame(on: boolean) {
  localStorage.setItem(KEY, on ? "1" : "0");
  window.dispatchEvent(new Event(CHANGED));
}

export function watchStartsGame(changed: () => void) {
  window.addEventListener(CHANGED, changed);
  return () => window.removeEventListener(CHANGED, changed);
}
