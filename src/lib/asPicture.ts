/** What was drawn on a clear canvas, bottom row first, as pixels to save. Light without cover shows on a page, but a file would lose it. */
export function asPicture(seen: Uint8Array, wide: number): Uint8ClampedArray<ArrayBuffer> {
  const out = new Uint8ClampedArray(seen.length);
  const row = wide * 4;
  for (let from = 0; from < seen.length; from += 4) {
    const to = seen.length - row - (from - (from % row)) + (from % row);
    const cover = Math.max(seen[from], seen[from + 1], seen[from + 2], seen[from + 3]);
    if (!cover) continue;
    for (let i = 0; i < 3; i++) out[to + i] = (seen[from + i] * 255) / cover;
    out[to + 3] = cover;
  }
  return out;
}
