// Small changes to a sound, made in the window: cut a piece out, louder or quieter, soft ends. What comes
// out is a WAV, which the backend turns into the game's own kind.

/** Samples between -1 and 1, one array for each channel. */
export type Pcm = { rate: number; channels: Float32Array[] };
/** Seconds from the start; `gain` in decibels; `soft` fades the first and last moments. */
export type Change = { from?: number; to?: number; gain?: number; soft?: boolean };

export const seconds = (p: Pcm) => (p.channels[0]?.length ?? 0) / p.rate;
/** Length of a soft start or end. */
const FADE = 0.03;

export function change(p: Pcm, c: Change): Pcm {
  const n = p.channels[0]?.length ?? 0;
  const a = Math.max(0, Math.min(n, Math.round((c.from ?? 0) * p.rate)));
  const b = Math.max(a, Math.min(n, Math.round((c.to ?? Infinity) * p.rate)));
  const by = 10 ** ((c.gain ?? 0) / 20);
  const fade = c.soft ? Math.min(Math.round(FADE * p.rate), (b - a) >> 1) : 0;
  return {
    rate: p.rate,
    channels: p.channels.map((ch) => {
      const out = ch.slice(a, b);
      for (let i = 0; i < out.length; i++) {
        const end = Math.min(i, out.length - 1 - i);
        const x = out[i] * by * (end < fade ? end / fade : 1);
        out[i] = Math.max(-1, Math.min(1, x));
      }
      return out;
    }),
  };
}

/** The loudest moment, 0 to 1. */
export function peak(p: Pcm): number {
  let top = 0;
  for (const ch of p.channels) for (let i = 0; i < ch.length; i++) top = Math.max(top, Math.abs(ch[i]));
  return top;
}

/** `n` bars for a drawing: the loudest sample of each stretch. */
export function bars(p: Pcm, n: number): number[] {
  const ch = p.channels[0] ?? new Float32Array();
  const out = new Array<number>(n).fill(0);
  for (let i = 0; i < ch.length; i++) {
    const k = Math.min(n - 1, Math.floor((i / ch.length) * n));
    out[k] = Math.max(out[k], Math.abs(ch[i]));
  }
  return out;
}

/** The parts of a recording between its silences, as seconds from and to. `quiet` is the loudness under which it is silent, in decibels under its loudest moment. */
export function pieces(p: Pcm, quiet = -40, gap = 0.35, pad = 0.05): [number, number][] {
  const step = Math.max(1, Math.round(p.rate * 0.01));
  const ch = p.channels[0] ?? new Float32Array();
  const loud = peak(p) * 10 ** (quiet / 20);
  const out: [number, number][] = [];
  if (!loud) return out;
  for (let i = 0; i < ch.length; i += step) {
    let top = 0;
    for (let k = i; k < Math.min(ch.length, i + step); k++) top = Math.max(top, Math.abs(ch[k]));
    if (top < loud) continue;
    const [a, b] = [i / p.rate, Math.min(ch.length, i + step) / p.rate];
    const last = out[out.length - 1];
    if (last && a - last[1] < gap) last[1] = b;
    else out.push([a, b]);
  }
  // A click or a breath is no piece.
  return out.filter(([a, b]) => b - a >= 0.08).map(([a, b]) => [Math.max(0, a - pad), Math.min(seconds(p), b + pad)]);
}

/** A 16-bit WAV file. */
export function toWav(p: Pcm): ArrayBuffer {
  const ways = p.channels.length || 1;
  const n = p.channels[0]?.length ?? 0;
  const size = n * ways * 2;
  const buf = new ArrayBuffer(44 + size);
  const v = new DataView(buf);
  const text = (at: number, s: string) => [...s].forEach((c, i) => v.setUint8(at + i, c.charCodeAt(0)));
  text(0, "RIFF");
  v.setUint32(4, 36 + size, true);
  text(8, "WAVEfmt ");
  v.setUint32(16, 16, true);
  v.setUint16(20, 1, true);
  v.setUint16(22, ways, true);
  v.setUint32(24, p.rate, true);
  v.setUint32(28, p.rate * ways * 2, true);
  v.setUint16(32, ways * 2, true);
  v.setUint16(34, 16, true);
  text(36, "data");
  v.setUint32(40, size, true);
  for (let i = 0, at = 44; i < n; i++)
    for (let c = 0; c < ways; c++, at += 2) v.setInt16(at, Math.round(Math.max(-1, Math.min(1, p.channels[c][i])) * 32767), true);
  return buf;
}

/** Reads any sound the window can play. */
export async function decode(file: ArrayBuffer): Promise<Pcm> {
  const ctx = new OfflineAudioContext(1, 1, 44100);
  // The call empties the buffer it is given.
  const a = await ctx.decodeAudioData(file.slice(0));
  return { rate: a.sampleRate, channels: Array.from({ length: Math.min(2, a.numberOfChannels) }, (_, i) => a.getChannelData(i)) };
}
