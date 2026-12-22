// The binary replies of `crates/dl-effect`: frames of sprite records, and textures. Little-endian, 4-byte aligned.

const FRAMES = 0x33584644; // "DFX3"
const TEXTURE = 0x31544644; // "DFT1"

/** Bytes of one sprite record, and the same in floats. */
export const RECORD_BYTES = 76;
export const RECORD_FLOATS = RECORD_BYTES / 4;
/** Where a record holds its colour, in bytes, and its position, in floats. */
export const COLOR_AT = 32;
export const POSITION_AT = 9;
export const RADIUS_AT = 15;

/** The order of a batch's values. */
export const PARAMS = [
  "selfIllum", "diffuse", "overbright", "addSelf", "desaturation", "minSize", "maxSize", "startFade", "endFade",
  "centerX", "centerY", "depthBias", "featherMin", "featherMax", "featherFilter", "alphaToZero", "alphaToOne",
] as const;
export type Param = (typeof PARAMS)[number];
export const TEXTURE_PARAMS = 8;

export type Batch = {
  /** The `index` of the renderer it belongs to. */
  renderer: number;
  params: Record<Param, number>;
  /** Eight a texture: blend, scale u v, offset u v, rotation, zoom, distortion. */
  textures: Float32Array<ArrayBuffer>;
  count: number;
  /** `count` records, as floats and as bytes: the colour is bytes. */
  floats: Float32Array<ArrayBuffer>;
  bytes: Uint8Array<ArrayBuffer>;
};
export type Frame = {
  tick: number;
  time: number;
  alive: number;
  finished: boolean;
  /** Sprites left out: their colour, place or direction is no number. */
  broken: number;
  /** Particles alive in each of the systems that play together. */
  systems: number[];
  batches: Batch[];
};
export type FramePacket = { generation: number; frames: Frame[] };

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
  const count = r.u32();
  const frames: Frame[] = [];
  for (let i = 0; i < count; i++) {
    const tick = r.u32();
    const time = r.f32();
    const alive = r.u32();
    const finished = r.u32() === 1;
    const broken = r.u32();
    const systems = Array.from({ length: r.u32() }, () => r.u32());
    const batches: Batch[] = [];
    for (let n = r.u32(); n > 0; n--) {
      const renderer = r.u32();
      const textures = r.u32();
      const records = r.u32();
      const values = r.floats(PARAMS.length);
      const params = Object.fromEntries(PARAMS.map((p, k) => [p, values[k]])) as Record<Param, number>;
      const own = r.floats(textures * TEXTURE_PARAMS);
      const floats = r.floats(records * RECORD_FLOATS);
      batches.push({ renderer, params, textures: own, count: records, floats, bytes: new Uint8Array(buf, floats.byteOffset, floats.byteLength) });
    }
    frames.push({ tick, time, alive, finished, broken, systems, batches });
  }
  r.end();
  return { generation, frames };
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

/** The middle of what a frame shows and how far to stand from it, in inches; null when it shows nothing. */
export function framing(frame: Frame): { center: [number, number, number]; distance: number } | null {
  const seen: { at: Float32Array; radius: number; weight: number }[] = [];
  let unfaded = 0;
  for (const b of frame.batches)
    for (let i = 0; i < b.count; i++) {
      const r = b.floats.subarray(i * RECORD_FLOATS, (i + 1) * RECORD_FLOATS);
      const radius = r[RADIUS_AT];
      const weight = radius * b.bytes[i * RECORD_BYTES + COLOR_AT + 3];
      if (!(weight > 0)) continue;
      seen.push({ at: r.subarray(POSITION_AT, POSITION_AT + 3), radius, weight });
      if (b.params.startFade > 0) unfaded = Math.max(unfaded, radius / b.params.startFade);
    }
  const all = seen.reduce((n, s) => n + s.weight, 0);
  if (!all) return null;
  const mean = (of: (s: (typeof seen)[number]) => number) => seen.reduce((n, s) => n + of(s) * s.weight, 0) / all;
  const center: [number, number, number] = [mean((s) => s.at[0]), mean((s) => s.at[1]), mean((s) => s.at[2])];
  const spread = Math.sqrt(mean((s) => (s.at[0] - center[0]) ** 2 + (s.at[1] - center[1]) ** 2 + (s.at[2] - center[2]) ** 2));
  // One speck far away does not count for much.
  return { center, distance: Math.max((spread * 1.6 + mean((s) => s.radius)) * 2.2, unfaded, 2) };
}

/** Blends whose result does not depend on the order. */
const ANY_ORDER = new Set(["add", "lighten"]);

/** Indices of the records in drawing order: far to near for `sorted`, else the last stored first. Null when it does not matter. */
export function drawOrder(floats: Float32Array, count: number, r: { sorted: boolean; blend: string }, eye: readonly [number, number, number]): Uint32Array | null {
  if (ANY_ORDER.has(r.blend)) return null;
  const order = new Uint32Array(count);
  if (!r.sorted) return order.map((_, i) => count - 1 - i);
  const far = new Float32Array(count);
  for (let i = 0; i < count; i++) {
    const at = i * RECORD_FLOATS + POSITION_AT;
    far[i] = (floats[at] - eye[0]) ** 2 + (floats[at + 1] - eye[1]) ** 2 + (floats[at + 2] - eye[2]) ** 2;
    order[i] = i;
  }
  return order.sort((a, b) => far[b] - far[a]);
}
