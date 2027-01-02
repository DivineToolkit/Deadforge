import { X } from "lucide-react";
import { isAdj, NO_ADJ, type Adj } from "../lib/adjust";

const TINTS = ["#ff4d4d", "#ff9d3c", "#ffd84d", "#5ee07a", "#4dc9ff", "#6f7bff", "#b36bff", "#ff6bd0"];

/** Hue, tint, saturation and brightness for the picked image(s). */
export default function ColorTool({ adj, setAdj, busy, count = 1, onApply }: { adj: Adj; setAdj: (a: Adj) => void; busy: boolean; count?: number; onApply: () => void }) {
  return (
    <div className="ct">
      <h4>Colors</h4>
      <div className="ct-tints" role="group" aria-label="One color for all of it">
        <button className={"ct-tint" + (adj.tint ? "" : " on")} title="Its own colors" aria-label="Its own colors" aria-pressed={!adj.tint} onClick={() => setAdj({ ...adj, tint: null })}>
          <X size={13} />
        </button>
        {TINTS.map((c) => (
          <button key={c} className={"ct-tint" + (adj.tint === c ? " on" : "")} style={{ background: c }} title={c} aria-label={`Make it ${c}`} aria-pressed={adj.tint === c} onClick={() => setAdj({ ...adj, tint: c })} />
        ))}
        <label className={"ct-tint any" + (adj.tint && !TINTS.includes(adj.tint) ? " on" : "")} title="Any color">
          <input type="color" aria-label="Any color" value={adj.tint ?? "#b36bff"} onChange={(e) => setAdj({ ...adj, tint: e.target.value })} />
        </label>
      </div>
      {(
        [
          ["hue", "Hue", -180, 180, 0, "°"],
          ["sat", "Saturation", 0, 250, 100, "%"],
          ["light", "Brightness", 20, 220, 100, "%"],
        ] as const
      ).map(([k, name, min, max, home, unit]) => (
        <label key={k} className="ct-slide" title="Double click to reset" onDoubleClick={() => setAdj({ ...adj, [k]: home })}>
          <span>{name}</span>
          <input type="range" min={min} max={max} value={adj[k]} onChange={(e) => setAdj({ ...adj, [k]: +e.target.value })} />
          <em>
            {adj[k]}
            {unit}
          </em>
        </label>
      ))}
      {isAdj(adj) && (
        <div className="ct-acts">
          <button className="primary" disabled={busy} onClick={onApply}>
            {count > 1 ? `Recolor ${count} pictures` : "Recolor"}
          </button>
          <button disabled={busy} onClick={() => setAdj(NO_ADJ)}>
            Reset
          </button>
        </div>
      )}
    </div>
  );
}
