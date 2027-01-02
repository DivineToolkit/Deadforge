// The files an effect is made of: tick those whose colors change.
import Swatches from "../components/Swatches";
import { withTicks } from "../lib/grouped";

type Props = {
  /** The effect first, then what it starts. */
  parts: string[];
  /** Those that keep their colors. */
  keep: ReadonlySet<string>;
  setKeep: (keep: Set<string>) => void;
  name: (path: string) => string;
  /** What was done to a part already: "changed" or "hidden". */
  done: (path: string) => string | null;
  version: string;
};

export default function PartPicker({ parts, keep, setKeep, name, done, version }: Props) {
  const on = parts.filter((p) => !keep.has(p)).length;
  return (
    <section className="vfx-card vfx-parts" aria-label="Parts of this effect">
      <div className="vfx-parts-head">
        <b>Parts to change</b>
        <span className="muted small">
          {on} of {parts.length}
        </span>
        <button className="small-btn" disabled={on === parts.length} onClick={() => setKeep(new Set())}>
          All
        </button>
        <button className="small-btn" disabled={!on} onClick={() => setKeep(new Set(parts))}>
          None
        </button>
      </div>
      <ul>
        {parts.map((p) => (
          <li key={p} className={keep.has(p) ? "off" : ""}>
            <label title={p}>
              <input type="checkbox" checked={!keep.has(p)} onChange={(e) => setKeep(withTicks(keep, [p], !e.target.checked))} />
              <span>{name(p)}</span>
            </label>
            {done(p) && <span className="tag ok">{done(p)}</span>}
            <Swatches path={p} version={version} />
            <button className="small-btn" title="Change this part and leave the others as they are" onClick={() => setKeep(new Set(parts.filter((x) => x !== p)))}>
              Only this
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
