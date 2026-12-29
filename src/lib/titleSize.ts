// How big a hero's title is. The game fits the whole picture into one box, so smaller letters need empty room around them.

/** A title of `title_draw` with its letters at `size` and `height` percent, in the middle. Its picture keeps its width. */
export function sizedTitle(svg: string, size: number, height: number): string {
  const page = svg.match(/^<svg width="([\d.]+)" height="([\d.]+)"/);
  const [from, to] = [svg.indexOf(">") + 1, svg.lastIndexOf("</svg>")];
  if (!page || to < from || (size === 100 && height === 100)) return svg;
  const [w, h] = [Number(page[1]), Math.ceil((Number(page[2]) * height) / 100)];
  const s = size / 100;
  const at = [(w * (1 - s)) / 2, (h * (1 - s)) / 2, s, (s * height) / 100].map((n) => Number(n.toFixed(4)));
  return `<svg width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" fill="none" xmlns="http://www.w3.org/2000/svg">\n<g transform="translate(${at[0]} ${at[1]}) scale(${at[2]} ${at[3]})">\n${svg.slice(from, to).trim()}\n</g>\n</svg>\n`;
}
