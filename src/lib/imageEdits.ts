// Putting new pictures and colors on the game's images. Used by Icons & HUD and Hero select.
import { adjusted, type Adj } from "./adjust";
import { invokeGroup } from "./edits";
import { editCall } from "./editCall";
import { askFraming, type Given, type How, type Place } from "./framePicture";
import type { TexImage } from "./commands.gen";
import { FILL, frameOf, growth, sameShape } from "./framing";

export type Replaced = TexImage;

const PICTURES = "image/png,image/jpeg,image/webp,image/bmp,image/gif,image/avif";
/** A picture from this PC; null when none was picked. */
export function pickImage(): Promise<File | null> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = PICTURES;
    input.onchange = () => resolve(input.files?.[0] ?? null);
    input.oncancel = () => resolve(null);
    input.click();
  });
}
/** The picture in what was pasted or dropped. */
export const imageIn = (d: DataTransfer | null): File | null => [...(d?.files ?? [])].find((f) => f.type.startsWith("image/") || /\.(png|jpe?g|webp|bmp|gif|avif)$/i.test(f.name)) ?? null;

/** A dropped or drawn file, put where the backend can read it. */
export async function stage(f: Blob & { name?: string }): Promise<string> {
  const ext = (/\.([a-z0-9]{1,5})$/i.exec(f.name ?? "")?.[1] ?? "png").toLowerCase();
  return editCall("voice_stage_file", await f.arrayBuffer(), { headers: { "x-ext": ext } });
}

const asPng = (c: HTMLCanvasElement) => new Promise<Blob>((ok, no) => c.toBlob((b) => (b ? ok(b) : no("The picture could not be read.")), "image/png"));
/** The share of a picture that is see-through, looked at small. */
function clearPart(img: CanvasImageSource, side = 96): number {
  const c = document.createElement("canvas");
  c.width = c.height = side;
  const g = c.getContext("2d", { willReadFrequently: true })!;
  g.drawImage(img, 0, 0, side, side);
  const d = g.getImageData(0, 0, side, side).data;
  let n = 0;
  for (let i = 3; i < d.length; i += 4) if (d[i] < 128) n++;
  return n / (side * side);
}
async function decoded(url: string): Promise<HTMLImageElement> {
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.src = url;
  await img.decode();
  return img;
}

/** A picture as the backend takes it (a PNG, the right way up), with its size. */
async function opened(file: File): Promise<Given & { png: Blob }> {
  let url = URL.createObjectURL(file);
  const img = await decoded(url).catch(() => {
    throw "That file is no picture Deadforge can read. PNG, JPG and WebP work.";
  });
  let png: Blob = file;
  // A photo may be turned by a note inside the file, which only the browser follows.
  if (!/\.png$/i.test(file.name) && file.type !== "image/png") {
    const c = document.createElement("canvas");
    c.width = img.naturalWidth;
    c.height = img.naturalHeight;
    c.getContext("2d")!.drawImage(img, 0, 0);
    png = await asPng(c);
    URL.revokeObjectURL(url);
    url = URL.createObjectURL(png);
  }
  return { url, png, width: img.naturalWidth, height: img.naturalHeight, opaque: clearPart(img) < 0.002, name: file.name };
}

async function placeOf(path: string, name: string): Promise<Place> {
  const p = await editCall("preview_texture", { path, maxDim: 512 });
  return { path, name, width: p.source_width, height: p.source_height, old: p.data_url, cutout: clearPart(await decoded(p.data_url)) };
}

/**
 * Puts `file` into the pictures at `paths`. When it does not simply fit, the person says how it should.
 * Null when that was called off.
 */
export async function replaceImages(paths: string[], file: File, nameOf: (path: string) => string, busy: (on: boolean) => void = () => {}): Promise<Replaced[] | null> {
  const given = await opened(file);
  try {
    const places: Place[] = [];
    for (let i = 0; i < paths.length; i += 6) places.push(...(await Promise.all(paths.slice(i, i + 6).map((p) => placeOf(p, nameOf(p))))));
    const plain = places.every((p) => sameShape(given, p) && (!given.opaque || p.cutout < 0.005) && growth(given, p, FILL) <= 1.5);
    const how: How | null = plain ? { framing: FILL, fill: null, sharpen: false, keepShape: false } : await askFraming(given, places);
    if (!how) return null;
    busy(true);
    const at = await stage(new File([given.png], "picture.png"));
    const out: Replaced[] = [];
    await invokeGroup("replace image", async (call) => {
      for (const p of places) {
        const x = await call("texture_image", { path: p.path, pngPath: at, keepShape: how.keepShape, frame: frameOf(given, p, how.framing, how.fill, how.sharpen) });
        out.push({ ...x, png_width: given.width, png_height: given.height });
      }
    });
    return out;
  } finally {
    URL.revokeObjectURL(given.url);
  }
}

/** `step` hears how many are done. */
export async function recolorImages(paths: string[], adj: Adj, step: (done: number) => void = () => {}) {
  await invokeGroup("recolor images", async (call) => {
    for (const [i, path] of paths.entries()) {
      step(i);
      const c = await adjusted(await call("image_png", { path, original: false }), adj);
      await call("texture_image", { path, pngPath: await stage(await asPng(c)) });
      step(i + 1);
    }
  });
}
