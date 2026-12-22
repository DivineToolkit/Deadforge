export type SearchBone = { name: string; hidden?: string };

/** Why the bones a search names are not offered, or null when it names none of them. */
export function whyNotListed(search: string, bones: SearchBone[]): string | null {
  const q = search.trim().toLowerCase();
  const hit = q ? bones.filter((b) => b.hidden && b.name.toLowerCase().includes(q)) : [];
  if (!hit.length) return null;
  if (hit.length <= 3) return hit.map((b) => `${b.name} ${b.hidden}.`).join(" ");
  const why = new Map<string, number>();
  for (const b of hit) why.set(b.hidden!, (why.get(b.hidden!) ?? 0) + 1);
  return `${hit.length} bones with that name can't be added: ${[...why].map(([reason, n]) => `${reason} (${n})`).join("; ")}.`;
}
