// A part's settings as the file stores them. Shapes of `crates/dl-effect/src/settings.rs`.

export type Rgba = [number, number, number, number];
export type CurveKey = [x: number, y: number, slopeIn: number, slopeOut: number];
export type Shown =
  | { kind: "flag"; on: boolean }
  | { kind: "number"; value: number }
  | { kind: "text"; text: string }
  | { kind: "vector"; value: number[] }
  | { kind: "color"; color: Rgba }
  /** Another value for each particle or play. */
  | { kind: "random"; min: number[]; max: number[] }
  /** Worked out while the effect plays. */
  | { kind: "input"; from: string; map: string | null; curve: CurveKey[] | null; /** The curve goes past these heights, where the engine cuts it. */ cut?: [number, number] }
  | { kind: "gradient"; from: string | null; stops: [number, Rgba][] }
  | { kind: "point"; point: number; what: string }
  | { kind: "file"; name: string }
  | { kind: "group"; fields: Setting[] }
  | { kind: "list"; items: Shown[] };
/** Shapes of `crates/dl-effect/src/units.rs`, which knows them by class. */
export type Unit = "life" | "period" | "seconds" | "inches" | "speed" | "pull" | "radii" | "degrees" | "degrees_per_second" | "radians" | "radians_per_second" | "per_second" | "times" | "spin";
export type Setting = { field: string; value: Shown; unit?: Unit };

export const digits = (v: number) => String(Number(v.toFixed(Math.abs(v) < 0.1 ? 4 : 3)));

const SUFFIX: Record<Exclude<Unit, "life" | "period" | "spin">, string> = {
  seconds: " s",
  inches: " in",
  speed: " in/s",
  pull: " in/s²",
  radii: " times its radius",
  degrees: "°",
  degrees_per_second: "° a second",
  radians: " rad",
  radians_per_second: " rad a second",
  per_second: " a second",
  times: " times",
};
const OF: Partial<Record<Unit, string>> = { life: "its life", period: "each round" };
const vector = (v: number[]) => (v.length === 1 ? digits(v[0]) : v.map(digits).join(", "));

/** Numbers with what they are measured in: "0.5 s", "25 to 75% of its life". */
export function measured(values: number[][], unit?: Unit): string {
  const join = (all: number[][]) => all.map(vector).join(" to ");
  if (unit === "life" || unit === "period") {
    // The engine has no upper end for these: 1000 means "never", not 100000%.
    const most = Math.max(...values.flat().map(Math.abs));
    return most > 1 ? `${join(values)} times ${OF[unit]}` : `${join(values.map((v) => v.map((n) => n * 100)))}% of ${OF[unit]}`;
  }
  if (unit === "spin") return `${join(values)}, turns ${join(values.map((v) => v.map((n) => Math.round(n * SPIN))))}° a second`;
  return join(values) + (unit ? SUFFIX[unit] : "");
}

/** How much faster `C_OP_Spin` turns than its file says. */
export const SPIN = 2 * Math.PI;

/** One line for values that fit in one; null for those that need more. */
export function lineOf(v: Shown, unit?: Unit): string | null {
  switch (v.kind) {
    case "flag":
      return v.on ? "yes" : "no";
    case "number":
      return measured([[v.value]], unit);
    case "text":
      return v.text;
    case "vector":
      return measured([v.value], unit);
    case "random":
      return `${measured([v.min, v.max], unit)}, random`;
    case "point":
      return `${v.what} control point ${v.point}`;
    case "input":
      return v.curve ? null : [v.from, v.map].filter(Boolean).join(", ");
    case "list":
      return v.items.length ? null : "empty";
    case "group":
      return v.fields.length ? null : "as usual";
    default:
      return null;
  }
}

/** Points that stand for a curved piece that is cut. */
const PIECES = 16;
/** A curve as an SVG path in a box; the slopes are those of the file. `cut`: the heights the engine keeps it between. */
export function curvePath(all: CurveKey[], width: number, height: number, cut: [number, number] = [-Infinity, Infinity]): { path: string; x: [number, number]; y: [number, number] } {
  const within = (v: number) => Math.min(Math.max(v, cut[0]), cut[1]);
  const keys = all.map(([kx, ky, into, out]): CurveKey => [kx, within(ky), into, out]);
  const [xs, ys] = [keys.map((k) => k[0]), keys.map((k) => k[1])];
  const x: [number, number] = [Math.min(...xs), Math.max(...xs)];
  const y: [number, number] = [Math.min(...ys), Math.max(...ys)];
  const px = (v: number) => digits(x[1] > x[0] ? ((v - x[0]) / (x[1] - x[0])) * width : 0);
  const py = (v: number) => digits(y[1] > y[0] ? height - ((v - y[0]) / (y[1] - y[0])) * height : height / 2);
  if (!keys.length) return { path: "", x: [0, 0], y: [0, 0] };
  if (x[0] === x[1]) return { path: `M0 ${py(ys[0])}L${width} ${py(ys[0])}`, x, y };
  let path = `M${px(xs[0])} ${py(ys[0])}`;
  for (let i = 1; i < all.length; i++) {
    const [[ax, ay, , out], [bx, by, into]] = [all[i - 1], all[i]];
    const third = (bx - ax) / 3;
    const hull = [ay, ay + out * third, by - into * third, by];
    if (hull.some((v) => v !== within(v))) {
      for (let n = 1; n <= PIECES; n++) {
        const t = n / PIECES;
        const [p, q] = [[1 - t, t].map((v) => v ** 3), [3 * (1 - t) ** 2 * t, 3 * (1 - t) * t ** 2]];
        path += `L${px(ax + (bx - ax) * t)} ${py(within(p[0] * hull[0] + q[0] * hull[1] + q[1] * hull[2] + p[1] * hull[3]))}`;
      }
      continue;
    }
    path += `C${px(ax + third)} ${py(ay + out * third)} ${px(bx - third)} ${py(by - into * third)} ${px(bx)} ${py(by)}`;
  }
  return { path, x, y };
}

export const cssColor = ([r, g, b, a]: Rgba) => `rgb(${r} ${g} ${b} / ${digits(a / 255)})`;
export function cssGradient(stops: [number, Rgba][]): string {
  if (!stops.length) return "none";
  if (stops.length === 1) return `linear-gradient(${cssColor(stops[0][1])}, ${cssColor(stops[0][1])})`;
  return `linear-gradient(to right, ${stops.map(([at, c]) => `${cssColor(c)} ${digits(at * 100)}%`).join(", ")})`;
}

/** The texture a file name means, among those the effect loads. */
export function textureIndex(name: string, textures: { name: string }[]): number {
  const plain = (s: string) => s.toLowerCase().replace(/\\/g, "/").replace(/_c$/, "");
  return textures.findIndex((t) => plain(t.name) === plain(name));
}
