// The binary replies of `crates/dl-effect`: frames of records, textures and models. Little-endian, 4-byte aligned.

const FRAMES = 0x45584644; // "DFXE"
const TEXTURE = 0x31544644; // "DFT1"
const MODEL = 0x334d4644; // "DFM3"
const MOTION = 0x31484644; // "DFH1"

/** Where a record holds what the page reads, in floats; `colors` and what else is in bytes too. */
export const SPRITE = { floats: 19, colors: [8], places: [9], radii: [15] } as const;
/** Of the four points of a strip's record it is drawn from the second, which is also a trail's head, to the third. */
export const STRIP = { floats: 37, colors: [8, 29], places: [13, 17], radii: [16, 20] } as const;
export type Layout = typeof SPRITE | typeof STRIP;

/** The order of a batch's values. */
export const PARAMS = [
  "selfIllum", "diffuse", "overbright", "addSelf", "desaturation", "minSize", "maxSize", "startFade", "endFade",
  "centerX", "centerY", "depthBias", "featherMin", "featherMax", "featherFilter", "alphaToZero", "alphaToOne", "alphaSoftness",
  "hue", "saturation", "value", "motionU", "motionV", "bends",
] as const;
export type Param = (typeof PARAMS)[number];
export const TEXTURE_PARAMS = 8;

export type Batch = {
  /** The `index` of the renderer it belongs to. */
  renderer: number;
  params: Record<Param, number>;
  /** Eight a texture: blend, scale u v, offset u v, rotation, zoom, distortion. */
  textures: Float32Array<ArrayBuffer>;
  layout: Layout;
  /** Of a strip: the particles of its system, and what is added to and multiplies v. */
  strip: { particles: number; add: number; times: number } | null;
  count: number;
  /** `count` records, as floats and as bytes: the colours are bytes. */
  floats: Float32Array<ArrayBuffer>;
  bytes: Uint8Array<ArrayBuffer>;
};
/** Floats a surface has for one piece or one cable; `SURFACE` in `solids.ts` names them. */
export const SURFACE_VALUES = 65;
/** One piece of one particle's model. */
export type Item = {
  model: number;
  piece: number;
  surface: number;
  /** Drawn in its renderer's turn among the sprites, else as the map sorts it. */
  in_turn: boolean;
  /** Its first among the bones of the batch, counted from 1; 0 when it stands as it was built. */
  bones: number;
  /** Three rows of four. */
  matrix: Float32Array<ArrayBuffer>;
  /** Linear, with the alpha. */
  tint: Float32Array<ArrayBuffer>;
  /** The middle of the model and how far it reaches from there. */
  around: Float32Array<ArrayBuffer>;
  values: Float32Array<ArrayBuffer>;
};
/** Floats of one bone: what moves it from where it was built, a turn (x, y, z, w), a place and a size. */
export const BONE_VALUES = 8;
export type ModelBatch = { renderer: number; items: Item[]; bones: Float32Array<ArrayBuffer> };
export type CableBatch = Pick<Batch, "renderer" | "count" | "floats" | "bytes"> & {
  layout: typeof STRIP;
  /** Repeats round and along, then what is added to both. */
  lies: Float32Array<ArrayBuffer>;
  values: Float32Array<ArrayBuffer>;
};
/** Floats of one light: place, range, colour, c, l and q of its fall, direction, cosines of a spot, where it starts to fade, half of the line it shines from. */
export const LAMP_VALUES = 19;
export type LampBatch = { renderer: number; lamps: Float32Array<ArrayBuffer>[] };
/** Middle and reach, three rows into its box, colour, glow, edge, cut, softness, strength of colour and glow, mask, greyness. */
export const MARK_VALUES = 28;
export type Mark = { decal: number; values: Float32Array<ArrayBuffer> };
export type MarkBatch = { renderer: number; marks: Mark[] };
export type Frame = {
  tick: number;
  time: number;
  alive: number;
  finished: boolean;
  /** Sprites and strips left out: their colour, place or direction is no number. */
  broken: number;
  /** Where the whole effect counts as being when the game draws far to near, then what it adds to how far that is. */
  sort: Float32Array<ArrayBuffer>;
  /** Particles alive in each of the systems that play together. */
  systems: number[];
  batches: Batch[];
  models: ModelBatch[];
  cables: CableBatch[];
  lights: LampBatch[];
  decals: MarkBatch[];
};
/** `stale`: the frames go by an earlier view, as playing up to here again costs too much. */
export type FramePacket = { generation: number; stale: boolean; frames: Frame[] };

