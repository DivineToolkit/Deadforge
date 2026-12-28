// How the game's sprite shader places and colours sprites and strips. Everything is in the game's space and in linear light.
import type { RendererInfo } from "./info";

/** Layers over the base texture that the game's shader takes. */
export const MAX_TEXTURES = 5;

type Look = Pick<RendererInfo, "textures" | "cut" | "lit" | "crops" | "relief"> & Partial<Pick<RendererInfo, "motion">>;

/** Lights of the effect that are drawn at once. */
export const LAMP_LIMIT = 8;
/** Place and range; colour and inner cosine; outer cosine, 1 / outer tangent, inner tangent over it; direction and where it starts to fade; half of the line it shines from. */
export type LampUniforms = Record<"lampAt" | "lampColor" | "lampFades" | "lampWay" | "lampLine", { value: Float32Array }> & { lampCount: { value: number } };
export const lampUniforms = (): LampUniforms => ({
  lampAt: { value: new Float32Array(LAMP_LIMIT * 4) },
  lampColor: { value: new Float32Array(LAMP_LIMIT * 4) },
  lampFades: { value: new Float32Array(LAMP_LIMIT * 4) },
  lampWay: { value: new Float32Array(LAMP_LIMIT * 4) },
  lampLine: { value: new Float32Array(LAMP_LIMIT * 4) },
  lampCount: { value: 0 },
});
/** Light at a place of a surface that faces `n`, as `setLamps` lays the lights out. */
export const LAMPS = `uniform vec4 lampAt[${LAMP_LIMIT}], lampColor[${LAMP_LIMIT}], lampFades[${LAMP_LIMIT}], lampWay[${LAMP_LIMIT}], lampLine[${LAMP_LIMIT}];
uniform int lampCount;
vec3 lamps(vec3 at, vec3 n) {
  vec3 sum = vec3(0.0);
  for (int i = 0; i < lampCount; i++) {
    vec3 to = lampAt[i].xyz - at;
    float line = length(lampLine[i].xyz), mean = 0.0;
    if (line > 0.0) {
      vec3 along = lampLine[i].xyz / line;
      float place = -dot(to, along), off = max(length(to + place * along), 1.0);
      mean = (atan((line - place) / off) + atan((line + place) / off)) / (2.0 * line * off);
      to += clamp(place, -line, line) * along;
    }
    float d = length(to), fades = lampAt[i].w - lampWay[i].w;
    if (d >= lampAt[i].w) continue;
    vec3 way = to / max(d, 1e-6);
    float falls = clamp(dot(n, way), 0.0, 1.0);
    float ahead = dot(-way, lampWay[i].xyz), inner = lampColor[i].w, outer = lampFades[i].x;
    if (lampFades[i].y > 0.0) {
      float off = sqrt(max(1.0 - ahead * ahead, 0.0)) / max(ahead, 1e-6) * lampFades[i].y;
      falls *= smoothstep(0.0, 1.0, (1.0 - off) / max(1.0 - lampFades[i].z, 1e-5));
    } else if (outer > -1.5) falls *= clamp((ahead - outer) / max(inner - outer, 1e-5), 0.0, 1.0);
    if (fades > 0.0) falls *= smoothstep(0.0, 1.0, (lampAt[i].w - d) / fades);
    sum += lampColor[i].rgb * falls * (line > 0.0 ? mean : 1.0 / max(d * d, 1.0));
  }
  return sum;
}`;

const list = (n: number, f: (i: number) => string) => Array.from({ length: n }, (_, i) => f(i)).join("\n");

/** What multiplies a value of a texture for each particle. `salt` gives each use its own random number. */
function by(source: number, salt: string): string {
  const random = `fract(aData.x * ${salt})`;
  return [
    "1.0", "(age + 1.0)", "(age * sheetRate + 1.0)", "aData.y", "aData.w", "own.x", "own.y", "ownAngles.x", "ownAngles.y", "ownAngles.z",
    random, `(2.0 * (${random} - 0.5))`, `(age * ${random} + 1.0)`, `(2.0 * (${random} - 0.5) * age + (${random} < 0.5 ? -1.0 : 1.0))`,
  ][source] ?? "1.0";
}
const bends = (kind: number) => kind === 3 || kind === 4;
/** With a sheet only the rotation is the particle's. */
const varies = (t: Look["textures"][number]) => t.by.some(Boolean);

