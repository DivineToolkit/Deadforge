// Pictures the backend draws. The page gets an address, and the bytes come through the `df` scheme.
import { call } from "./call.ts";

/** Where the picture of a texture or material is, at most `max` on a side. It changes when the file does. */
export const pictureUrl = (path: string, max: number, opaque = false) => call("picture_url", { path, max, opaque });

/** Whether the picture at `url` is too dark to be seen on this app's black: see-through around dark shapes. */
export async function isDark(url: string): Promise<boolean> {
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.src = url;
  await img.decode();
  const c = document.createElement("canvas");
  c.width = c.height = 24;
  const g = c.getContext("2d", { willReadFrequently: true });
  if (!g) return false;
  g.drawImage(img, 0, 0, 24, 24);
  return darkPixels(g.getImageData(0, 0, 24, 24).data);
}
/** Of RGBA bytes. */
export function darkPixels(d: ArrayLike<number>): boolean {
  let light = 0;
  let solid = 0;
  for (let i = 0; i < d.length; i += 4) {
    const a = d[i + 3] / 255;
    solid += a;
    light += a * (0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2]);
  }
  const all = d.length / 4;
  return solid > all * 0.01 && solid < all * 0.9 && light / solid < 40;
}

/** `url` once its picture is there to show; fails when there is none. */
export function loaded(url: string): Promise<string> {
  if (!url || url.startsWith("data:")) return Promise.resolve(url);
  return new Promise((ok, no) => {
    const img = new Image();
    img.onload = () => ok(url);
    img.onerror = () => no(new Error("no picture"));
    img.src = url;
  });
}
