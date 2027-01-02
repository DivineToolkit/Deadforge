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
  const all = on === parts.length;
  return (
    <details className="rc-sec rc-parts" open>
      <summary>
        Parts to change <span className="muted">{all ? parts.length : `${on} of ${parts.length}`}</span>
      </summary>
      <ul>
        <li>
          <label>
            <input type="checkbox" checked={all} ref={(e) => void (e && (e.indeterminate = !all && on > 0))} onChange={() => setKeep(new Set(all ? parts : []))} />
            <span>All of them</span>
          </label>
        </li>
        {parts.map((p) => (
          <li key={p} className={keep.has(p) ? "off" : ""}>
            <label title={p}>
              <input type="checkbox" checked={!keep.has(p)} onChange={(e) => setKeep(withTicks(keep, [p], !e.target.checked))} />
              <span>{name(p)}</span>
            </label>
            <button className="small-btn" title="Change this part and leave the others as they are" onClick={() => setKeep(new Set(parts.filter((x) => x !== p)))}>
              Only this
            </button>
            {done(p) && <span className="rc-dot" role="img" aria-label={done(p)!} title={done(p)!} />}
            <Swatches path={p} version={version} />
          </li>
        ))}
      </ul>
    </details>
  );
}
