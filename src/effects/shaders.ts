// How the game's sprite shader places and colours a sprite. Everything is in the game's space and in linear light.
import type { RendererInfo } from "./info";

/** Layers over the base texture that the game's shader takes. */
export const MAX_TEXTURES = 5;

const list = (n: number, f: (i: number) => string) => Array.from({ length: n }, (_, i) => f(i)).join("\n");

export function spriteVertex(layers: number): string {
  return `precision highp float;
precision highp int;
in vec2 corner;
in float aRandom;
in float age;
in vec2 sequence;
in vec4 color;
in vec3 origin;
in vec2 angles;
in float radius;
in vec3 normal;

uniform mat4 clip;
uniform vec3 eye, forward, up;
uniform vec4 sizes; // min, max, start fade, end fade: radius over distance
uniform vec2 center, fadeDot;
uniform int orientation;
uniform bool gammaColors, sheetFps, sheetBlend;
uniform float sheetRate;
${list(layers, (i) => `uniform sampler2D sheet${i}; uniform bool hasSheet${i}; uniform vec4 place${i}; uniform float turn${i}; uniform bool scatter${i};
out vec4 uv${i}; out float mix${i};`)}
out vec4 tint;

vec3 toLinear(vec3 c) { return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c)); }

struct Cell { vec4 crop, first, second; float mixed; };

// The baked sheet: 256 slots a sequence.
Cell cell(sampler2D sheet, float number, float at) {
  int n = int(number);
  int rows = textureSize(sheet, 0).y / 4;
  int row = 4 * (n >= 0 && n < rows ? n : 0);
  vec4 info = texelFetch(sheet, ivec2(0, row), 0);
  float x = max(at * sheetRate * (sheetFps && info.w > 0.0 ? 1.0 / info.w : 1.0), 0.0) * 256.0;
  float whole = floor(x);
  int slot = int(info.z > 0.5 ? min(whole, 255.0) : mod(whole, 256.0));
  vec4 timing = texelFetch(sheet, ivec2(slot, row), 0);
  return Cell(texelFetch(sheet, ivec2(slot, row + 1), 0), texelFetch(sheet, ivec2(slot, row + 2), 0),
    texelFetch(sheet, ivec2(slot, row + 3), 0), sheetBlend ? mix(timing.x, timing.y, x - whole) : 0.0);
}

vec2 within(vec2 q, vec4 crop, vec4 rect) { return rect.xy + (q - crop.xy) / (crop.zw - crop.xy) * (rect.zw - rect.xy); }

// About the middle, which is 0 afterwards.
vec2 turned(vec2 q, float angle) {
  float s = sin(angle), c = cos(angle);
  q -= 0.5;
  return vec2(q.x * c - q.y * s, q.x * s + q.y * c);
}

void main() {
  vec2 q = vec2(corner.x, corner.y);
  Cell c;
${list(layers, (i) => `
  if (hasSheet${i}) {
    c = cell(sheet${i}, ${i === 0 ? "sequence.x" : "sequence.y"}, turn${i} != 0.0 ? age * turn${i} : age);
    ${i === 0 ? "if (place0 == vec4(1.0, 1.0, 0.0, 0.0)) q = mix(c.crop.xy, c.crop.zw, corner);" : ""}
    vec2 t = q / place${i}.xy + place${i}.zw;
    uv${i} = vec4(within(t, c.crop, c.first), within(t, c.crop, c.second));
    mix${i} = c.mixed;
  } else {
    vec2 t = turned(q, radians(turn${i})) / place${i}.xy + fract(place${i}.zw + 0.5);
    if (scatter${i}) t += fract(aRandom * vec2(1718.436, 1271.890));
    uv${i} = t.xyxy;
    mix${i} = 0.0;
  }`)}

  vec3 toEye = eye - origin;
  float d = length(toEye);
  float r = radius;
  tint = vec4(gammaColors ? toLinear(color.rgb) : color.rgb, color.a);
  if (r > sizes.z * d) tint *= max(0.0, 1.0 - (r - sizes.z * d) / ((sizes.w - sizes.z) * d));
  if (r > sizes.w * d) tint = vec4(0.0);
  r = clamp(r, sizes.x * d, sizes.y * d);
  if (tint.a < 1.0 / 255.0) r = 0.0;

  vec3 right, top;
  if (orientation == 1) { right = vec3(-forward.y, forward.x, 0.0); top = vec3(0.0, 0.0, 1.0); }
  else if (orientation == 2) { right = vec3(0.0, -1.0, 0.0); top = vec3(1.0, 0.0, 0.0); }
  else if (orientation == 3) {
    vec3 side = abs(normal.z) > 0.9 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 0.0, 1.0);
    top = normalize(cross(normal, side));
    right = cross(normal, top);
  }
  else if (orientation >= 4) { right = normalize(normal); top = normalize(cross(normal, forward)); }
  else { right = cross(forward, up); top = up; }
  if (orientation >= 3) tint.a *= 1.0 - smoothstep(fadeDot.x, fadeDot.y, abs(dot(normal, toEye / max(d, 1e-6))));

  float s = sin(angles.x), k = cos(angles.x);
  vec3 side = right * k + top * s;
  top = top * k - right * s;
  side = side * cos(angles.y) + cross(top, side) * sin(angles.y);
  vec2 at = vec2(2.0 * q.x - 1.0, 1.0 - 2.0 * q.y) + center;
  gl_Position = clip * vec4(origin + r * (at.x * side + at.y * top), 1.0);
}`;
}

