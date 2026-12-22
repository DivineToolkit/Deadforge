// What the pack card and Home say about the changes waiting to go into the game.

/** What `game_addons` answers. */
export type AddonsInfo = {
  dir: string | null;
  enabled: boolean;
  /** `mine`: packed by this app since it started. */
  paks: { name: string; bytes: number; mine?: boolean }[];
  /** Pak -> the files kept of what stood there before, the first one first. */
  backups?: Record<string, Backup[]>;
  /** The mod you have open, when it is one of `paks`. */
  opened: string | null;
  free: string | null;
  running: boolean;
  /** The file you have open. */
  vpk: string;
  /** That file is the game's own: only the changes are packed. */
  game: boolean;
  voice_edits: number;
  vfx_edits: number;
  tex_edits: number;
  anim_edits: number;
  clip_edits: number;
  camera_edits: number;
  model_edits: number;
  phys_edits: number;
};

export type Backup = { name: string; bytes: number };

/** Every backup as a choice, the first one of each pak marked as the original. */
export const backupChoices = (i: Pick<AddonsInfo, "backups">): (Backup & { pak: string; original: boolean })[] =>
  Object.entries(i.backups ?? {}).flatMap(([pak, list]) => list.map((b, n) => ({ ...b, pak, original: n === 0 })));

export type Choice = { vpk: string; name: string };

/** Where to pack to: your choice stays while the same mod is open, else the mod's own file or a free name. */
export function packChoice(cur: Choice | null, i: Pick<AddonsInfo, "vpk" | "opened" | "free" | "paks">): Choice {
  const there = !!cur && (i.paks.some((p) => p.name === cur.name) || cur.name === i.free);
  if (cur && cur.vpk === i.vpk && there) return cur;
  return { vpk: i.vpk, name: i.opened ?? i.free ?? "" };
}

const KINDS: [keyof AddonsInfo, string, string][] = [
  ["voice_edits", "voiceline", "voicelines"],
  ["vfx_edits", "effect", "effects"],
  ["tex_edits", "image or title", "images or titles"],
  ["anim_edits", "animation set", "animation sets"],
  ["clip_edits", "animation clip", "animation clips"],
  ["camera_edits", "camera fix", "camera fixes"],
  ["model_edits", "replaced model", "replaced models"],
  ["phys_edits", "physics change", "physics changes"],
];

export const editTotal = (i: AddonsInfo) => KINDS.reduce((n, [k]) => n + (i[k] as number), 0);

/** "2 voicelines, 1 effect" */
export const editList = (i: AddonsInfo) =>
  KINDS.filter(([k]) => i[k])
    .map(([k, one, many]) => `${i[k]} ${i[k] === 1 ? one : many}`)
    .join(", ");

export function packLine(i: AddonsInfo): string {
  const n = editTotal(i);
  if (n) return `Your changes: ${editList(i)}.${i.game ? " Only these go into the pack, not the game's own files." : ""}`;
  return i.game ? "No changes yet. Change something first, then pack it." : "No new changes. Installs the mod as it is.";
}