const HEAD = (r: Look) => `precision highp float;
precision highp int;
in vec2 corner;
in vec4 aData; // random, extra data 1, age, extra data 2
uniform mat4 clip;
uniform vec3 eye, forward, up;
uniform vec4 sizes; // min, max, start fade, end fade: radius over distance
uniform vec2 center, fadeDot;
uniform float depthBias;
uniform int orientation;
uniform bool gammaColors, sheetFps, sheetBlend;
uniform float sheetRate;
${list(r.textures.length, (i) => `uniform sampler2D sheet${i}; uniform bool hasSheet${i}; uniform vec4 place${i}; uniform float turn${i}; uniform bool scatter${i};
out vec4 uv${i}; out float mix${i};${varies(r.textures[i]) ? ` out vec2 by${i};` : ""}`)}
out vec4 tint;
// Those at the same place are equally near, whichever shader draws them.
invariant gl_Position;
${r.cut ? "out vec2 cut;" : ""}
${r.relief ? "uniform sampler2D reliefSheet; uniform bool hasReliefSheet;\nout vec4 reliefUv; out float reliefMix; out vec3 spot, across, over;" : r.lit ? `out vec3 near;\n${LAMPS}` : ""}
${r.motion ? "uniform sampler2D motionSheet; uniform bool hasMotionSheet;\nout vec4 motionUv; out vec2 motionMix; // of the first two; below 0 without a sheet" : ""}

vec3 toLinear(vec3 c) { return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c)); }

// The bias moves its depth alone, towards the camera.
vec4 onScreen(vec3 place) {
  vec4 at = clip * vec4(place, 1.0), nearer = clip * vec4(place - depthBias * forward, 1.0);
  at.z = nearer.z / nearer.w * at.w;
  return at;
}

struct Cell { vec4 crop, first, second; float mixed, between; };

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
  float between = mix(timing.x, timing.y, x - whole);
  return Cell(texelFetch(sheet, ivec2(slot, row + 1), 0), texelFetch(sheet, ivec2(slot, row + 2), 0),
    texelFetch(sheet, ivec2(slot, row + 3), 0), sheetBlend ? between : 0.0, between);
}

vec2 within(vec2 q, vec4 crop, vec4 rect) { return rect.xy + (q - crop.xy) / (crop.zw - crop.xy) * (rect.zw - rect.xy); }

// About the middle, which is 0 afterwards.
vec2 turned(vec2 q, float angle) {
  float s = sin(angle), c = cos(angle);
  q -= 0.5;
  return vec2(q.x * c - q.y * s, q.x * s + q.y * c);
}
`;

/** The place in every texture for the place `q` on the quad; `shrunk` puts `q` where a quad as small as the frame `c` has it. */
function placed(r: Look, shrunk: string): string {
  const each = r.textures.map((t, i) => {
    const seed = (k: number) => t.seeds[k].toFixed(6);
    const of = (k: number) => by(t.by[k], seed(k));
    const at = `place${i}.zw * vec2(${of(2)}, ${of(3)})`;
    const scatter = `if (scatter${i}) t += fract(aData.x * vec2(${seed(8)}, ${seed(9)}));`;
    const strength = `${of(0)}${bends(t.kind) ? ` * ${of(6)}` : ""}`;
    return `${
      t.kind === 2
        ? `  {
    vec2 t = ${at};
    ${scatter}
    uv${i} = vec4(t, place${i}.xy * ${of(1)});
    mix${i} = 0.0;
  }`
        : `  if (hasSheet${i}) {
    float rate = turn${i} * ${by(t.by[4], seed(7))};
    c = cell(sheet${i}, ${i === 0 ? "sequence.x" : "sequence.y"}, rate != 0.0 ? age * rate : age);
    ${r.crops && i === 0 ? `if (place0 == vec4(1.0, 1.0, 0.0, 0.0)) { ${shrunk} }` : ""}
    vec2 t = q / place${i}.xy + place${i}.zw;
    uv${i} = vec4(within(t, c.crop, c.first), within(t, c.crop, c.second));
    mix${i} = c.mixed;${r.motion && i < 2 ? `\n    motionMix.${"xy"[i]} = c.between;` : ""}
  } else {
    vec2 t = turned(${i === 0 ? "q" : "whole"}, radians(turn${i} * ${of(4)})) / (place${i}.xy * ${of(1)}) + fract(${at} + 0.5);
    ${scatter}
    uv${i} = t.xyxy;
    mix${i} = 0.0;
  }`
    }${varies(t) ? `\n  by${i} = hasSheet${i} ? vec2(1.0) : vec2(${of(5)}, ${strength});` : ""}`;
  });
  const cut = r.cut ? `\n  cut = vec2(1.0 - ${by(r.cut.by, "238.839996")}, ${by(r.cut.window, "84.745598")});` : "";
  // A layer without a sheet lies whole on the smaller quad.
  return `  vec2 whole = q;${r.motion ? "\n  motionMix = vec2(-1.0);" : ""}\n${each.join("\n")}${cut}`;
}

