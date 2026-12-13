// What a file looks like, without opening it: pictures, models, the colors of effects and the
// shape of sounds.
import { invoke } from "@tauri-apps/api/core";
import type { ReactNode } from "react";
import type { ColorSlot } from "../types";
import { fileKind } from "./fileTypes";
import { modelThumb } from "./modelThumb";
import { useDeadlockShader } from "./ShaderToggle";
import Thumb from "./Thumb";

const canvas = (w: number, h: number) => {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  return [c, c.getContext("2d")!] as const;
};

/** An effect: a glow made of its own colors. */
async function effectThumb(path: string): Promise<string> {
  const slots = await invoke<ColorSlot[]>("vfx_scan", { path });
  const seen = new Map<string, number>();
  for (const s of slots) seen.set(s.rgb.join(), (seen.get(s.rgb.join()) ?? 0) + 1);
  // Plain white and black say nothing about an effect, unless that is all there is.
  const colorful = [...seen.keys()].filter((k) => {
    const c = k.split(",").map(Number);
    return Math.max(...c) - Math.min(...c) > 12;
  });
  const list = (colorful.length ? colorful : [...seen.keys()]).sort((a, b) => seen.get(b)! - seen.get(a)!).slice(0, 5);
  if (!list.length) return "";
  const [c, g] = canvas(160, 160);
  g.fillStyle = "#0a090d";
  g.fillRect(0, 0, 160, 160);
  g.globalCompositeOperation = "lighter";
  list.forEach((k, i) => {
    const a = (i / list.length) * Math.PI * 2 - Math.PI / 2;
    const r = list.length === 1 ? 0 : 26;
    const x = 80 + Math.cos(a) * r;
    const y = 80 + Math.sin(a) * r;
    const grad = g.createRadialGradient(x, y, 0, x, y, list.length === 1 ? 70 : 58);
    grad.addColorStop(0, `rgba(${k},1)`);
    grad.addColorStop(0.35, `rgba(${k},.45)`);
    grad.addColorStop(1, `rgba(${k},0)`);
    g.fillStyle = grad;
    g.fillRect(0, 0, 160, 160);
  });
  return c.toDataURL("image/webp", 0.85);
}

let audio: OfflineAudioContext | null = null;
/** A sound: its waveform. */
async function soundThumb(path: string): Promise<string> {
  const bytes = await invoke<ArrayBuffer>("voice_audio", { clip: path });
  const buf = await (audio ??= new OfflineAudioContext(1, 1, 22050)).decodeAudioData(bytes);
  const d = buf.getChannelData(0);
  const [c, g] = canvas(160, 160);
  const css = getComputedStyle(document.documentElement);
  const grad = g.createLinearGradient(0, 30, 0, 130);
  grad.addColorStop(0, css.getPropertyValue("--lilac").trim() || "#c084fc");
  grad.addColorStop(1, css.getPropertyValue("--accent").trim() || "#783cb5");
  g.fillStyle = grad;
  const n = 32;
  const step = Math.max(1, Math.floor(d.length / n));
  let top = 0.01;
  const peaks = Array.from({ length: n }, (_, i) => {
    let m = 0;
    for (let k = i * step; k < (i + 1) * step && k < d.length; k += 4) m = Math.max(m, Math.abs(d[k]));
    top = Math.max(top, m);
    return m;
  });
  peaks.forEach((p, i) => {
    const h = Math.max(4, (p / top) * 100);
    g.beginPath();
    g.roundRect(8 + i * 4.5, 80 - h / 2, 3, h, 1.5);
    g.fill();
  });
  return c.toDataURL();
}

export const hasThumb = (ext: string) => /^(vtex_c|vmat_c|vmdl_c|vpcf_c|vsnd_c)$/.test(ext);

/** `ver` changes when edits change what files look like. */
export default function FileThumb({ path, ext, ver, className, icon = 30 }: { path: string; ext: string; ver: string | number; className?: string; icon?: number }): ReactNode {
  const shader = useDeadlockShader() && ext === "vmdl_c";
  const k = fileKind(ext);
  const cls = `${className ?? ""} ft-${k.tone} th-${k.id}`;
  if (!hasThumb(ext))
    return (
      <span className={cls}>
        <k.icon size={icon} />
      </span>
    );
  const load =
    ext === "vmdl_c"
      ? () => modelThumb(path, shader)
      : ext === "vpcf_c"
        ? () => effectThumb(path)
        : ext === "vsnd_c"
          ? () => soundThumb(path)
          : () => invoke<{ data_url: string }>("preview_texture", { path, maxDim: 256, opaque: /^(materials|models)\//.test(path) }).then((d) => d.data_url);
  return <Thumb id={`f:${ver}:${path}${shader ? ":shader" : ""}`} lane={ext === "vmdl_c" ? "model" : "file"} className={cls + (ext === "vtex_c" ? " checker" : "")} load={load} fallback={<k.icon size={icon} />} />;
}
