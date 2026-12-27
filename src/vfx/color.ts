// Color math shared by the page, the wheel and the preview. Same rules as crates/dl-vfx.
export type Rgb = [number, number, number];
export type Tweak = { hue: number; sat: number; val: number };

export function rgbToHsv([r, g, b]: Rgb): [number, number, number] {
  const [R, G, B] = [r / 255, g / 255, b / 255];
  const max = Math.max(R, G, B), min = Math.min(R, G, B), d = max - min;
  let h = 0;
  if (d !== 0) {
    if (max === R) h = 60 * (((G - B) / d + 6) % 6);
    else if (max === G) h = 60 * ((B - R) / d + 2);
    else h = 60 * ((R - G) / d + 4);
  }
  return [h, max === 0 ? 0 : d / max, max];
}

export function hsvToRgb(h: number, s: number, v: number): Rgb {
  h = ((h % 360) + 360) % 360;
  const c = v * s, x = c * (1 - Math.abs(((h / 60) % 2) - 1)), m = v - c;
  const t: Rgb[] = [[c, x, 0], [x, c, 0], [0, c, x], [0, x, c], [x, 0, c], [c, 0, x]];
  const [r, g, b] = t[Math.min(5, Math.floor(h / 60))];
  return [r, g, b].map((p) => Math.round(Math.max(0, Math.min(1, p + m)) * 255)) as Rgb;
}

export function tweaked(rgb: Rgb, t: Tweak): Rgb {
  const [h, s, v] = rgbToHsv(rgb);
  return hsvToRgb(h + t.hue, Math.min(1, s * t.sat), Math.min(1, v * t.val));
}

/** Move a color to the picked color's hue and saturation. Keeps its own brightness if asked. */
export function toPicked(rgb: Rgb, pick: Rgb, keepBrightness: boolean): Rgb {
  const [ph, ps, pv] = rgbToHsv(pick);
  const [, , v] = rgbToHsv(rgb);
  return hsvToRgb(ph, ps, keepBrightness ? v : pv);
}

export const toHex = ([r, g, b]: Rgb) =>
  "#" + [r, g, b].map((x) => x.toString(16).padStart(2, "0")).join("");

export function parseHex(s: string): Rgb | null {
  const m = /^#?([0-9a-f]{6})$/i.exec(s.trim());
  if (!m) return null;
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

export const css = (c: Rgb) => `rgb(${c[0]}, ${c[1]}, ${c[2]})`;

/** How the page recolors: shift sliders, move everything to a picked color, or map every
 *  color onto a palette by how hot or cold it is. */
export type Recolor =
  | { mode: "shift"; t: Tweak }
  | { mode: "pick"; color: Rgb; keepBrightness: boolean }
  | { mode: "palette"; colors: Rgb[]; by: HeatBy; lo: number; hi: number; keepBrightness: boolean };

/** Whether a recolor leaves every color as it is. */
export const changesNothing = (r: Recolor) => r.mode === "shift" && r.t.hue === 0 && r.t.sat === 1 && r.t.val === 1;

/** "bright": bright = hot (glowing metal). "warm": red/orange/yellow = hot, blue/cyan = cold. */
export type HeatBy = "bright" | "warm";

/** How hot a color is, 0 (cold) .. 1 (hot). Same as `heat_of` in crates/dl-vfx. */
export function heatOf(rgb: Rgb, by: HeatBy): number {
  if (by === "warm") {
    const [h, s] = rgbToHsv(rgb);
    const w = (Math.cos(((h - 30) * Math.PI) / 180) + 1) / 2;
    return 0.5 + (w - 0.5) * Math.min(1, Math.max(0, s));
  }
  return (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]) / 255;
}

/** The coldest and hottest color of an effect, so a palette spans all of it. */
export function heatRange(colors: Rgb[], by: HeatBy): [number, number] {
  if (!colors.length) return [0, 1];
  const h = colors.map((c) => heatOf(c, by));
  return [Math.min(...h), Math.max(...h)];
}

/** Hot colors take the first palette color, cold ones the last, blended in between. Same as `palette_rgb`. */
export function toPalette(rgb: Rgb, colors: Rgb[], by: HeatBy, lo: number, hi: number, keepBrightness: boolean): Rgb {
  if (!colors.length) return rgb;
  const t = hi - lo > 1e-6 ? Math.min(1, Math.max(0, (heatOf(rgb, by) - lo) / (hi - lo))) : 1;
  const x = (1 - t) * (colors.length - 1);
  const i = Math.min(colors.length - 1, Math.floor(x));
  const j = Math.min(colors.length - 1, i + 1);
  const f = x - i;
  const out = [0, 1, 2].map((k) => Math.round(Math.min(255, Math.max(0, colors[i][k] + (colors[j][k] - colors[i][k]) * f)))) as Rgb;
  if (!keepBrightness) return out;
  const [h, s] = rgbToHsv(out);
  return hsvToRgb(h, s, rgbToHsv(rgb)[2]);
}

/** Ready-made palettes, hottest color first. */
export const PALETTES: { name: string; colors: Rgb[] }[] = [
  { name: "Fire", colors: [[255, 236, 160], [255, 150, 30], [210, 40, 10]] },
  { name: "Ice", colors: [[235, 250, 255], [120, 200, 255], [40, 80, 200]] },
  { name: "Toxic", colors: [[235, 160, 90], [200, 240, 100], [100, 230, 110]] },
  { name: "Plasma", colors: [[255, 200, 255], [200, 80, 255], [80, 30, 200]] },
  { name: "Blood", colors: [[255, 120, 110], [190, 20, 30], [70, 0, 10]] },
  { name: "Gold", colors: [[255, 248, 200], [255, 200, 60], [160, 100, 20]] },
];

export function applyRecolor(rgb: Rgb, r: Recolor, _age01 = 0): Rgb {
  if (r.mode === "palette") return toPalette(rgb, r.colors, r.by, r.lo, r.hi, r.keepBrightness);
  return r.mode === "shift" ? tweaked(rgb, r.t) : toPicked(rgb, r.color, r.keepBrightness);
}

/** The few colors that say most about an effect: the most used of each hue, the most used hue first. Black says nothing. */
export function mainColors(colors: readonly Rgb[], most = 4): Rgb[] {
  const hues = new Map<string, Map<string, { rgb: Rgb; n: number }>>();
  for (const rgb of colors) {
    const [h, s, v] = rgbToHsv(rgb);
    if (v < 0.08) continue;
    const hue = s < 0.15 ? "gray" : String(Math.round(h / 30) % 12);
    const of = hues.get(hue) ?? new Map<string, { rgb: Rgb; n: number }>();
    hues.set(hue, of);
    const key = toHex(rgb);
    const one = of.get(key);
    if (one) one.n++;
    else of.set(key, { rgb, n: 1 });
  }
  const used = [...hues.values()].map((of) => [...of.values()]);
  const sum = (all: { n: number }[]) => all.reduce((n, x) => n + x.n, 0);
  return used
    .sort((a, b) => sum(b) - sum(a))
    .slice(0, most)
    .map((all) => all.reduce((a, b) => (b.n > a.n ? b : a)).rgb);
}
