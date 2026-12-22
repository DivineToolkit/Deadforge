import { useEffect, useRef, useState } from "react";
import { fetchTexture } from "./api";
import type { TextureInfo } from "./info";
import type { TexturePacket } from "./packet";

/** Pixels asked for; shown smaller, so it stays sharp on dense screens. */
const MOST = 96;

const kept = new Map<string, Promise<TexturePacket | null>>();
function load(session: number, index: number) {
  const key = `${session}/${index}`;
  let t = kept.get(key);
  if (!t) {
    // Only the open effect's are kept.
    for (const k of kept.keys()) if (!k.startsWith(`${session}/`)) kept.delete(k);
    t = fetchTexture(session, index, MOST).catch(() => null);
    kept.set(key, t);
  }
  return t;
}

/** Half floats to bytes; what is brighter than white is white. */
function bytes(t: TexturePacket): Uint8ClampedArray<ArrayBuffer> {
  const { data } = t.mips[0];
  if (!(data instanceof Uint16Array)) return new Uint8ClampedArray(data);
  const out = new Uint8ClampedArray(data.length);
  for (let i = 0; i < data.length; i++) {
    const [h, e] = [data[i], (data[i] >> 10) & 31];
    const v = h & 0x8000 ? 0 : e ? 2 ** (e - 15) * (1 + (h & 1023) / 1024) : (h & 1023) * 2 ** -24;
    out[i] = 255 * (i % 4 === 3 ? v : v ** (1 / 2.2));
  }
  return out;
}

export default function TextureThumb({ session, index, info }: { session: number | null; index: number; info: TextureInfo }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState<[number, number] | null>(null);
  useEffect(() => {
    setSize(null);
    if (session == null || info.error) return;
    let live = true;
    void load(session, index).then((t) => {
      const el = canvas.current;
      if (!live || !el || !t?.mips.length) return;
      const { width, height } = t.mips[0];
      [el.width, el.height] = [width, height];
      el.getContext("2d")?.putImageData(new ImageData(bytes(t), width, height), 0, 0);
      setSize([width, height]);
    });
    return () => void (live = false);
  }, [session, index, info]);
  return (
    <span className="efx-thumb" title={info.name}>
      <canvas ref={canvas} role="img" aria-label={`Texture ${info.name.split("/").pop()}`} style={!size ? { visibility: "hidden" } : size[1] === 1 ? { width: "100%", height: "100%" } : undefined} />
    </span>
  );
}
