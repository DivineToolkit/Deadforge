// Pictures the backend draws. The page gets an address, and the bytes come through the `df` scheme.
import { call } from "./call.ts";

/** Where the picture of a texture or material is, at most `max` on a side. It changes when the file does. */
export const pictureUrl = (path: string, max: number, opaque = false) => call<string>("picture_url", { path, max, opaque });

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