/** With a sheet the map of normals shows the frame that the base texture's number and time name. */
function reliefPlaced(r: Look): string {
  const base = r.textures[0];
  return `  if (hasReliefSheet) {
    float rate = ${base ? `hasSheet0 ? turn0 * ${by(base.by[4], base.seeds[7].toFixed(6))} : 0.0` : "0.0"};
    c = cell(reliefSheet, sequence.x, rate != 0.0 ? age * rate : age);
    vec2 t = ${base ? "hasSheet0 ? q / place0.xy + place0.zw : q" : "q"};
    reliefUv = vec4(within(t, c.crop, c.first), within(t, c.crop, c.second));
    reliefMix = c.mixed;
  } else {
    reliefUv = whole.xyxy;
    reliefMix = 0.0;
  }
`;
}

/** It goes by the place, number and time of the first texture; only its own sheet says where the frames are. */
function motionPlaced(r: Look): string {
  const base = r.textures[0];
  return `  motionUv = (q / place0.xy + place0.zw).xyxy;
  if (hasMotionSheet) {
    float rate = turn0 * ${by(base.by[4], base.seeds[7].toFixed(6))};
    c = cell(motionSheet, sequence.x, rate != 0.0 ? age * rate : age);
    motionUv = vec4(within(motionUv.xy, c.crop, c.first), within(motionUv.xy, c.crop, c.second));
  }
`;
}

/** Fades what is near the camera; `wide` becomes the half width that is drawn. */
const SIZED = `  if (wide > sizes.z * d) tint *= max(0.0, 1.0 - (wide - sizes.z * d) / ((sizes.w - sizes.z) * d));
  if (wide > sizes.w * d) tint = vec4(0.0);
  wide = clamp(wide, sizes.x * d, sizes.y * d);`;

export function spriteVertex(r: Look): string {
  return `${HEAD(r)}
in vec2 sequence;
in vec4 color;
in vec3 origin;
in vec3 angles;
in float radius;
in vec3 normal;
uniform float pull;

void main() {
  vec2 q = vec2(corner.x, corner.y);
  float age = aData.z;
  vec2 own = vec2(color.a, radius);
  vec3 ownAngles = angles;
  Cell c;
${placed(r, "q = mix(c.crop.xy, c.crop.zw, corner);")}
${r.relief ? reliefPlaced(r) : ""}${r.motion ? motionPlaced(r) : ""}
  vec3 stands = origin + pull * (eye - origin) / max(length(eye - origin), 1e-6);
  vec3 toEye = eye - stands;
  float d = length(toEye);
  float wide = radius;
  tint = vec4(gammaColors ? toLinear(color.rgb) : color.rgb, color.a);
${SIZED}
  if (tint.a < 1.0 / 255.0) wide = 0.0;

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
  vec3 place = stands + wide * (at.x * side + at.y * top);
${r.relief ? "  spot = place;\n  across = side;\n  over = top;" : r.lit ? "  near = lamps(place, normalize(eye - place));" : ""}
  gl_Position = onScreen(place);
}`;
}