function reader(buf: ArrayBuffer, magic: number) {
  const view = new DataView(buf);
  let at = 0;
  const take = (bytes: number) => {
    if (bytes > buf.byteLength - at) throw new Error("The preview data ends too early.");
    at += bytes;
    return at - bytes;
  };
  const u32 = () => view.getUint32(take(4), true);
  if (u32() !== magic) throw new Error("This is not preview data of the version this page reads.");
  return {
    u32,
    f32: () => view.getFloat32(take(4), true),
    floats: (n: number) => new Float32Array(buf, take(n * 4), n),
    bytes: (n: number) => new Uint8Array(buf, take(n), n),
    end: () => {
      if (at !== buf.byteLength) throw new Error("The preview data has more bytes than it names.");
    },
  };
}

/** Nothing is copied: the frames look into `buf`. */
export function readFrames(buf: ArrayBuffer): FramePacket {
  const r = reader(buf, FRAMES);
  const generation = r.u32();
  const word = r.u32();
  // The highest bit.
  const [stale, count] = [word >>> 31 === 1, word & 0x7fffffff];
  const frames: Frame[] = [];
  for (let i = 0; i < count; i++) {
    const tick = r.u32();
    const time = r.f32();
    const alive = r.u32();
    const finished = r.u32() === 1;
    const broken = r.u32();
    const sort = r.floats(4);
    const systems = Array.from({ length: r.u32() }, () => r.u32());
    const batches: Batch[] = [];
    const models: ModelBatch[] = [];
    const cables: CableBatch[] = [];
    const lights: LampBatch[] = [];
    const decals: MarkBatch[] = [];
    for (let n = r.u32(); n > 0; n--) {
      const kind = r.u32();
      const layout = kind === 0 ? SPRITE : STRIP;
      const renderer = r.u32();
      const textures = r.u32();
      const records = r.u32();
      if (kind === 2) {
        const moved = r.floats(textures * BONE_VALUES);
        const item = (): Item => {
          const [model, piece, surface, turn, bones] = [r.u32(), r.u32(), r.u32(), r.u32(), r.u32()];
          return { model, piece, surface, in_turn: turn === 1, bones, matrix: r.floats(12), tint: r.floats(4), around: r.floats(4), values: r.floats(SURFACE_VALUES) };
        };
        models.push({ renderer, items: Array.from({ length: records }, item), bones: moved });
        continue;
      }
      if (kind === 3) {
        const [lies, values] = [r.floats(4), r.floats(SURFACE_VALUES)];
        const floats = r.floats(records * STRIP.floats);
        cables.push({ renderer, layout: STRIP, lies, values, count: records, floats, bytes: new Uint8Array(buf, floats.byteOffset, floats.byteLength) });
        continue;
      }
      if (kind === 4) {
        lights.push({ renderer, lamps: Array.from({ length: records }, () => r.floats(LAMP_VALUES)) });
        continue;
      }
      if (kind === 5) {
        decals.push({ renderer, marks: Array.from({ length: records }, () => ({ decal: r.u32(), values: r.floats(MARK_VALUES) })) });
        continue;
      }
      const values = r.floats(PARAMS.length);
      const params = Object.fromEntries(PARAMS.map((p, k) => [p, values[k]])) as Record<Param, number>;
      const strip = layout === STRIP ? { particles: r.f32(), add: r.f32(), times: r.f32() } : null;
      const own = r.floats(textures * TEXTURE_PARAMS);
      const floats = r.floats(records * layout.floats);
      batches.push({ renderer, params, textures: own, layout, strip, count: records, floats, bytes: new Uint8Array(buf, floats.byteOffset, floats.byteLength) });
    }
    frames.push({ tick, time, alive, finished, broken, sort, systems, batches, models, cables, lights, decals });
  }
  r.end();
  return { generation, stale, frames };
}

export const SHEET_SLOTS = 256;
export type TexturePacket = {
  half: boolean;
  mips: { width: number; height: number; data: Uint8Array<ArrayBuffer> | Uint16Array<ArrayBuffer> }[];
  /** Four rows of `SHEET_SLOTS` texels a sequence: timing, crop, first rect, second rect. */
  sheet: { sequences: number; data: Float32Array<ArrayBuffer> } | null;
};

