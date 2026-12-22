// Show, hide and solo, for renderers and for systems of a tree. A key is the way down: "", "0", "0/2".

export type Shown = { hidden: string[]; solo: string[] };
export const ALL_SHOWN: Shown = { hidden: [], solo: [] };

export const placeKey = (place: number[]) => place.join("/");
const within = (key: string, above: string) => above === "" || key === above || key.startsWith(`${above}/`);

/** Hiding or soloing something counts for everything below it. */
export const isShown = (s: Shown, key: string) => !s.hidden.some((h) => within(key, h)) && (!s.solo.length || s.solo.some((x) => within(key, x)));

export function toggled(s: Shown, what: keyof Shown, key: string): Shown {
  const list = s[what];
  return { ...s, [what]: list.includes(key) ? list.filter((k) => k !== key) : [...list, key] };
}
export const allShown = (s: Shown) => !s.hidden.length && !s.solo.length;