/** A piece of a rope or a trail: from p1 to p2 on the curve through all four points. A corner's y is its step. */
export function stripVertex(r: Look): string {
  return `${HEAD(r)}
in vec4 flow; // sequence, sequence 1, v at the start
in vec4 p0, p1, p2, p3; // place and half width
in vec4 rest; // v at the end, roll, yaw, pitch
in vec4 color, color1;
in vec4 lies; // cut off across and along, the way it lies across and along
in vec3 normal, normal1;
uniform float steps;
uniform bool limited, alongV;
uniform vec2 vWorld; // added, times
out float width;

vec4 curve(float t) {
  return 0.5 * (2.0 * p1 + (p2 - p0) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t * t * t);
}
vec3 way(float t) {
  return (0.5 * (p2 - p0) + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t + 1.5 * (3.0 * p1 - p0 - 3.0 * p2 + p3) * t * t).xyz;
}
vec3 unit(vec3 v) { return dot(v, v) > 0.0 ? normalize(v) : vec3(0.0); }
float seen(vec3 along, vec3 from) {
  float x = (abs(dot(along, unit(eye - from))) - fadeDot.x) / (fadeDot.y - fadeDot.x);
  x = x > 0.0 ? min(x, 1.0) : 0.0;
  return 1.0 - x * x * (3.0 - 2.0 * x);
}

void main() {
  float along = min(corner.y / steps, 1.0);
  float x = 2.0 * corner.x - 1.0;
  vec2 sequence = flow.xy;
  float age = aData.z;
  vec2 own = vec2(color.a, p1.w);
  vec3 ownAngles = rest.yzw;
  vec2 kept = (2.0 * lies.zw - 1.0) * (1.0 - lies.xy);
  vec2 q = vec2(0.5 + 0.5 * x * kept.x, 0.5 - 0.5 * (2.0 * along - 1.0) * kept.y);
  ${r.textures.length ? "if (alongV && !hasSheet0 && vWorld.y > 0.0) q.y = (mix(flow.z, rest.x, along) + vWorld.x) * vWorld.y;" : ""}
  Cell c;
${placed(r, "if (abs(kept.x) > 0.001) { q.x = mix(c.crop.x, c.crop.z, kept.x > 0.0 ? corner.x : 1.0 - corner.x); x = clamp((2.0 * q.x - 1.0) / kept.x, -1.0, 1.0); q.x = 0.5 + 0.5 * x * kept.x; }")}

  vec4 middle = curve(along);
  vec3 toEye = eye - middle.xyz;
  float d = length(toEye);
  float wide = middle.w;
  // The texture stays straight where a strip gets thinner.
  width = ${r.cut ? "1.0" : "wide"};
${list(r.textures.length, (i) => `  uv${i} = vec4(uv${i}.x * width, uv${i}.y, uv${i}.z * width, uv${i}.w);`)}
  vec4 from = vec4(gammaColors ? toLinear(color.rgb) : color.rgb, color.a);
  vec4 to = vec4(gammaColors ? toLinear(color1.rgb) : color1.rgb, color1.a);
  tint = mix(from, to, along);
  bool byNormal = orientation == 3;
  float begin = seen(byNormal ? unit(normal) : unit((p0 - p1).xyz), p0.xyz);
  float end = seen(byNormal ? unit(normal1) : unit((p1 - p2).xyz), p1.xyz);
  tint.a *= mix(begin, end, along);
  if (limited) {
${SIZED}
  }
  vec3 faces = byNormal ? unit(mix(normal, normal1, along)) : orientation == 2 ? vec3(0.0, 0.0, 1.0) : toEye;
  vec3 side = unit(cross(way(along), faces));
  vec3 place = middle.xyz + side * wide * x;
${r.lit ? "  near = lamps(place, normalize(eye - place));" : ""}
  gl_Position = onScreen(place);
}`;
}

