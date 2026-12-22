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
    c = cell(sheet${i}, sequence.x, turn${i} != 0.0 ? age * turn${i} : age);
    ${i === 0 ? "q = mix(c.crop.xy, c.crop.zw, corner);" : ""}
    uv${i} = vec4(within(q, c.crop, c.first), within(q, c.crop, c.second));
    mix${i} = c.mixed;
  } else {
    vec2 t = turned(q, turn${i}) / place${i}.xy + 0.5 + place${i}.zw;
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

const CHANNELS: Record<number, string> = {
  0: "vec4(c.rgb, 1.0)",
  2: "vec4(1.0, 1.0, 1.0, c.a)",
  4: "vec4(mix(vec3(1.0), c.rgb, c.a), 1.0)",
  5: "vec4(mix(vec3(1.0), c.rgb, dot(c.rgb, LUM601)), 1.0)",
  6: "vec4(c.rgb, dot(c.rgb, LUM601))",
  7: "vec4(vec3(1.0), dot(c.rgb, LUM601))",
  8: "vec4(vec3(1.0), dot(c.rgb, LUM601))",
  9: "vec4(c.rrr, 1.0)",
  10: "vec4(c.ggg, 1.0)",
  11: "vec4(c.bbb, 1.0)",
  12: "c.rrrr",
  13: "c.gggg",
  14: "c.bbbb",
};
const OVER: Record<number, string> = {
  0: "p * c",
  1: "2.0 * p * c",
  2: "c",
  3: "p + c",
  4: "p - c",
  5: "0.5 * (p + c)",
  6: "p * dot(c.rgb, LUM709)",
};

/** `null` for a texture entry that is left out. */
export function spriteFragment(r: Pick<RendererInfo, "textures" | "blend" | "blend_frames">): string {
  const used = r.textures.slice(0, MAX_TEXTURES);
  return `precision highp float;
precision highp int;
const vec3 LUM709 = vec3(0.2125, 0.7154, 0.0721);
const vec3 LUM601 = vec3(0.299, 0.587, 0.114);
uniform vec3 light;
uniform float selfIllum, diffuse, overbright, addSelf, desaturation, blendMode;
uniform vec2 alphaWindow; // zero, one
${list(used.length, (i) => `uniform sampler2D map${i}; uniform float amount${i}; in vec4 uv${i}; in float mix${i};`)}
in vec4 tint;
out vec4 shown;

void main() {
  vec4 p = vec4(1.0), c;
${used
  .map((t, i) =>
    t.texture == null
      ? ""
      : `  c = mix(texture(map${i}, uv${i}.xy), texture(map${i}, uv${i}.zw), mix${i});
  c = ${CHANNELS[t.channels] ?? "c"};
  p = clamp(mix(p, ${OVER[t.blend_mode] ?? OVER[0]}, amount${i}), 0.0, 1.0);`,
  )
  .join("\n")}
  float a = p.a / (alphaWindow.y - alphaWindow.x) - alphaWindow.x;
  ${r.blend_frames ? "a = clamp(a, 0.0, 1.0);" : ""}
  float alpha = a * tint.a;
  if (!(alpha > 0.0)) discard;
${
  r.blend === "mod2x"
    ? "  shown = vec4(clamp(alpha * (overbright * p.rgb - 0.5) * tint.rgb + 0.5, 0.0, 1.0), 1.0);"
    : `  vec3 rgb = p.rgb * tint.rgb;
  rgb = mix(rgb, vec3(dot(rgb, LUM709)), desaturation) * overbright;
  rgb *= light * diffuse + selfIllum;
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

/** Linear light to the screen: brighter than white is cut off. */
export const OUTPUT_FRAGMENT = `precision highp float;
uniform sampler2D map;
uniform float exposure;
in vec2 uv;
out vec4 shown;
void main() {
  vec3 c = clamp(texture(map, uv).rgb * exposure, 0.0, 1.0);
  shown = vec4(mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c)), 1.0);
}`;