const SUBTRACT = 4;
/** What a texel `c` gives over the colour `p` so far; `k` is 0 for a texture that is taken away, else 1. */
const CHANNELS: Record<number, (k: string) => string> = {
  0: (k) => `vec4(c.rgb, p.a * ${k})`,
  2: (k) => `vec4(p.rgb * ${k}, c.a)`,
  3: () => "vec4(c.rgb, p.a * c.a)",
  4: () => "vec4(mix(p.rgb, c.rgb, c.a), p.a)",
  5: () => "vec4(mix(p.rgb, c.rgb, dot(c.rgb, LUM601)), p.a)",
  6: () => "vec4(c.rgb, dot(c.rgb, LUM601))",
  7: (k) => `vec4(p.rgb * ${k}, dot(c.rgb, LUM601))`,
  8: () => "vec4(p.rgb, p.a * dot(c.rgb, LUM601))",
  9: (k) => `vec4(c.r, vec3(c.rr, p.a) * ${k})`,
  10: (k) => `vec4(c.g * ${k}, c.g, vec2(c.g, p.a) * ${k})`,
  11: (k) => `vec4(c.bb * ${k}, c.b, p.a * ${k})`,
  12: (k) => `vec4(c.r, c.rr * ${k}, c.r)`,
  13: (k) => `vec4(c.g * ${k}, c.g, c.g * ${k}, c.g)`,
  14: (k) => `vec4(c.bb * ${k}, c.bb)`,
};
const OVER: Record<number, string> = {
  0: "p * c",
  1: "2.0 * p * c",
  2: "c",
  3: "p + c",
  4: "p - c",
  5: "0.5 * (p + c)",
  6: "vec4(p.rgb * dot(c.rgb, LUM709), c.a)",
};

/** Only the colour under it, only its alpha, or both make the place in a colour table. */
const TABLE_COLOR = [0, 4, 5, 9, 10, 11];
const TABLE_ALPHA = [2, 7];