/** How many straight pieces a segment of a rope has; `size` is how much of the picture the whole system takes. */
export function ropeSteps(size: number, particles: number, scale: number, [least, most]: readonly [number, number]): number {
  const n = Math.trunc(((Math.sqrt(Math.min(1, size)) * 1024) / Math.max(1, particles)) * scale * 0.1);
  const wanted = Math.min(Math.max(Math.min(Math.max(n, least), most), 1), MAX_STEPS);
  return 2 ** Math.ceil(Math.log2(wanted));
}
export const MAX_STEPS = 128;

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
  const [uv, zoom] = [`at${i}`, `zoom${i}${varies(t) ? ` * by${i}.x` : ""}`];
  const own = `c = mix(texture(map${i}, ${uv}.xy), texture(map${i}, ${uv}.zw), mix${i});${mod2x && i === 0 ? " c.rgb -= vec3(1.5, 2.5, 1.5) / 256.0;" : ""}`;
  const keep = t.channels !== 3 ? "" : i === 0 ? " c.a = b.a;" : " c.a = p.a;";
  const grown = `${keep && i === 0 ? `${own} b = c; ` : ""}c = grown(map${i}, ${uv}.xy, ${zoom});${keep}`;
  // What bends samples the entry before it again, at that one's own place.
  const before = Math.max(i - 1, 0);
  const bend = `c = texture(map${before}, at${before}.xy - (2.0 * toScreen(c.rgb).rg - 1.0) * 0.125 * distort${i}${varies(t) ? ` * by${i}.y` : ""} * c.a);`;
  switch (t.kind) {
    case 1:
      return grown;
    case 2: {
      const from = TABLE_COLOR.includes(t.channels) ? "b.rgb" : TABLE_ALPHA.includes(t.channels) ? "b.aaa" : "b.rgb * b.a";
      const alpha = TABLE_ALPHA.includes(t.channels) ? "dot(c.rgb, LUM601)" : "b.a";
      return `${i === 0 ? `${own} b = c;` : "b = p;"}
  c = texture(map${i}, vec2(dot(toScreen(${from}), LUM709) + ${uv}.x, ${uv}.y) / ${uv}.zw);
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

/** What is left of the texture's alpha `a` over the cut. */
function cutAlpha({ window, opaque_texture, opaque_particle }: NonNullable<RendererInfo["cut"]>): string {
  const [own, particle] = [opaque_texture ? "1.0" : "a", opaque_particle ? "1.0" : "tint.a"];
  const above = "(softness > 0.0 ? clamp((a - cut.x) / softness, 0.0, 1.0) : a >= cut.x ? 1.0 : 0.0)";
  const below = "(softness > 0.0 ? clamp((cut.x + cut.y - a) / softness, 0.0, 1.0) : a <= cut.x + cut.y ? 1.0 : 0.0)";
  return `${own} * ${particle} * ${window ? `min(${above}, ${below})` : above}`;
}

/** The light at a pixel. The map's is as on models, and as bright as without relief for what faces the camera. */
const RELIEF = `  vec3 n = 2.0 * mix(texture(relief, reliefUv.xy).rgb, texture(relief, reliefUv.zw).rgb, reliefMix) - 1.0;
  n = normalize((across * n.x + over * n.y) * reliefStrength + cross(across, over) * n.z);
  vec3 toEye = normalize(eye - spot);
  vec3 falls = light * (0.6 + 0.4 * n.z) / (0.6 + 0.4 * toEye.z) + lamps(spot, n);`;

/** How near something is with nine bits after the point: a half float without its last bit. */
const STEPS = `float stepped(float near, uint last) {
  uint bits = floatBitsToUint(near);
  return uintBitsToFloat(bits - bits % 16384u + last);
}`;

/** Particles go into the scene where something that bends it lies before them, else into the layer over it. `part`: 0 for both at
 * once, 1 for the scene, 2 for the layer. `bending` holds how near the nearest that bends is, 0 without any. */
export const APART = `uniform highp sampler2D bending;
uniform vec2 pixel; // a pixel's size
uniform int part;
${STEPS}
bool elsewhere() {
  if (part == 0) return false;
  float front = stepped(texture(bending, gl_FragCoord.xy * pixel).r, 0u);
  // At the same place it lies over it.
  return (front >= 1.0 - gl_FragCoord.z) != (part == 1);
}`;

/** What bends is there at fewer pixels the clearer it is. The last bit says that something is there. */
const MARKED = `${STEPS}
bool thinned(float a) {
  float other = float(floatBitsToUint(1.0 - gl_FragCoord.z) % 4093u) * 0.618034;
  return a <= 0.0 || a < fract(52.982919 * fract(dot(floor(gl_FragCoord.xy), vec2(0.067111, 0.005837)) + other));
}`;

/** What is behind, from where the textures point to; up in the picture is up here and down in the game. Where nothing
 * that bends is seen, it goes back in up to eight steps. */
const refracted = (solid: boolean, over: (c: string) => string) => `  vec2 shift = 2.0 * (p.rg - 0.5) * p.a * bends${solid ? " * tint.a" : ""};
  vec2 own = gl_FragCoord.xy * pixel;
  vec2 from = own + vec2(0.0 - shift.x, shift.y);
${list(8, () => "  if (texture(bending, from).r == 0.0) from = mix(from, own, 0.125);")}
  if (texture(bending, from).r == 0.0) from = own;
  vec3 rgb = texture(behind, from).rgb * ${solid ? "mix(vec3(1.0), tint.rgb, clamp(3.0 * p.a * tint.a, 0.0, 1.0))" : "tint.rgb"};
  rgb = grey(shifted(${over("rgb")})) * overbright;${solid ? "\n  alpha = clamp(128.0 * alpha, 0.0, 1.0);" : ""}`;

/** How much of the outline lies where the texture has this alpha; a side without a width has none. */
const OUTLINED = `uniform vec4 outline, band; // band: start0, start1, end0, end1
float outlined(float a) {
  if (a < band.x || a > band.w) return 0.0;
  float edge = a <= band.y ? band.x : band.w;
  float wide = (a <= band.y ? band.y : band.z) - edge;
  float t = wide == 0.0 ? 0.0 : clamp((a - edge) / wide, 0.0, 1.0);
  return t * t * (3.0 - 2.0 * t);
}`;

/** What multiplies changes the scene alone, wherever it lies. */
export const splits = (r: Partial<Pick<RendererInfo, "blend" | "refract">>) => r.blend !== "mod2x" && !r.refract;

/** `null` for a texture entry that is left out. `area`: only how near it is, for what bends. */
export function spriteFragment(r: Pick<RendererInfo, "textures" | "blend" | "blend_frames" | "cut" | "lit"> & Partial<Pick<RendererInfo, "relief" | "motion" | "refract" | "outline" | "soft_edges">>, strip = false, area = false): string {
  // Where particles cut it, the game does neither.
  const outline = !r.cut && r.outline;
  const soft = !r.cut && r.soft_edges && r.soft_edges.end < r.soft_edges.start;
  const over = (c: string) => (outline ? `mix(${c}, outline.rgb, line)` : c);
  const used = r.textures.slice(0, MAX_TEXTURES);
  const moves = r.motion && used[0]?.kind === 0;
  const both = moves && used[1]?.kind === 0;
  // What bends the entry before it needs that one.
  const drawn = (t: (typeof used)[number], i: number) => t.texture != null && (t.kind < 3 || used[Math.max(i - 1, 0)].texture != null);
  return `precision highp float;
precision highp int;
const vec3 LUM709 = vec3(0.2125, 0.7154, 0.0721);
const vec3 LUM601 = vec3(0.299, 0.587, 0.114);
uniform vec3 light;
uniform float selfIllum, diffuse, overbright, addSelf, desaturation, blendMode;
uniform vec2 alphaWindow; // zero, one
uniform vec3 hsv; // added to the hue, then what the others grow by
${list(used.length, (i) => `uniform sampler2D map${i}; uniform float amount${i}, zoom${i}, distort${i}; in vec4 uv${i}; in float mix${i};${varies(used[i]) ? ` in vec2 by${i};` : ""}`)}
in vec4 tint;
${r.cut ? "in vec2 cut; // where, and how much stays above\nuniform float softness;" : ""}
${strip ? "in float width;" : ""}
${outline ? OUTLINED : ""}
${soft ? "uniform vec2 softEdge; // end, start" : ""}
${moves ? "uniform sampler2D motion;\nuniform vec2 motionReach; // of the first texture\nin vec4 motionUv; in vec2 motionMix;" : ""}
${r.relief ? `uniform sampler2D relief;\nuniform float reliefStrength;\nuniform vec3 eye;\nin vec4 reliefUv;\nin float reliefMix;\nin vec3 spot, across, over;\n${LAMPS}` : r.lit ? "in vec3 near;" : ""}
${r.refract ? "uniform sampler2D behind;\nuniform highp sampler2D bending;\nuniform vec2 pixel; // a pixel's size\nuniform float bends;" : area ? MARKED : splits(r) ? APART : ""}
out vec4 shown;

vec3 toScreen(vec3 c) { return mix(c * 12.92, 1.055 * pow(max(c, vec3(0.0)), vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c)); }
vec3 grey(vec3 c) { return mix(c, vec3(dot(c, LUM709)), desaturation); }

vec3 shifted(vec3 c) {
  if (hsv == vec3(0.0)) return c;
  float over = max(max(c.r, max(c.g, c.b)), 1.0);
  c /= over;
  float top = max(c.r, max(c.g, c.b)), wide = top - min(c.r, min(c.g, c.b));
  float hue = 0.0;
  if (wide > 0.0) hue = (top == c.r ? (c.g - c.b) / wide : top == c.g ? (c.b - c.r) / wide + 2.0 : (c.r - c.g) / wide + 4.0) / 6.0;
  float strong = min((top > 0.0 ? wide / top : 0.0) * (1.0 + hsv.y), 1.0);
  vec3 pure = clamp(abs(fract(vec3(hue + hsv.x) + vec3(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0, 0.0, 1.0);
  return min(top * (1.0 + hsv.z), 1.0) * mix(vec3(1.0), pure, strong) * over;
}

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
${list(used.length, (i) => `  vec4 at${i} = uv${i};${strip ? ` at${i} = vec4(at${i}.x / max(width, 1e-6), at${i}.y, at${i}.z / max(width, 1e-6), at${i}.w);` : ""}`)}
${
  // The frame that goes moves on even where the next one does not fade in.
  moves
    ? `  vec2 goes = (2.0 * texture(motion, motionUv.xy).ga - 1.0) * motionReach, comes = (2.0 * texture(motion, motionUv.zw).ga - 1.0) * motionReach;
  if (motionMix.x > -0.5) at0 += vec4(-goes * motionMix.x, comes * (1.0 - motionMix.x));${both ? "\n  if (min(motionMix.x, motionMix.y) > -0.5) at1 += vec4(-goes * motionMix.y, comes * (1.0 - motionMix.y));" : ""}`
    : ""
}
${used
  .map((t, i) =>
    drawn(t, i)
      ? `  ${texel(i, t, r.blend === "mod2x" && !r.relief)}
  c = ${CHANNELS[t.channels]?.(t.blend_mode === SUBTRACT ? "0.0" : "1.0") ?? "c"};
  p = clamp(mix(p, ${OVER[t.blend_mode] ?? "c"}, amount${i}${t.by[0] && !bends(t.kind) ? ` * by${i}.y` : ""}), 0.0, 1.0);`
      : "",
  )
  .join("\n")}
  float a = ${soft ? "smoothstep(softEdge.x, softEdge.y, p.a)" : "p.a"};
${outline ? "  float line = outlined(p.a);\n  a = mix(a, outline.a, line);" : ""}
  a = a / (alphaWindow.y - alphaWindow.x) - alphaWindow.x;
  ${r.blend_frames ? "a = clamp(a, 0.0, 1.0);" : ""}
  float alpha = ${r.cut ? cutAlpha(r.cut) : "a * tint.a"};
  if (!(alpha > 0.0)${area ? " || thinned(alpha * abs(blendMode))" : r.refract ? " || texture(bending, gl_FragCoord.xy * pixel).r == 0.0" : splits(r) ? " || elsewhere()" : ""}) discard;
${area ? "  shown = vec4(stepped(1.0 - gl_FragCoord.z, 8192u));\n}" : `${r.refract ? refracted(r.refract.solid, over) : `  vec3 rgb = grey(shifted(${over("p.rgb * tint.rgb")})) * overbright;`}
${
  r.blend === "mod2x" && !r.relief
    ? "  shown = vec4(clamp(alpha * (rgb - 0.5) * grey(tint.rgb) + 0.5, 0.0, 1.0), 1.0);"
    : `${r.relief ? `${RELIEF}\n` : ""}${r.refract ? "" : `  rgb *= ${r.relief ? "falls" : r.lit ? "(light + near)" : "light"} * diffuse + selfIllum;\n`}${r.relief ? "" : "  rgb *= 1.0 + addSelf;\n"}
  shown = ${r.blend === "mod2x" ? "vec4(clamp(rgb, 0.0, 1.0), alpha)" : "vec4(min(rgb * mix(alpha, 1.0, clamp(-blendMode, 0.0, 1.0)), 65000.0), alpha * abs(blendMode))"};`
}
}`}`;
}

/** The shader's one number for a blend mode; `mod2x` has its own path. */
export const BLEND: Record<RendererInfo["blend"], number> = { alpha: 1, add: 0, blend_add: -1, half_blend_add: 0.5, neg_half_blend_add: -0.5, mod2x: 1, lighten: 1 };

/** Lays one picture over another. */
export const OVER_FRAGMENT = `precision highp float;
uniform sampler2D map;
out vec4 shown;
void main() { shown = texelFetch(map, ivec2(gl_FragCoord.xy), 0); }`;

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

/** The game's curve on the normal map, measured there on 19 greys and 3 brighter squares. */
export const CURVE = { a: 0.3538, b: 0.3258, cb: 0.082362, df: 0.544672, white: 15.998, end: 0.953906, bloom: 2.8, frame: 5.22209 };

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
