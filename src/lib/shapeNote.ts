// What became of a picture of another shape than its place in the game.

/** The sizes of a picture as picked (`png_`) and as it went in; `fitted`: with clear space around it. */
export type Shapes = { width: number; height: number; png_width: number; png_height: number; fitted?: boolean };

/** Whether the picture came out with other proportions than it has. */
export const isStretched = (x: Shapes) => !x.fitted && Math.abs(x.png_width / x.png_height / (x.width / x.height) - 1) > 0.05;

/** Said after a replacement: padded or stretched, so that it can be cropped for the other. "" when the shapes agree. */
export function shapeNote(x: Shapes): string {
  const [from, to] = [`Your picture is ${x.png_width}×${x.png_height}`, `${x.width}×${x.height}`];
  if (x.fitted) return ` ${from}; it was padded to ${to} with clear space around it. Crop it to that shape to fill it.`;
  return isStretched(x) ? ` ${from}; it was stretched to ${to}. Crop it to that shape to keep its proportions.` : "";
}
