/** Color changes to a picture: hue turned, saturation and light in percent, and a tint over it. */
export type Adj = { hue: number; sat: number; light: number; tint: string | null };
export const NO_ADJ: Adj = { hue: 0, sat: 100, light: 100, tint: null };
export const isAdj = (a: Adj) => a.hue !== 0 || a.sat !== 100 || a.light !== 100 || !!a.tint;

/** The image with its colors changed, transparency kept. */
export async function adjusted(url: string, a: Adj): Promise<HTMLCanvasElement> {
  const img = new Image();
  // A canvas with a picture from elsewhere cannot be read without this.
  img.crossOrigin = "anonymous";
  img.src = url;
  await img.decode();
  const c = document.createElement("canvas");
  c.width = img.naturalWidth;
  c.height = img.naturalHeight;
  const g = c.getContext("2d")!;
  g.filter = `${a.tint ? "grayscale(1) " : ""}hue-rotate(${a.hue}deg) saturate(${a.sat}%) brightness(${a.light}%)`;
  g.drawImage(img, 0, 0);
  g.filter = "none";
  if (a.tint) {
    g.globalCompositeOperation = "multiply";
    g.fillStyle = a.tint;
    g.fillRect(0, 0, c.width, c.height);
    g.globalCompositeOperation = "destination-in";
    g.drawImage(img, 0, 0);
  }
  return c;
}