export function readTexture(buf: ArrayBuffer): TexturePacket {
  const r = reader(buf, TEXTURE);
  const half = r.u32() === 1;
  let [width, height] = [r.u32(), r.u32()];
  const count = r.u32();
  const sequences = r.u32();
  const sheet = sequences ? { sequences, data: r.floats(sequences * SHEET_SLOTS * 16) } : null;
  const mips: TexturePacket["mips"] = [];
  for (let i = 0; i < count; i++) {
    const raw = r.bytes(width * height * (half ? 8 : 4));
    mips.push({ width, height, data: half ? new Uint16Array(buf, raw.byteOffset, raw.byteLength / 2) : raw });
    [width, height] = [Math.max(1, width >> 1), Math.max(1, height >> 1)];
  }
  r.end();
  return { half, mips, sheet };
}

/** One piece of a model, all of it one material. */
export type PiecePacket = {
  places: Float32Array<ArrayBuffer>;
  normals: Float32Array<ArrayBuffer>;
  uvs: Float32Array<ArrayBuffer>;
  /** The second set of texture coordinates; the first where it has none. */
  seconds: Float32Array<ArrayBuffer>;
  colors: Uint8Array<ArrayBuffer>;
  /** Four bones a vertex and how much each holds it; null when none does. */
  held: { bones: Uint16Array<ArrayBuffer>; weights: Uint8Array<ArrayBuffer> } | null;
  faces: Uint32Array<ArrayBuffer>;
};

export function readModel(buf: ArrayBuffer): PiecePacket[] {
  const r = reader(buf, MODEL);
  const pieces = Array.from({ length: r.u32() }, () => {
    const [vertices, indices, extras] = [r.u32(), r.u32(), r.u32()];
    const [places, normals, uvs] = [r.floats(vertices * 3), r.floats(vertices * 3), r.floats(vertices * 2)];
    const seconds = extras & 2 ? r.floats(vertices * 2) : uvs;
    const colors = r.bytes(vertices * 4);
    const own = extras & 1 ? r.bytes(vertices * 12) : null;
    const held = own && { bones: new Uint16Array(vertices * 4), weights: new Uint8Array(vertices * 4) };
    // A vertex has its bones and their weights together.
    for (let i = 0; own && held && i < vertices; i++) {
      for (let k = 0; k < 4; k++) held.bones[i * 4 + k] = own[i * 12 + k * 2] | (own[i * 12 + k * 2 + 1] << 8);
      held.weights.set(own.subarray(i * 12 + 8, i * 12 + 12), i * 4);
    }
    const faces = r.bytes(indices * 4);
    return { places, normals, uvs, seconds, colors, held, faces: new Uint32Array(buf, faces.byteOffset, indices) };
  });
  r.end();
  return pieces;
}

/** One round of how a hero stands: for each moment and bone, from its parent, a turn (x, y, z, w), a place and a size. */
export type Motion = { bones: number; moments: number; seconds: number; values: Float32Array };

/** Null when nobody is there or moves. */
export function readMotion(buf: ArrayBuffer): Motion | null {
  if (!buf.byteLength) return null;
  const r = reader(buf, MOTION);
  const [bones, moments, seconds] = [r.u32(), r.u32(), r.f32()];
  const values = r.floats(bones * moments * 8);
  r.end();
  return bones && moments && seconds > 0 ? { bones, moments, seconds, values } : null;
}

/** How many sprites, pieces of models, decals and stretches of strips and cables a frame draws. */
export const drawnIn = (f: Frame) => [...f.batches, ...f.cables].reduce((n, b) => n + b.count, 0) + f.models.reduce((n, m) => n + m.items.length, 0) + f.decals.reduce((n, d) => n + d.marks.length, 0);

/** The middle of what a frame shows and how far to stand from it, in inches; null when it shows nothing. `fading`: strips that
 * fade near the camera, as all sprites do; `pull`: how far sprites move towards it. It steps back for that only when less than half would be seen. */