/** `c` of the texture entry `i`, by its kind. */
function texel(i: number, t: RendererInfo["textures"][number], mod2x: boolean): string {
  const own = `c = mix(texture(map${i}, uv${i}.xy), texture(map${i}, uv${i}.zw), mix${i});${mod2x && i === 0 ? " c.rgb -= vec3(1.5, 2.5, 1.5) / 256.0;" : ""}`;
  const keep = t.channels !== 3 ? "" : i === 0 ? " c.a = b.a;" : " c.a = p.a;";
  const grown = `${keep && i === 0 ? `${own} b = c; ` : ""}c = grown(map${i}, uv${i}.xy, zoom${i});${keep}`;
  const bend = `c = texture(map0, uv0.xy - (2.0 * toScreen(c.rgb).rg - 1.0) * 0.125 * distort${i} * c.a);`;
  switch (t.kind) {
    case 1:
      return grown;
    case 2: {
      const from = TABLE_COLOR.includes(t.channels) ? "b.rgb" : TABLE_ALPHA.includes(t.channels) ? "b.aaa" : "b.rgb * b.a";
      const alpha = TABLE_ALPHA.includes(t.channels) ? "dot(c.rgb, LUM601)" : "b.a";
      return `${i === 0 ? `${own} b = c;` : "b = p;"}
  c = texture(map${i}, vec2(dot(toScreen(${from}), LUM709) + place${i}.z, place${i}.w) / place${i}.xy);
  c.a = ${alpha};`;
    }
    case 3:
      return `${own} ${bend}`;
    case 4:
      return `${grown} ${bend}`;
    default:
      return own;
  }
}

/** `null` for a texture entry that is left out. */
export function spriteFragment(r: Pick<RendererInfo, "textures" | "blend" | "blend_frames">): string {
  const used = r.textures.slice(0, MAX_TEXTURES);
  // What bends the base needs it.
  const drawn = (t: (typeof used)[number]) => t.texture != null && (t.kind < 3 || used[0].texture != null);
  return `precision highp float;
precision highp int;
const vec3 LUM709 = vec3(0.2125, 0.7154, 0.0721);
const vec3 LUM601 = vec3(0.299, 0.587, 0.114);
uniform vec3 light;
uniform float selfIllum, diffuse, overbright, addSelf, desaturation, blendMode;
uniform vec2 alphaWindow; // zero, one
${list(used.length, (i) => `uniform sampler2D map${i}; uniform vec4 place${i}; uniform float amount${i}, zoom${i}, distort${i}; in vec4 uv${i}; in float mix${i};`)}
in vec4 tint;
out vec4 shown;

vec3 toScreen(vec3 c) { return mix(c * 12.92, 1.055 * pow(max(c, vec3(0.0)), vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c)); }
vec3 grey(vec3 c) { return mix(c, vec3(dot(c, LUM709)), desaturation); }

// Two samples that grow: the one from afar fades into the near one.
vec4 grown(sampler2D map, vec2 uv, float zoom) {
  float t = fract(zoom);
  t = t / (1.0 - 0.4 * (1.0 - t));
  float far = 4.0 - 3.0 * t, near = 1.0 - 0.9375 * t;
  vec2 x = dFdx(uv), y = dFdy(uv);
  vec4 a = textureGrad(map, (uv - 0.5) * far + 0.5, x * far, y * far);
  vec4 b = textureGrad(map, (uv - 0.5) * near + 0.5, x * near, y * near);
  return mix(b, a, t * t);
}

void main() {
  vec4 p = vec4(1.0), c, b;
${used
  .map((t, i) =>
    drawn(t)
      ? `  ${texel(i, t, r.blend === "mod2x")}
  c = ${CHANNELS[t.channels]?.(t.blend_mode === SUBTRACT ? "0.0" : "1.0") ?? "c"};
  p = clamp(mix(p, ${OVER[t.blend_mode] ?? "c"}, amount${i}), 0.0, 1.0);`
      : "",
  )
  .join("\n")}
  float a = p.a / (alphaWindow.y - alphaWindow.x) - alphaWindow.x;
  ${r.blend_frames ? "a = clamp(a, 0.0, 1.0);" : ""}
  float alpha = a * tint.a;
  if (!(alpha > 0.0)) discard;
  vec3 rgb = grey(p.rgb * tint.rgb) * overbright;
${
  r.blend === "mod2x"
    ? "  shown = vec4(clamp(alpha * (rgb - 0.5) * grey(tint.rgb) + 0.5, 0.0, 1.0), 1.0);"
    : `  rgb *= light * diffuse + selfIllum;
  rgb *= 1.0 + addSelf;
  shown = vec4(min(rgb * mix(alpha, 1.0, clamp(-blendMode, 0.0, 1.0)), 65000.0), alpha * abs(blendMode));`
}
}`;
}

