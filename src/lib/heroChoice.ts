/** The hero a page starts on when the mod brings none of its own: the one picked last on any page. */
export function startHero(ids: string[], own: string[], last: string | undefined, code: (id: string) => string): string | null {
  if (own.length || !last) return null;
  return ids.find((id) => code(id) === code(last)) ?? null;
}
