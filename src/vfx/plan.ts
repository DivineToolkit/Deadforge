// What the preview of the Recolor page plays, and in which colours.
import { leftOut, placeIn, rowsOf, wayTo, type Node } from "../effects/tree.ts";
import { useOf, type Use } from "../effects/uses.ts";
import type { JointInfo, TextureInfo } from "../effects/info";
import type { TexturePacket } from "../effects/packet";
import type { Player } from "../effects/player";
import { changesNothing, type Recolor } from "./color.ts";

export type Root = Node & { uses: Use[] };
/** `path`: the effect that plays; `part`: the only system of it that is seen; `files`: those a recolor changes. */
export type Plan = { path: string; part: number[]; by: Use | null; files: string[]; /** Those of them that draw something when nothing is hidden. */ drawn: string[]; /** How many of them play only when the effect ends. */ ends: number; /** Systems whose file cannot be read. */ unread: number };

/** Plays `path` as its own effect, or inside the one at `root`; null when that does not start it. */
export function planOf(root: Root, path: string): Plan | null {
  const part = root.path === path ? [] : placeIn(root, path);
  if (!part) return null;
  const node = wayTo(root, part)[part.length];
  const above = (r: { place: number[] }) => wayTo(node, r.place).slice(1);
  // What the page changes is what the game plays, its ending too, but nothing that is turned off.
  const plays = rowsOf(node).filter((r) => !above(r).some((n) => n.disabled));
  const changed = plays.filter((r) => !leftOut(node, r.place));
  const files = [...new Set(changed.map((r) => r.node.path))];
  const drawn = [...new Set(changed.filter((r) => r.node.draws.length).map((r) => r.node.path))];
  const before = new Set(changed.filter((r) => !above(r).some((n) => n.end_cap)).map((r) => r.node.path));
  const ends = files.filter((f) => !before.has(f)).length;
  const unread = new Set(plays.filter((r) => !r.node.found).map((r) => r.node.path)).size;
  return { path: root.path, part, by: useOf(root.uses, undefined), files, drawn, ends, unread };
}

/** `now`: as it is packed; `before`: without what this page did; `with`: as if this were applied. */
export type Colors = "now" | "before" | { with: Recolor };
/** The colours after the change, as `vfx_apply` would write them. */
export const colorsOf = (r: Recolor): Colors => (changesNothing(r) ? "now" : { with: r });

/** Frames the two pictures may be apart. */
const APART = 2;
/** Where `after` has to go to show the same moment as `before`; null when it does. */
export function catchUp(before: Player, after: Player): number | null {
  if (before.waits || after.waits) return null;
  // One that is over stays so until the other starts again.
  if (after.frame?.finished && before.tick >= after.tick) return null;
  return Math.abs(before.tick - after.tick) > APART ? before.tick : null;
}

/** Whether `before` has to wait: the one after has not come as far. */
export const ahead = (before: Player, after: Player) =>
  !after.fault && (after.waits || (!after.frame?.finished && before.tick - after.tick >= APART));

/** What a texture is known by while the effect stays the same; null for a gradient, which has no file. */
export const textureKey = (t: TextureInfo, i: number) => (t.name.includes("/") ? `${i} ${t.name}` : null);

const sameBytes = (a: ArrayBufferView, b: ArrayBufferView) => {
  const [x, y] = [a, b].map((v) => new Uint8Array(v.buffer, v.byteOffset, v.byteLength));
  return x.length === y.length && x.every((n, i) => n === y[i]);
};
const samePicture = (a: TexturePacket | null, b: TexturePacket | null) => a === b || (!!a && !!b && a.half === b.half && !a.sheet && !b.sheet && a.mips.length === b.mips.length && a.mips.every((m, i) => sameBytes(m.data, b.mips[i].data)));

type Drawn = { info: JointInfo; textures: (TexturePacket | null)[] };
/** Whether both are drawn with the same shaders and textures, so that only the frames differ. */
export function drawnAlike(a: Drawn, b: Drawn): boolean {
  const made = ({ info }: Drawn) => JSON.stringify([info.renderers, info.surfaces, info.decals, info.models]);
  return a.textures.length === b.textures.length && a.textures.every((t, i) => samePicture(t, b.textures[i])) && made(a) === made(b);
}
