import { Palette, X } from "lucide-react";

export type Adj = { hue: number; sat: number; light: number; tint: string | null };
export const NO_ADJ: Adj = { hue: 0, sat: 100, light: 100, tint: null };
const TINTS = ["#ff4d4d", "#ff9d3c", "#ffd84d", "#5ee07a", "#4dc9ff", "#6f7bff", "#b36bff", "#ff6bd0"];
export const isAdj = (a: Adj) => a.hue !== 0 || a.sat !== 100 || a.light !== 100 || !!a.tint;

/** The image with its colors changed, transparency kept. */
export async function adjusted(url: string, a: Adj): Promise<HTMLCanvasElement> {
  const img = new Image();
  // A canvas with a picture from elsewhere cannot be read without this.
  img.crossOrigin = "anonymous";
  img.src = url;
  await img.decode();
  const c = document.createElement("canvas");
  c.width = img.naturalWidth;
  c.height = img.naturalHeight;
  const g = c.getContext("2d")!;
  g.filter = `${a.tint ? "grayscale(1) " : ""}hue-rotate(${a.hue}deg) saturate(${a.sat}%) brightness(${a.light}%)`;
  g.drawImage(img, 0, 0);
  g.filter = "none";
  if (a.tint) {
    g.globalCompositeOperation = "multiply";
    g.fillStyle = a.tint;
    g.fillRect(0, 0, c.width, c.height);
    g.globalCompositeOperation = "destination-in";
    g.drawImage(img, 0, 0);
  }
  return c;
}

/** Hue, tint, saturation and brightness for the picked image(s). */
export default function ColorTool({ adj, setAdj, busy, count = 1, onApply }: { adj: Adj; setAdj: (a: Adj) => void; busy: boolean; count?: number; onApply: () => void }) {
  return (
    <div className="ui-color">
      <div className="sec-title">
        <Palette size={13} /> Change its color
      </div>
      <div className="ui-tints">
        <button className={"ui-tint none" + (adj.tint ? "" : " on")} title="Keep its own color" onClick={() => setAdj({ ...adj, tint: null })}>
          <X size={12} />
        </button>
        {TINTS.map((c) => (
          <button key={c} className={"ui-tint" + (adj.tint === c ? " on" : "")} style={{ background: c }} title={c} onClick={() => setAdj({ ...adj, tint: c })} />
        ))}
        <label className={"ui-tint any" + (adj.tint && !TINTS.includes(adj.tint) ? " on" : "")} title="Any color">
          <input type="color" value={adj.tint ?? "#b36bff"} onChange={(e) => setAdj({ ...adj, tint: e.target.value })} />
        </label>
      </div>
      {(
        [
          ["hue", "Hue", -180, 180, 0, "°"],
          ["sat", "Saturation", 0, 250, 100, "%"],
          ["light", "Brightness", 20, 220, 100, "%"],
        ] as const
      ).map(([k, name, min, max, home, unit]) => (
        <label key={k} className="ui-slide" title="Double click to reset" onDoubleClick={() => setAdj({ ...adj, [k]: home })}>
          <span>{name}</span>
          <input type="range" min={min} max={max} value={adj[k]} onChange={(e) => setAdj({ ...adj, [k]: +e.target.value })} />
          <em>
            {adj[k]}
            {unit}
          </em>
        </label>
      ))}
      <div className="ui-acts">
        <button className={isAdj(adj) ? "primary" : ""} disabled={!isAdj(adj) || busy} onClick={onApply}>
          {count > 1 ? `Recolor ${count} images` : "Recolor"}
        </button>
        <button className="ghost" disabled={!isAdj(adj)} onClick={() => setAdj(NO_ADJ)}>
          Reset
        </button>
      </div>
    </div>
  );
}