/** The shader's one number for a blend mode; `mod2x` has its own path. */
export const BLEND: Record<RendererInfo["blend"], number> = { alpha: 1, add: 0, blend_add: -1, half_blend_add: 0.5, neg_half_blend_add: -0.5, mod2x: 1, lighten: 1 };

export const OUTPUT_VERTEX = `precision highp float;
in vec2 corner;
out vec2 uv;
void main() { uv = corner; gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0); }`;

/** How much each size of the glow gives, from narrow to wide. */
export const BLOOM_WEIGHTS = [0, 0.0703, 0.1811, 0.3, 0.4487];
const BLOOM_STRENGTH = 0.5;

/** What glows: the part of the frame above white, and `glow` as it is. */
export const BLOOM_SOURCE = `precision highp float;
uniform sampler2D map, glow;
uniform vec2 texel;
in vec2 uv;
out vec4 shown;
void main() {
  vec3 c = 0.25 * (min(texture(map, uv - texel).rgb, 65000.0) + min(texture(map, uv + texel).rgb, 65000.0)
    + min(texture(map, uv + vec2(texel.x, 0.0 - texel.y)).rgb, 65000.0) + min(texture(map, uv + vec2(0.0 - texel.x, texel.y)).rgb, 65000.0));
  float bright = clamp((dot(c, vec3(0.3, 0.59, 0.11)) - 1.0) / 0.999, 0.0, 1.0);
  shown = vec4(min(c * bright + texture(glow, uv).rgb, 65000.0), 1.0);
}`;

export const BLOOM_BLUR = `precision highp float;
uniform sampler2D map;
uniform vec2 along;
in vec2 uv;
out vec4 shown;
void main() {
  shown = texture(map, uv - 2.196197 * along) * 0.121597 + texture(map, uv - 0.430063 * along) * 0.529213
    + texture(map, uv + along) * 0.227595 + texture(map, uv + 2.196197 * along) * 0.121597;
}`;

export const BLOOM_JOIN = `precision highp float;
uniform sampler2D own, wider;
uniform vec2 weights;
in vec2 uv;
out vec4 shown;
void main() { shown = texture(own, uv) * weights.x + texture(wider, uv) * weights.y; }`;

/** The game's curve on the normal map. That the frame is taken times 2^0.8992 and white is the curve's end is inferred. */
const CURVE = { a: 0.3538, b: 0.3258, cb: 0.082362, df: 0.544672, white: 3.9996, end: 0.797756, bloom: 2.8, frame: 5.22209 };

/** The linear light that the curve turns into `seen`, also linear and below 1. */
export function beforeCurve(seen: number): number {
  const y = seen * CURVE.end;
  const [p, q] = [CURVE.a * (1 - y), CURVE.cb - y * CURVE.b];
  return (Math.sqrt(q * q + 4 * p * y * CURVE.df) - q) / (2 * p) / CURVE.frame;
}

/** Linear light to the screen as the game does it, for each channel on its own. */
export const OUTPUT_FRAGMENT = `precision highp float;
uniform sampler2D map, bloom;
uniform float exposure;
in vec2 uv;
out vec4 shown;
void main() {
  vec3 x = exposure * (${CURVE.frame} * min(texture(map, uv).rgb, 65000.0) + ${CURVE.bloom * BLOOM_STRENGTH} * texture(bloom, uv).rgb);
  x = clamp(x, 0.0, ${CURVE.white});
  vec3 c = clamp(x * (${CURVE.a} * x + ${CURVE.cb}) / (x * (${CURVE.a} * x + ${CURVE.b}) + ${CURVE.df}) / ${CURVE.end}, 0.0, 1.0);
  shown = vec4(mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c)), 1.0);
}`;
