// How a picture is laid into its place in the game: which part of it goes in, without stretching it unless asked.
import type { Frame } from "./commands.gen";

export type Size = { width: number; height: number };
/** `zoom` 1 = the picture just fills its place; less shows more of it, and what is left over stays empty. `x` and `y`: the point of the picture in the middle, 0 to 1. */
export type Framing = { stretch: boolean; zoom: number; x: number; y: number };
export const FILL: Framing = { stretch: false, zoom: 1, x: 0.5, y: 0.5 };

/** The zoom at which all of the picture is seen. */
export function wholeZoom(pic: Size, to: Size): number {
  const [a, b] = [pic.width / pic.height, to.width / to.height];
  return Math.min(a, b) / Math.max(a, b);
}
export const MOST = 8;

/** The part of `pic` that is shown, in its own pixels; it reaches past its edges where nothing is. */
export function partOf(pic: Size, to: Size, f: Framing): { x: number; y: number; width: number; height: number } {
  if (f.stretch) return { x: 0, y: 0, width: pic.width, height: pic.height };
  const shape = to.width / to.height;
  const width = Math.min(pic.width, pic.height * shape) / f.zoom;
  const height = width / shape;
  return { x: along(f.x, width, pic.width), y: along(f.y, height, pic.height), width, height };
}
/** Where a side of the part starts: inside the picture, or, when it is longer, with the picture inside it. */
function along(mid: number, part: number, all: number): number {
  const at = mid * all - part / 2;
  const [low, high] = [Math.min(0, all - part), Math.max(0, all - part)];
  return Math.min(high, Math.max(low, at));
}

/** The framing after the picture was dragged by a share of its place. */
export function moved(pic: Size, to: Size, f: Framing, dx: number, dy: number): Framing {
  const p = partOf(pic, to, f);
  const next = { ...f, x: (p.x + p.width / 2 - dx * p.width) / pic.width, y: (p.y + p.height / 2 - dy * p.height) / pic.height };
  const q = partOf(pic, to, next);
  return { ...next, x: (q.x + q.width / 2) / pic.width, y: (q.y + q.height / 2) / pic.height };
}

/** The framing at another zoom, with the point at `atX`, `atY` (0 to 1 of its place) staying where it is. */
export function zoomed(pic: Size, to: Size, f: Framing, zoom: number, atX = 0.5, atY = 0.5): Framing {
  const z = Math.min(MOST, Math.max(wholeZoom(pic, to) / 2, zoom));
  const p = partOf(pic, to, f);
  const [px, py] = [p.x + atX * p.width, p.y + atY * p.height];
  const q = partOf(pic, to, { ...f, zoom: z });
  const next = { stretch: false, zoom: z, x: (px + (0.5 - atX) * q.width) / pic.width, y: (py + (0.5 - atY) * q.height) / pic.height };
  return moved(pic, to, next, 0, 0);
}

/** Whether some of its place stays empty. */
export function hasGaps(pic: Size, to: Size, f: Framing): boolean {
  const p = partOf(pic, to, f);
  return p.x < -0.5 || p.y < -0.5 || p.x + p.width > pic.width + 0.5 || p.y + p.height > pic.height + 0.5;
}
/** How many times larger the picture gets; under 1 it is made smaller. */
export function growth(pic: Size, to: Size, f: Framing): number {
  const p = partOf(pic, to, f);
  return Math.max(to.width / p.width, to.height / p.height);
}

export const frameOf = (pic: Size, to: Size, f: Framing, fill: [number, number, number] | null, sharpen: boolean): Frame => ({ ...partOf(pic, to, f), fill: hasGaps(pic, to, f) ? fill : null, sharpen: sharpen && growth(pic, to, f) > 1 });

/** Whether two shapes are the same but for the rounding of small sizes. */
export const sameShape = (a: Size, b: Size) => Math.abs((a.width / a.height) / (b.width / b.height) - 1) < 0.02;
