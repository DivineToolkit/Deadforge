// Where the control points are that the game sets while an ability runs.
import { useEffect, useState } from "react";
import { Plus, RotateCcw } from "lucide-react";
import { plainName } from "./classes";
import type { Playable, Vec3 } from "./info";
import { nextPoint, pointRows, pointSource, type Hand, type PointRow } from "./points";
import { digits } from "./settings";

const AXES = ["x", "y", "z"] as const;
const HINT = ["x: forwards, in inches", "y: to the left, in inches", "z: up, in inches"];

function Axis({ label, title, value, set }: { label: string; title: string; value: number; set: (v: number) => void }) {
  const [text, setText] = useState(digits(value));
  // Dragged in the picture, or reset.
  useEffect(() => void setText((t) => (Number(t) === value && t.trim() ? t : digits(value))), [value]);
  return (
    <label title={title}>
      <span className="muted">{label.slice(-1)}</span>
      <input
        type="number"
        step="any"
        aria-label={label}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          const v = Number(e.target.value);
          if (e.target.value.trim() && Number.isFinite(v)) set(v);
        }}
        onBlur={() => setText(digits(value))}
      />
    </label>
  );
}

function PointFields({ row, hero, unstarted, set }: { row: PointRow; hero: boolean; unstarted: boolean; set: (at: Vec3 | null) => void }) {
  const names = [...new Set(row.classes.map(plainName))];
  return (
    <li className="efx-point">
      <div className="efx-point-head">
        <b>Control point {row.point}</b>
        {row.point === 0 ? <span className="muted">where the effect stands</span> : <span className="muted">{row.is_place && row.is_value ? "a place and numbers" : row.is_value ? "numbers or a color" : "a place"}</span>}
        {row.byHand && (
          <button className="efx-mini" aria-label={`Reset control point ${row.point}`} title="Back to where it was" onClick={() => set(null)}>
            <RotateCcw size={13} />
          </button>
        )}
      </div>
      <div className="efx-point-at">
        {AXES.map((a, i) => (
          <Axis key={a} label={`Control point ${row.point} ${a}`} title={row.is_value && !row.is_place ? `The ${["first", "second", "third"][i]} number` : HINT[i]} value={row.at[i]} set={(v) => set(row.at.map((o, k) => (k === i ? v : o)) as Vec3)} />
        ))}
      </div>
      <p className="muted small">
          {pointSource(row, hero, unstarted)}
          {!row.byHand && row.hint && (
            <>
              {" "}
              <button className="efx-link" onClick={() => set(row.hint)}>
                Try {row.hint.map(digits).join(", ")}
              </button>
            </>
          )}
          {names.length > 0 && ` ${row.point ? "Read by" : "Read while it plays by"}: ${names.join(", ")}.`}
      </p>
    </li>
  );
}

export default function EffectPoints({ info, hand, setHand }: { info: Playable; hand: Hand; setHand: (h: Hand) => void }) {
  const next = nextPoint(info, hand);
  const set = (point: number, at: Vec3 | null) => {
    const { [point]: _, ...rest } = hand;
    setHand(at ? { ...rest, [point]: at } : rest);
  };
  return (
    <section>
      <h3>
        Control points <span className="muted">{info.points.length}</span>
      </h3>
      <p className="muted small">{info.points.length ? "The effect reads these. Type their places, or drag the marks in the picture." : "It reads no other point than its own. You can still move the effect, or add a point."}</p>
      <ul>
        {pointRows(info, hand).map((r) => (
          <PointFields key={r.point} row={r} hero={!!info.hero && !info.hero.fault} unstarted={info.unstarted} set={(at) => set(r.point, at)} />
        ))}
      </ul>
      {next != null && (
        <button className="small-btn efx-add" onClick={() => set(next, [0, 0, 0])}>
          <Plus size={13} /> Add control point {next}
        </button>
      )}
    </section>
  );
}