export function framing(frame: Frame, fading: (renderer: number) => boolean = () => false, pull: (renderer: number) => number = () => 0): { center: [number, number, number]; distance: number } | null {
  const seen: { at: Float32Array; radius: number; weight: number; start?: number; end?: number; bias?: number }[] = [];
  for (const { around, tint } of frame.models.flatMap((m) => m.items)) if (tint[3] > 0) seen.push({ at: around.subarray(0, 3), radius: around[3], weight: around[3] * tint[3] * 255 });
  // Above or below its box the floor has nothing of a decal.
  for (const { values: v } of frame.decals.flatMap((d) => d.marks)) if (Math.abs(v[2]) < v[3] && v[19] > 0) seen.push({ at: new Float32Array([v[0], v[1], 0]), radius: v[3] / 2, weight: (v[3] / 2) * v[19] * 255 });
  for (const b of [...frame.batches, ...frame.cables])
    for (let i = 0; i < b.count * b.layout.places.length; i++) {
      const [from, end] = [Math.floor(i / b.layout.places.length) * b.layout.floats, i % b.layout.places.length];
      const radius = b.floats[from + b.layout.radii[end]];
      const weight = radius * b.bytes[(from + b.layout.colors[end]) * 4 + 3];
      if (!(weight > 0)) continue;
      const place = from + b.layout.places[end];
      const fades = "params" in b && (!b.strip || fading(b.renderer));
      seen.push({ at: b.floats.subarray(place, place + 3), radius, weight, bias: "params" in b ? b.params.depthBias + pull(b.renderer) : 0, ...(fades && { start: b.params.startFade, end: b.params.endFade }) });
    }
  const all = seen.reduce((n, s) => n + s.weight, 0);
  if (!all) return null;
  const mean = (of: (s: (typeof seen)[number]) => number) => seen.reduce((n, s) => n + of(s) * s.weight, 0) / all;
  const center: [number, number, number] = [mean((s) => s.at[0]), mean((s) => s.at[1]), mean((s) => s.at[2])];
  const spread = Math.sqrt(mean((s) => (s.at[0] - center[0]) ** 2 + (s.at[1] - center[1]) ** 2 + (s.at[2] - center[2]) ** 2));
  // One speck far away does not count for much.
  const distance = Math.max((spread * 1.6 + mean((s) => s.radius)) * 2.2, 2);
  const share = (d: number) => mean(({ radius, start = 0, end = 0, bias = 0 }) => {
    const wide = radius / d;
    // A depth bias must not reach past the camera.
    return d < bias * 1.2 ? 0 : !(start > 0) || wide <= start ? 1 : wide >= end ? 0 : (end - wide) / (end - start);
  });
  if (share(distance) >= 0.5) return { center, distance };
  for (let d = distance; d < 16384; d *= 2 ** 0.125) if (share(d) >= 0.75) return { center, distance: d };
  return { center, distance };
}

/** Blends whose result does not depend on the order. */
const ANY_ORDER = new Set(["add", "lighten"]);

/** The middle of the box round a batch's places, half its sides and half its diagonal. */
export function bounds(b: Pick<Batch, "floats" | "layout" | "count">): { center: [number, number, number]; half: [number, number, number]; radius: number } {
  const [low, high] = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity]];
  for (let i = 0; i < b.count; i++)
    for (const [end, place] of b.layout.places.entries())
      for (let k = 0; k < 3; k++) {
        const [at, r] = [b.floats[i * b.layout.floats + place + k], b.floats[i * b.layout.floats + b.layout.radii[end]]];
        low[k] = Math.min(low[k], at - r);
        high[k] = Math.max(high[k], at + r);
      }
  if (!b.count) return { center: [0, 0, 0], half: [0, 0, 0], radius: 0 };
  const half: [number, number, number] = [(high[0] - low[0]) / 2, (high[1] - low[1]) / 2, (high[2] - low[2]) / 2];
  return { center: [low[0] + half[0], low[1] + half[1], low[2] + half[2]], half, radius: Math.hypot(...half) };
}

type Ordered = { sorted: boolean; blend: string; strip: { along: boolean } | null };

/** Indices of the records in drawing order: far to near for `sorted`, else the last stored first. Null for the order they have. */
export function drawOrder(floats: Float32Array, count: number, r: Ordered, eye: readonly [number, number, number]): Uint32Array | null {
  if (ANY_ORDER.has(r.blend) || r.strip?.along) return null;
  const layout = r.strip ? STRIP : SPRITE;
  const order = new Uint32Array(count);
  if (!r.sorted) return order.map((_, i) => count - 1 - i);
  const far = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const at = i * layout.floats + layout.places[0];
    far[i] = (floats[at] - eye[0]) ** 2 + (floats[at + 1] - eye[1]) ** 2 + (floats[at + 2] - eye[2]) ** 2;
    order[i] = i;
  }
  return order.sort((a, b) => far[b] - far[a]);
}
